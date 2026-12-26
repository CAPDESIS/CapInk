//! At-rest protection of the license token kept in `config.json` (#43).
//!
//! On Windows the token is sealed with DPAPI, which only the same Windows user can open. When DPAPI
//! fails nothing is stored: there is no fallback to clear text. Linux and macOS keep the token in a
//! file created `0600`.

/// Marks a stored value as a DPAPI blob in hex.
const SEALED: &str = "dpapi:";
/// `AccountLicenseConfig::sanitize` cuts longer values, which would destroy a blob.
#[cfg(any(windows, test))]
const MAX_STORED: usize = 16_384;

/// The system call that turns clear bytes into a blob, or back. `None` on failure.
type Cipher = fn(&[u8]) -> Option<Vec<u8>>;

/// The value to write to the config for `token`, or `None` when it cannot be protected.
pub fn seal_token(token: &str) -> Option<String> {
    #[cfg(windows)]
    {
        seal_with(token, dpapi::protect)
    }
    #[cfg(not(windows))]
    {
        Some(token.to_owned())
    }
}

/// The token behind a stored value. Values written before sealing existed pass through; a sealed
/// value that this user and system cannot open yields `None`.
pub fn open_token(stored: &str) -> Option<String> {
    #[cfg(windows)]
    {
        open_with(stored, dpapi::unprotect)
    }
    #[cfg(not(windows))]
    {
        open_with(stored, |_| None)
    }
}

/// The protected form of a token still stored in the clear, when this system can protect it.
pub(crate) fn reseal(stored: &str, seal: fn(&str) -> Option<String>) -> Option<String> {
    if stored.is_empty() || stored.starts_with(SEALED) {
        return None;
    }
    seal(stored).filter(|sealed| sealed != stored)
}

#[cfg(any(windows, test))]
fn seal_with(token: &str, protect: Cipher) -> Option<String> {
    let mut out = String::from(SEALED);
    for byte in protect(token.as_bytes())? {
        for nibble in [byte >> 4, byte & 15] {
            out.push(char::from_digit(u32::from(nibble), 16)?);
        }
    }
    (out.len() <= MAX_STORED).then_some(out)
}

fn open_with(stored: &str, unprotect: Cipher) -> Option<String> {
    let Some(hex) = stored.strip_prefix(SEALED) else {
        return Some(stored.to_owned());
    };
    let mut blob = Vec::new();
    for pair in hex.as_bytes().chunks(2) {
        let [high, low] = pair else {
            return None;
        };
        let digit = |b: &u8| char::from(*b).to_digit(16);
        blob.push(u8::try_from(digit(high)? * 16 + digit(low)?).ok()?);
    }
    String::from_utf8(unprotect(&blob)?).ok()
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;

    /// `CRYPT_INTEGER_BLOB`.
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    /// `CryptProtectData` and `CryptUnprotectData` take the same shape when the optional
    /// description, entropy and prompt are all null.
    // SAFETY: same signature as both crypt32 functions below; callers pass live blobs or null.
    type CryptFn = unsafe extern "system" fn(
        *const Blob,
        *const c_void,
        *const Blob,
        *const c_void,
        *const c_void,
        u32,
        *mut Blob,
    ) -> i32;

    // SAFETY: signatures as documented for crypt32.dll (dpapi.h).
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const c_void,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *const c_void,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }

    // SAFETY: signature as documented for kernel32.dll (winbase.h).
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    pub(super) fn protect(clear: &[u8]) -> Option<Vec<u8>> {
        call(CryptProtectData, clear)
    }

    pub(super) fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
        call(CryptUnprotectData, sealed)
    }

    fn call(crypt: CryptFn, input: &[u8]) -> Option<Vec<u8>> {
        let input_blob = Blob {
            len: u32::try_from(input.len()).ok()?,
            data: input.as_ptr().cast_mut(),
        };
        let mut output = Blob {
            len: 0,
            data: std::ptr::null_mut(),
        };
        let null = std::ptr::null();
        // SAFETY: `input_blob` points at `input`, which DPAPI only reads; the optional arguments
        // are null, and `output` receives a buffer that is freed below with `LocalFree`.
        let ok = unsafe {
            crypt(
                &input_blob,
                null,
                std::ptr::null(),
                null,
                null,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.data.is_null() {
            return None;
        }
        // SAFETY: On success DPAPI returns `len` initialized bytes at `data`, released once here.
        unsafe {
            let bytes = std::slice::from_raw_parts(output.data, output.len as usize).to_vec();
            LocalFree(output.data.cast());
            Some(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Stands in for DPAPI: reversible and unlike the input.
    fn flip(bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.iter().map(|b| b ^ 0x5a).collect())
    }

    #[test]
    fn a_sealed_value_hides_the_token_and_opens_back() {
        let stored = seal_with("CAPINK1.payload.signature", flip).unwrap();
        assert!(stored.starts_with(SEALED));
        assert!(!stored.contains("CAPINK1"));
        assert_eq!(
            open_with(&stored, flip).as_deref(),
            Some("CAPINK1.payload.signature")
        );
    }

    #[test]
    fn failures_store_and_open_nothing() {
        assert_eq!(seal_with("CAPINK1.a.b", |_| None), None);
        assert_eq!(open_with("dpapi:00", |_| None), None);
        for broken in ["dpapi:0", "dpapi:zz", "dpapi:\u{e9}\u{e9}"] {
            assert_eq!(open_with(broken, flip), None, "{broken}");
        }
        assert_eq!(seal_with(&"a".repeat(MAX_STORED), flip), None);
    }

    #[test]
    fn a_token_stored_in_the_clear_still_opens_and_is_resealed_once() {
        assert_eq!(
            open_with("CAPINK1.a.b", |_| None).as_deref(),
            Some("CAPINK1.a.b")
        );
        let seal = |t: &str| seal_with(t, flip);
        let sealed = reseal("CAPINK1.a.b", seal).unwrap();
        assert!(sealed.starts_with(SEALED));
        assert_eq!(reseal(&sealed, seal), None);
        assert_eq!(reseal("", seal), None);
        assert_eq!(reseal("CAPINK1.a.b", |_| None), None);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_for_this_user() {
        let stored = seal_token("CAPINK1.payload.signature").unwrap();
        assert!(stored.starts_with(SEALED) && !stored.contains("CAPINK1"));
        assert_eq!(
            open_token(&stored).as_deref(),
            Some("CAPINK1.payload.signature")
        );
        // The blob ends in its integrity code, so changing the last digit must be noticed.
        let last = if stored.ends_with('0') { "1" } else { "0" };
        let tampered = format!("{}{last}", &stored[..stored.len() - 1]);
        assert_eq!(open_token(&tampered), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_blob_sealed_on_windows_cannot_be_opened_elsewhere() {
        assert_eq!(seal_token("CAPINK1.a.b").as_deref(), Some("CAPINK1.a.b"));
        assert_eq!(open_token("dpapi:00ff"), None);
    }
}
