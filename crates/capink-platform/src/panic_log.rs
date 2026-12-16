//! Compact, bounded panic diagnostics shared by the desktop panic hook and WndProc guards.

use std::any::Any;
use std::io::Write as _;

const MAX_CONTEXT_BYTES: usize = 128;
const MAX_PAYLOAD_BYTES: usize = 512;

fn payload_text(payload: &(dyn Any + Send)) -> &str {
    if let Some(text) = payload.downcast_ref::<&'static str>() {
        text
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.as_str()
    } else {
        "<non-string>"
    }
}

fn push_bounded(out: &mut String, raw: &str, max_bytes: usize) {
    let start = out.len();
    for ch in raw.chars() {
        let ch = if ch.is_control() { ' ' } else { ch };
        if out.len() - start + ch.len_utf8() > max_bytes {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
}

/// Formats a single-line panic diagnostic with sanitized, byte-bounded context and payload.
pub fn format_panic_line(context: &str, payload: &(dyn Any + Send)) -> String {
    let raw = payload_text(payload);
    let mut out = String::from("[capink] panic in ");
    push_bounded(
        &mut out,
        if context.is_empty() { "?" } else { context },
        MAX_CONTEXT_BYTES,
    );
    out.push_str(": ");
    push_bounded(
        &mut out,
        if raw.is_empty() { "<empty>" } else { raw },
        MAX_PAYLOAD_BYTES,
    );
    out
}

fn write_line(line: &str) {
    #[cfg(test)]
    if tests::capture_line(line) {
        return;
    }
    let mut stderr = std::io::stderr().lock();
    let _ = stderr.write_all(line.as_bytes());
    let _ = stderr.write_all(b"\n");
}

#[inline(never)]
fn log_panic(context: &str, payload: &(dyn Any + Send)) {
    write_line(&format_panic_line(context, payload));
}

fn push_u32(out: &mut String, mut value: u32) {
    let mut digits = [0u8; 10];
    let mut idx = digits.len();
    loop {
        idx -= 1;
        digits[idx] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    for &digit in &digits[idx..] {
        out.push(char::from(digit));
    }
}

/// Installs the process-wide panic hook: one sanitized, bounded stderr line with location + payload.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let (file, line) = info
            .location()
            .map_or(("?", 0), |loc| (loc.file(), loc.line()));
        let mut context = String::from(file);
        if line != 0 {
            context.push(':');
            push_u32(&mut context, line);
        }
        log_panic(&context, info.payload());
    }));
}

/// Runs `f` under `catch_unwind`; on panic logs context + payload once and returns `None`.
#[inline]
pub fn catch_panic<T>(context: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => Some(value),
        Err(payload) => {
            log_panic(context, payload.as_ref());
            None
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

    pub(super) fn capture_line(line: &str) -> bool {
        CAPTURED.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Some(buf) = slot.as_mut() {
                buf.push_str(line);
                buf.push('\n');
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
        let literal: &(dyn Any + Send) = &"literal boom";
        assert_eq!(
            format_panic_line("overlay", literal),
            "[capink] panic in overlay: literal boom"
        );
        let owned = String::from("owned boom");
        let owned_payload: &(dyn Any + Send) = &owned;
        assert_eq!(
            format_panic_line("overlay", owned_payload),
            "[capink] panic in overlay: owned boom"
        );
        let code = 42u32;
        let non_string: &(dyn Any + Send) = &code;
        assert_eq!(
            format_panic_line("overlay", non_string),
            "[capink] panic in overlay: <non-string>"
        );
        let empty = String::new();
        let empty_payload: &(dyn Any + Send) = &empty;
        assert_eq!(
            format_panic_line("", empty_payload),
            "[capink] panic in ?: <empty>"
        );
    }

    #[test]
    fn sanitizes_control_chars_and_bounds_context_and_payload() {
        let dirty = String::from("a\nb\r\tc\u{7}");
        let payload: &(dyn Any + Send) = &dirty;
        assert_eq!(
            format_panic_line("ctx", payload),
            "[capink] panic in ctx: a b  c "
        );

        let long = "é".repeat(MAX_PAYLOAD_BYTES);
        let payload: &(dyn Any + Send) = &long;
        assert_eq!(
            format_panic_line("ctx", payload),
            format!(
                "[capink] panic in ctx: {}...",
                "é".repeat(MAX_PAYLOAD_BYTES / 2)
            )
        );

        let at_limit = "x".repeat(MAX_PAYLOAD_BYTES);
        let payload: &(dyn Any + Send) = &at_limit;
        assert_eq!(
            format_panic_line("ctx", payload),
            format!("[capink] panic in ctx: {at_limit}")
        );

        let long_ctx = "c".repeat(MAX_CONTEXT_BYTES + 5);
        let ok = String::from("ok");
        let payload: &(dyn Any + Send) = &ok;
        assert_eq!(
            format_panic_line(&long_ctx, payload),
            format!("[capink] panic in {}...: ok", "c".repeat(MAX_CONTEXT_BYTES))
        );
    }

    #[test]
    fn catch_panic_preserves_values_and_logs_panics_once() {
        let _guard = PANIC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (result, captured) = with_capture(|| catch_panic("ok_ctx", || Some(7u8)));
        assert_eq!(result, Some(Some(7)));
        assert!(captured.is_empty());

        let (result, captured) =
            with_capture(|| catch_panic("wnd_ctx", || -> u8 { panic!("boom {}", 7) }));
        assert_eq!(result, None);
        assert_eq!(captured, "[capink] panic in wnd_ctx: boom 7\n");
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
        assert!(
            captured.starts_with("[capink] panic in "),
            "captured={captured:?}"
        );
        assert!(captured.contains("panic_log.rs:"), "captured={captured:?}");
        assert!(captured.ends_with(": hook boom\n"), "captured={captured:?}");
    }
}
