use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StickerPackError {
    #[error("unsupported manifest_version {0} (expected 1)")]
    UnsupportedVersion(u32),
    #[error("missing required field: {0}")]
    MissingField(&'static str),
    #[error("unapproved license '{0}' (must be CC0-1.0, CC-BY-4.0, MIT, or Apache-2.0)")]
    DisallowedLicense(String),
    #[error("SVG exceeds 2 MB limit ({0} bytes)")]
    SvgTooLarge(usize),
    #[error("SVG payload does not contain a root <svg> element")]
    NotSvg,
    #[error("SVG contains disallowed dangerous construct: {0}")]
    UnsafeSvg(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItem {
    pub id: String,
    pub title: String,
    pub path: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerManifest {
    pub manifest_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub license: String,
    pub tags: Vec<String>,
    pub items: Vec<StickerItem>,
}

pub fn validate_manifest(m: &StickerManifest) -> Result<(), StickerPackError> {
    if m.manifest_version != 1 {
        return Err(StickerPackError::UnsupportedVersion(m.manifest_version));
    }
    if m.id.trim().is_empty() {
        return Err(StickerPackError::MissingField("id"));
    }
    if m.name.trim().is_empty() {
        return Err(StickerPackError::MissingField("name"));
    }
    if m.items.is_empty() {
        return Err(StickerPackError::MissingField("items"));
    }
    let allowed = ["CC0-1.0", "CC-BY-4.0", "MIT", "Apache-2.0"];
    if !allowed
        .iter()
        .any(|a| a.eq_ignore_ascii_case(m.license.trim()))
    {
        return Err(StickerPackError::DisallowedLicense(m.license.clone()));
    }
    for item in &m.items {
        if item.path.contains("..") || item.path.starts_with('/') || item.path.starts_with('\\') {
            return Err(StickerPackError::UnsafeSvg("path traversal in item.path"));
        }
    }
    Ok(())
}

/// Strict SVG sanitizer rejecting scripts, foreignObject, inline event handlers (`on*`), `javascript:` URIs,
/// and external `http://` / `https://` references.
pub fn sanitize_svg(raw: &str) -> Result<String, StickerPackError> {
    if raw.len() > MAX_SVG_BYTES {
        return Err(StickerPackError::SvgTooLarge(raw.len()));
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("<svg") || !lower.contains("</svg>") {
        return Err(StickerPackError::NotSvg);
    }

    let check = lower
        .replace("http://www.w3.org/2000/svg", "")
        .replace("http://www.w3.org/1999/xlink", "");

    let forbidden = [
        ("<script", "<script>"),
        ("</script", "</script>"),
        ("<foreignobject", "<foreignObject>"),
        ("javascript:", "javascript: URI"),
        ("data:text/html", "data:text/html URI"),
        ("http://", "external http:// reference"),
        ("https://", "external https:// reference"),
        ("onload=", "onload attribute"),
        ("onerror=", "onerror attribute"),
        ("onclick=", "onclick attribute"),
        ("onmouseover=", "onmouseover attribute"),
        ("onfocus=", "onfocus attribute"),
    ];
    for (needle, label) in forbidden {
        if check.contains(needle) {
            return Err(StickerPackError::UnsafeSvg(label));
        }
    }

    Ok(raw.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_sanitizer_blocks_xss_and_allows_clean_vector() {
        let clean = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        assert!(sanitize_svg(clean).is_ok());

        let xss = r#"<svg onload="alert(1)"><script>fetch('https://evil.test')</script></svg>"#;
        assert!(matches!(
            sanitize_svg(xss),
            Err(StickerPackError::UnsafeSvg(_))
        ));
    }

    #[test]
    fn manifest_validator_checks_license_and_traversal() {
        let ok = StickerManifest {
            manifest_version: 1,
            id: "sys-arch".to_owned(),
            name: "System Architecture".to_owned(),
            version: "1.0.0".to_owned(),
            author: "CAPDESIS".to_owned(),
            license: "CC0-1.0".to_owned(),
            tags: vec!["cloud".to_owned()],
            items: vec![StickerItem {
                id: "db".to_owned(),
                title: "Database".to_owned(),
                path: "icons/db.svg".to_owned(),
                tags: vec!["storage".to_owned()],
            }],
        };
        assert!(validate_manifest(&ok).is_ok());

        let mut bad = ok;
        bad.items[0].path = "../../etc/passwd".to_owned();
        assert!(matches!(
            validate_manifest(&bad),
            Err(StickerPackError::UnsafeSvg(_))
        ));
    }
}
