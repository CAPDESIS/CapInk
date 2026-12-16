#![cfg_attr(not(any(windows, test)), allow(dead_code))]
//! Portable UTF-16 helpers shared by the Windows window modules.

/// Encodes `s` as NUL-terminated UTF-16 (`encode_utf16` + one trailing `0`) for Win32 `*W` APIs.
///
/// Interior NUL code units already present in `s` are preserved; exactly one terminator is appended.
#[inline]
pub(crate) fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::to_wide_z;

    #[test]
    fn appends_exactly_one_nul_terminator() {
        assert_eq!(
            to_wide_z("CapInk"),
            [b'C', b'a', b'p', b'I', b'n', b'k', 0].map(u16::from)
        );
        assert_eq!(to_wide_z(""), [0]);
        assert_eq!(to_wide_z("A\0B"), [u16::from(b'A'), 0, u16::from(b'B'), 0]);
    }

    #[test]
    fn only_one_to_wide_z_definition_and_windows_modules_import_it() {
        use std::path::{Path, PathBuf};

        fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect_rs(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    out.push(path);
                }
            }
        }

        // Split the needle so a plain grep for the helper definition on `src/` reports one hit.
        let needle = concat!("fn to_", "wide_z");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src, &mut files);
        let mut definitions = Vec::new();
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            for (idx, line) in text.lines().enumerate() {
                let trimmed = line.trim_start();
                let is_definition = trimmed.starts_with(&format!("{needle}("))
                    || trimmed.starts_with(&format!("pub {needle}("))
                    || trimmed.starts_with(&format!("pub(crate) {needle}("));
                if is_definition {
                    definitions.push(format!("{}:{}", file.display(), idx + 1));
                }
            }
        }
        assert_eq!(
            definitions.len(),
            1,
            "expected exactly one shared to_wide_z definition, found: {definitions:?}"
        );
        assert!(definitions[0].contains("wide.rs"));

        let windows = src.join("windows");
        for module in ["camera", "overlay", "settings", "toolbar", "tray"] {
            let text = std::fs::read_to_string(windows.join(format!("{module}.rs"))).unwrap();
            assert!(
                text.contains("use crate::wide::to_wide_z;"),
                "windows/{module}.rs must import the shared to_wide_z helper"
            );
            assert!(
                !text.contains(needle),
                "windows/{module}.rs must not define a local to_wide_z"
            );
        }
    }

    #[test]
    fn encodes_non_ascii_and_non_bmp_as_utf16() {
        // "Ajustes" with LATAM accents: ñ (U+00F1), á (U+00E1).
        assert_eq!(to_wide_z("ñá"), [0x00F1, 0x00E1, 0]);
        // U+1F600 GRINNING FACE -> surrogate pair D83D DE00, then terminator.
        assert_eq!(to_wide_z("\u{1F600}"), [0xD83D, 0xDE00, 0]);
    }
}
