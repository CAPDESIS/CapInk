//! Compact, bounded panic diagnostics shared by the desktop panic hook and WndProc guards.

use std::any::{Any, TypeId};

const MAX_CONTEXT_BYTES: usize = 128;
const MAX_PAYLOAD_BYTES: usize = 512;
const MAX_LINE_BYTES: usize = MAX_CONTEXT_BYTES + 1 + 2 + MAX_PAYLOAD_BYTES + 1 + 1;
const STR_PAYLOAD: TypeId = TypeId::of::<&'static str>();
const STRING_PAYLOAD: TypeId = TypeId::of::<String>();

fn payload_text(payload: &(dyn Any + Send)) -> &str {
    let id = payload.type_id();
    let ptr = payload as *const (dyn Any + Send) as *const ();
    if id == STR_PAYLOAD {
        // SAFETY: `id` matched `&'static str`, exactly the erased payload type.
        unsafe { *(ptr as *const &'static str) }
    } else if id == STRING_PAYLOAD {
        // SAFETY: `id` matched `String`, exactly the erased payload type.
        unsafe { &*(ptr as *const String) }.as_str()
    } else {
        "?"
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
// SAFETY: FFI signatures match Win32 GetStdHandle/WriteFile and are only called with valid handles/buffers.
unsafe extern "system" {
    fn GetStdHandle(handle: u32) -> *mut core::ffi::c_void;
    fn WriteFile(
        file: *mut core::ffi::c_void,
        buffer: *const u8,
        len: u32,
        written: *mut u32,
        overlapped: *mut core::ffi::c_void,
    ) -> i32;
}

#[cfg(windows)]
#[inline]
fn write_line(line: &[u8]) {
    #[cfg(test)]
    if tests::capture_line(line) {
        return;
    }
    // SAFETY: `GetStdHandle` + `WriteFile` write `line` to the inherited stderr handle and
    // any failure (null/invalid handle, partial write, I/O error) simply stops logging.
    unsafe {
        let handle = GetStdHandle(0xFFFF_FFF4);
        let mut written = 0u32;
        let _ = WriteFile(
            handle,
            line.as_ptr(),
            line.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(not(windows))]
#[inline]
fn write_line(line: &[u8]) {
    #[cfg(test)]
    if tests::capture_line(line) {
        return;
    }
    let mut out = std::io::stderr().lock();
    let mut rest = line;
    while !rest.is_empty() {
        match std::io::Write::write(&mut out, rest) {
            Ok(n) if n > 0 => match rest.get(n..) {
                Some(next) => rest = next,
                None => break,
            },
            _ => break,
        }
    }
}

#[inline(never)]
#[allow(improper_ctypes_definitions)]
extern "C" fn log_panic(context: &str, payload: &(dyn Any + Send)) {
    let mut out = std::mem::MaybeUninit::<[u8; MAX_LINE_BYTES]>::uninit();
    let base = out.as_mut_ptr().cast::<u8>();
    let raw_payload = payload_text(payload);
    let mut pos = 0usize;
    let mut part = 0usize;
    while part < 2 {
        if part == 1 {
            // SAFETY: Context (<=128+1) precedes the 2-byte separator and payload.
            unsafe {
                *base.add(pos) = b':';
                *base.add(pos + 1) = b' ';
            }
            pos += 2;
        }
        let (raw, max) = if part == 0 {
            (context, MAX_CONTEXT_BYTES)
        } else {
            (raw_payload, MAX_PAYLOAD_BYTES)
        };
        let bytes = raw.as_bytes();
        let mut end = bytes.len().min(max);
        while !raw.is_char_boundary(end) {
            end -= 1;
        }
        // SAFETY: `MAX_LINE_BYTES` reserves context+max+marker for both parts and newline.
        for &byte in bytes.iter().take(end) {
            // SAFETY: `pos` stays within `MAX_LINE_BYTES` while writing the bounded part.
            unsafe {
                *base.add(pos) = if byte.is_ascii_control() { b' ' } else { byte };
            }
            pos += 1;
        }
        if end < bytes.len() {
            // SAFETY: One marker byte is reserved after each bounded part.
            unsafe {
                *base.add(pos) = b'~';
            }
            pos += 1;
        }
        part += 1;
    }
    // SAFETY: One final byte is reserved for the newline; `pos <= MAX_LINE_BYTES - 1`.
    let line = unsafe {
        *base.add(pos) = b'\n';
        pos += 1;
        std::slice::from_raw_parts(base, pos)
    };
    write_line(line);
}

/// Installs the process-wide panic hook: one sanitized, bounded stderr line with location + payload.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let context = info.location().map_or(String::new(), |loc| {
            format!("{}:{}:{}", loc.file(), loc.line(), loc.column())
        });
        log_panic(&context, info.payload());
    }));
}

/// Runs `f` under `catch_unwind`; on panic logs context + payload once and returns `fallback()`.
#[inline]
pub fn catch_panic<T>(context: &str, f: impl FnOnce() -> T, fallback: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            log_panic(context, payload.as_ref());
            fallback()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    static PANIC_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    thread_local! {
        static CAPTURED: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    pub(super) fn capture_line(line: &[u8]) -> bool {
        CAPTURED.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Some(buf) = slot.as_mut() {
                if let Ok(text) = std::str::from_utf8(line) {
                    buf.push_str(text);
                }
                true
            } else {
                false
            }
        })
    }

    fn with_capture<R>(f: impl FnOnce() -> R) -> (R, String) {
        CAPTURED.with(|slot| *slot.borrow_mut() = Some(String::new()));
        let result = f();
        let captured = CAPTURED.with(|slot| slot.borrow_mut().take().unwrap_or_default());
        (result, captured)
    }

    #[test]
    fn formats_str_string_and_non_string_payloads() {
        let (_, literal) = with_capture(|| log_panic("overlay", &"literal boom"));
        assert_eq!(literal, "overlay: literal boom\n");
        let owned = String::from("owned boom");
        let (_, owned_line) = with_capture(|| log_panic("overlay", &owned));
        assert_eq!(owned_line, "overlay: owned boom\n");
        let code = 42u32;
        let (_, non_string) = with_capture(|| log_panic("overlay", &code));
        assert_eq!(non_string, "overlay: ?\n");
        let empty = String::new();
        let (_, empty_line) = with_capture(|| log_panic("", &empty));
        assert_eq!(empty_line, ": \n");
    }

    #[test]
    fn sanitizes_control_chars_and_bounds_context_and_payload() {
        let dirty = String::from("a\nb\r\tc\u{7}");
        let (_, captured) = with_capture(|| log_panic("ctx", &dirty));
        assert_eq!(captured, "ctx: a b  c \n");

        let long = "é".repeat(MAX_PAYLOAD_BYTES);
        let (_, captured) = with_capture(|| log_panic("ctx", &long));
        assert_eq!(
            captured,
            format!("ctx: {}~\n", "é".repeat(MAX_PAYLOAD_BYTES / 2))
        );

        let at_limit = "x".repeat(MAX_PAYLOAD_BYTES);
        let (_, captured) = with_capture(|| log_panic("ctx", &at_limit));
        assert_eq!(captured, format!("ctx: {at_limit}\n"));

        let long_ctx = "c".repeat(MAX_CONTEXT_BYTES + 5);
        let (_, captured) = with_capture(|| log_panic(&long_ctx, &"ok"));
        assert_eq!(
            captured,
            format!("{}~: ok\n", "c".repeat(MAX_CONTEXT_BYTES))
        );

        let max_both = "c".repeat(MAX_CONTEXT_BYTES + 1);
        let long_ok = "é".repeat(MAX_PAYLOAD_BYTES);
        let (_, captured) = with_capture(|| log_panic(&max_both, &long_ok));
        assert_eq!(
            captured,
            format!(
                "{}~: {}~\n",
                "c".repeat(MAX_CONTEXT_BYTES),
                "é".repeat(MAX_PAYLOAD_BYTES / 2)
            )
        );
    }

    #[test]
    fn catch_panic_preserves_values_and_logs_panics_once() {
        let _guard = PANIC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (result, captured) = with_capture(|| catch_panic("ok_ctx", || Some(7u8), || None));
        assert_eq!(result, Some(7));
        assert!(captured.is_empty());

        let (result, captured) =
            with_capture(|| catch_panic("wnd_ctx", || -> u8 { panic!("boom {}", 7) }, || 99));
        assert_eq!(result, 99);
        assert_eq!(captured, "wnd_ctx: boom 7\n");
    }

    #[test]
    fn installed_hook_logs_location_and_payload_once_and_keeps_unwinding() {
        let _guard = PANIC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previous = std::panic::take_hook();
        install_panic_hook();
        let (result, captured) =
            with_capture(|| std::panic::catch_unwind(|| -> u8 { panic!("hook boom") }));
        std::panic::set_hook(previous);
        assert!(result.is_err());
        assert_eq!(captured.lines().count(), 1, "captured={captured:?}");
        let after_file = captured
            .split_once("panic_log.rs:")
            .map(|(_, rest)| rest)
            .unwrap_or_default();
        let (line, rest) = after_file.split_once(':').unwrap_or_default();
        let (column, tail) = rest.split_once(':').unwrap_or_default();
        assert!(
            !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit()),
            "location must carry a numeric line, captured={captured:?}"
        );
        assert!(
            !column.is_empty() && column.bytes().all(|b| b.is_ascii_digit()),
            "location must carry a numeric column, captured={captured:?}"
        );
        assert_eq!(tail, " hook boom\n", "captured={captured:?}");
        assert!(captured.ends_with(": hook boom\n"), "captured={captured:?}");
    }
}
