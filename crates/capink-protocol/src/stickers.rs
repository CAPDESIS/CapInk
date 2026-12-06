use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path};
use thiserror::Error;

pub const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
const MAX_SVG_DEPTH: usize = 64;
const MAX_SVG_ELEMENTS: usize = 10_000;
const MAX_SVG_ATTRS: usize = 32;

const ALLOWED_ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "path",
    "circle",
    "ellipse",
    "rect",
    "line",
    "polyline",
    "polygon",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "title",
    "desc",
];

const ALLOWED_ATTRS: &[&str] = &[
    "xmlns",
    "xmlns:xlink",
    "version",
    "viewBox",
    "width",
    "height",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "fx",
    "fy",
    "dx",
    "dy",
    "d",
    "points",
    "fill",
    "fill-opacity",
    "fill-rule",
    "clip-rule",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-opacity",
    "opacity",
    "stop-color",
    "stop-opacity",
    "offset",
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "transform",
    "preserveAspectRatio",
    "href",
    "xlink:href",
    "id",
    "title",
];

fn canonical_attr_name(raw_name: &str) -> Option<&'static str> {
    ALLOWED_ATTRS
        .iter()
        .copied()
        .find(|attr| attr.eq_ignore_ascii_case(raw_name))
}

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

fn is_windows_reserved_stem(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_safe_slug(slug: &str, err_msg: &'static str) -> Result<(), StickerPackError> {
    if slug.is_empty()
        || slug.len() > 128
        || slug.starts_with('.')
        || slug.contains("..")
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        || is_windows_reserved_stem(slug)
    {
        return Err(StickerPackError::UnsafeSvg(err_msg));
    }
    Ok(())
}

pub fn validate_manifest(m: &StickerManifest) -> Result<(), StickerPackError> {
    if m.manifest_version != 1 {
        return Err(StickerPackError::UnsupportedVersion(m.manifest_version));
    }
    if m.id.trim().is_empty() {
        return Err(StickerPackError::MissingField("id"));
    }
    validate_safe_slug(&m.id, "unsafe manifest id")?;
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
    let mut seen_item_ids = HashSet::with_capacity(m.items.len());
    for item in &m.items {
        validate_safe_slug(&item.id, "unsafe sticker item.id")?;
        if !seen_item_ids.insert(item.id.as_str()) {
            return Err(StickerPackError::UnsafeSvg("duplicate sticker item.id"));
        }
        validate_sticker_path(&item.path)?;
    }
    Ok(())
}

fn validate_sticker_path(raw_path: &str) -> Result<(), StickerPackError> {
    if raw_path.is_empty()
        || raw_path.contains('\\')
        || raw_path.contains(':')
        || raw_path.contains("..")
        || raw_path.starts_with('/')
        || raw_path.bytes().any(|b| b < 0x20 || b == 0x7F)
        || raw_path.split('/').any(|seg| {
            seg.is_empty()
                || seg == "."
                || seg.ends_with('.')
                || seg.ends_with(' ')
                || is_windows_reserved_stem(seg)
        })
    {
        return Err(StickerPackError::UnsafeSvg("unsafe sticker item.path"));
    }

    let path = Path::new(raw_path);
    let mut component_count = 0usize;
    for comp in path.components() {
        match comp {
            Component::Normal(seg) if !seg.is_empty() => {
                let Some(seg_str) = seg.to_str() else {
                    return Err(StickerPackError::UnsafeSvg("non-UTF-8 sticker item.path"));
                };
                if seg_str.ends_with('.')
                    || seg_str.ends_with(' ')
                    || is_windows_reserved_stem(seg_str)
                {
                    return Err(StickerPackError::UnsafeSvg("unsafe sticker item.path"));
                }
                component_count += 1;
            }
            _ => return Err(StickerPackError::UnsafeSvg("path traversal in item.path")),
        }
    }
    if component_count == 0 {
        return Err(StickerPackError::UnsafeSvg("empty sticker item.path"));
    }

    let has_svg_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if !has_svg_ext || !raw_path.to_ascii_lowercase().ends_with(".svg") {
        return Err(StickerPackError::UnsafeSvg("item.path must end in .svg"));
    }
    Ok(())
}

#[derive(Debug)]
struct SvgElement {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<SvgChild>,
}

#[derive(Debug)]
enum SvgChild {
    Element(SvgElement),
    Text(String),
}

struct XmlParser<'a> {
    src: &'a str,
    pos: usize,
    element_count: usize,
}

impl<'a> XmlParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            element_count: 0,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn skip_ws(&mut self) {
        let rest = self.rest();
        let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        self.pos = self.src.len() - trimmed.len();
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.rest().starts_with(pat)
    }

    fn read_name(&mut self) -> &'a str {
        let start = self.pos;
        let bytes = self.rest().as_bytes();
        let Some(&first) = bytes.first() else {
            return "";
        };
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return "";
        }
        let mut len = 1usize;
        while len < bytes.len() {
            let b = bytes[len];
            if !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'-')) {
                break;
            }
            len += 1;
        }
        self.pos = start + len;
        &self.src[start..self.pos]
    }

    fn reject_prolog_or_comment(&self) -> Result<(), StickerPackError> {
        if self.starts_with("<!") {
            return Err(StickerPackError::UnsafeSvg(
                "DOCTYPE, ENTITY, comment, or CDATA is disallowed",
            ));
        }
        if self.starts_with("<?") {
            return Err(StickerPackError::UnsafeSvg(
                "processing instruction is disallowed",
            ));
        }
        Ok(())
    }

    fn parse_document(&mut self) -> Result<SvgElement, StickerPackError> {
        self.skip_ws();
        if self.is_eof() {
            return Err(StickerPackError::NotSvg);
        }
        self.reject_prolog_or_comment()?;
        if !self.starts_with("<") {
            return Err(StickerPackError::NotSvg);
        }

        let root = self.parse_element(0)?;
        self.skip_ws();
        if !self.is_eof() {
            self.reject_prolog_or_comment()?;
            return Err(StickerPackError::UnsafeSvg(
                "trailing content after root </svg>",
            ));
        }
        Ok(root)
    }

    fn parse_element(&mut self, depth: usize) -> Result<SvgElement, StickerPackError> {
        if depth > MAX_SVG_DEPTH {
            return Err(StickerPackError::UnsafeSvg("SVG nesting exceeds limit"));
        }
        self.element_count += 1;
        if self.element_count > MAX_SVG_ELEMENTS {
            return Err(StickerPackError::UnsafeSvg(
                "SVG element count exceeds limit",
            ));
        }

        self.reject_prolog_or_comment()?;
        if !self.starts_with("<") || self.starts_with("</") {
            return Err(StickerPackError::NotSvg);
        }
        self.pos += 1; // '<'

        let name = self.read_name();
        if name.is_empty() {
            return Err(StickerPackError::NotSvg);
        }
        if !ALLOWED_ELEMENTS.contains(&name) {
            return Err(StickerPackError::UnsafeSvg("disallowed SVG element"));
        }
        if depth == 0 && name != "svg" {
            return Err(StickerPackError::NotSvg);
        }
        if depth > 0 && name == "svg" {
            return Err(StickerPackError::UnsafeSvg("nested <svg> is disallowed"));
        }

        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut seen_attr_names: Vec<&'static str> = Vec::new();
        let mut self_closing = false;

        loop {
            let before_ws = self.pos;
            self.skip_ws();
            let had_ws = self.pos > before_ws;

            if self.starts_with("/>") {
                self.pos += 2;
                self_closing = true;
                break;
            }
            if self.starts_with(">") {
                self.pos += 1;
                break;
            }
            if self.is_eof() {
                return Err(StickerPackError::NotSvg);
            }
            if !had_ws {
                return Err(StickerPackError::UnsafeSvg("malformed element attribute"));
            }

            if attrs.len() >= MAX_SVG_ATTRS {
                return Err(StickerPackError::UnsafeSvg(
                    "too many attributes on element",
                ));
            }

            let attr_name = self.read_name();
            if attr_name.is_empty() {
                return Err(StickerPackError::UnsafeSvg("malformed attribute name"));
            }
            self.skip_ws();
            if !self.starts_with("=") {
                return Err(StickerPackError::UnsafeSvg("missing '=' after attribute"));
            }
            self.pos += 1;
            self.skip_ws();

            let quote = match self.rest().as_bytes().first().copied() {
                Some(b'"') => '"',
                Some(b'\'') => '\'',
                _ => return Err(StickerPackError::UnsafeSvg("unquoted attribute value")),
            };
            self.pos += 1;

            let val_start = self.pos;
            let Some(rel_end) = self.rest().find(quote) else {
                return Err(StickerPackError::NotSvg);
            };
            let raw_val = &self.src[val_start..val_start + rel_end];
            if raw_val.contains('<') {
                return Err(StickerPackError::UnsafeSvg("raw '<' in attribute value"));
            }
            self.pos = val_start + rel_end + 1;

            let Some(canonical_name) = canonical_attr_name(attr_name) else {
                return Err(StickerPackError::UnsafeSvg("disallowed attribute"));
            };
            if matches!(canonical_name, "href" | "xlink:href")
                && !matches!(name, "linearGradient" | "radialGradient")
            {
                return Err(StickerPackError::UnsafeSvg(
                    "href is only allowed on gradient elements",
                ));
            }
            if seen_attr_names.contains(&canonical_name) {
                return Err(StickerPackError::UnsafeSvg("duplicate attribute name"));
            }
            seen_attr_names.push(canonical_name);

            let clean_val = validate_and_decode_attr(canonical_name, raw_val)?;
            attrs.push((canonical_name.to_owned(), clean_val));
        }

        if self_closing {
            return Ok(SvgElement {
                name: name.to_owned(),
                attrs,
                children: Vec::new(),
            });
        }

        let mut children = Vec::new();
        let allow_text = matches!(name, "title" | "desc");

        loop {
            if self.is_eof() {
                return Err(StickerPackError::NotSvg);
            }
            if let Some(rel_lt) = self.rest().find('<') {
                if rel_lt > 0 {
                    let raw_text = &self.src[self.pos..self.pos + rel_lt];
                    self.pos += rel_lt;
                    if !raw_text.trim().is_empty() {
                        if !allow_text {
                            return Err(StickerPackError::UnsafeSvg("disallowed text content"));
                        }
                        if has_illegal_xml_control(raw_text) {
                            return Err(StickerPackError::UnsafeSvg(
                                "illegal XML control character in text",
                            ));
                        }
                        let decoded = decode_safe_xml_entities(raw_text)?;
                        children.push(SvgChild::Text(decoded));
                    }
                }

                self.reject_prolog_or_comment()?;
                if self.starts_with("</") {
                    self.pos += 2;
                    let close_name = self.read_name();
                    self.skip_ws();
                    if !self.starts_with(">") || close_name != name {
                        return Err(StickerPackError::NotSvg);
                    }
                    self.pos += 1;
                    break;
                }

                if allow_text {
                    return Err(StickerPackError::UnsafeSvg(
                        "child elements are disallowed inside <title> or <desc>",
                    ));
                }

                let child = self.parse_element(depth + 1)?;
                children.push(SvgChild::Element(child));
            } else {
                return Err(StickerPackError::NotSvg);
            }
        }

        Ok(SvgElement {
            name: name.to_owned(),
            attrs,
            children,
        })
    }
}

/// Returns `true` when `s` contains NUL or illegal XML 1.0 C0/DEL/C1 control characters.
#[inline]
fn has_illegal_xml_control(s: &str) -> bool {
    s.chars().any(|c| {
        let code = c as u32;
        (code < 0x20 && !matches!(c, '\t' | '\n' | '\r'))
            || code == 0x7F
            || (0x80..=0x9F).contains(&code)
    })
}

fn is_safe_svg_paint(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.contains("//") || trimmed.contains('\\') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "none" | "currentcolor" | "transparent" | "inherit" | "context-fill" | "context-stroke"
    ) {
        return true;
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if let Some(rest) = lower.strip_prefix("url(").and_then(|s| s.strip_suffix(')')) {
        let inner = rest.trim();
        let unquoted = if inner.len() >= 2
            && ((inner.starts_with('\'') && inner.ends_with('\''))
                || (inner.starts_with('"') && inner.ends_with('"')))
        {
            &inner[1..inner.len() - 1]
        } else {
            inner
        };
        return unquoted.starts_with('#')
            && unquoted.len() >= 2
            && unquoted[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    }
    if (lower.starts_with("rgb(")
        || lower.starts_with("rgba(")
        || lower.starts_with("hsl(")
        || lower.starts_with("hsla("))
        && lower.ends_with(')')
        && let Some(open) = lower.find('(')
    {
        let inside = &lower[open + 1..lower.len() - 1];
        return !inside.is_empty()
            && inside.bytes().all(|b| {
                b.is_ascii_digit() || matches!(b, b',' | b'.' | b'%' | b' ' | b'/' | b'-' | b'+')
            });
    }
    trimmed.len() <= 32 && trimmed.bytes().all(|b| b.is_ascii_alphabetic())
}

fn decode_safe_xml_entities(raw: &str) -> Result<String, StickerPackError> {
    if !raw.contains('&') {
        return Ok(raw.to_owned());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx..];
        if after_amp.starts_with("&#") {
            return Err(StickerPackError::UnsafeSvg(
                "numeric XML character entity is disallowed",
            ));
        }
        let Some(semi_idx) = after_amp.find(';') else {
            return Err(StickerPackError::UnsafeSvg("malformed XML entity"));
        };
        let entity = &after_amp[..=semi_idx];
        match entity {
            "&amp;" => out.push('&'),
            "&lt;" => out.push('<'),
            "&gt;" => out.push('>'),
            "&quot;" => out.push('"'),
            "&apos;" => out.push('\''),
            _ => {
                return Err(StickerPackError::UnsafeSvg(
                    "unknown named XML entity is disallowed",
                ));
            }
        }
        rest = &after_amp[semi_idx + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn is_valid_xml_ncname(val: &str) -> bool {
    let bytes = val.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn validate_and_decode_attr(
    canonical_name: &str,
    raw_val: &str,
) -> Result<String, StickerPackError> {
    if !ALLOWED_ATTRS.contains(&canonical_name) {
        return Err(StickerPackError::UnsafeSvg("disallowed attribute"));
    }

    if canonical_name == "xmlns" {
        if raw_val != "http://www.w3.org/2000/svg" {
            return Err(StickerPackError::UnsafeSvg("disallowed xmlns namespace"));
        }
        return Ok(raw_val.to_owned());
    }
    if canonical_name == "xmlns:xlink" {
        if raw_val != "http://www.w3.org/1999/xlink" {
            return Err(StickerPackError::UnsafeSvg(
                "disallowed xmlns:xlink namespace",
            ));
        }
        return Ok(raw_val.to_owned());
    }
    if canonical_name == "id" {
        if !is_valid_xml_ncname(raw_val) {
            return Err(StickerPackError::UnsafeSvg("invalid SVG id attribute"));
        }
        return Ok(raw_val.to_owned());
    }

    if matches!(canonical_name, "href" | "xlink:href") {
        if raw_val.contains('&') {
            return Err(StickerPackError::UnsafeSvg(
                "XML entities are disallowed in href",
            ));
        }
        if !raw_val.starts_with('#') || raw_val.len() < 2 {
            return Err(StickerPackError::UnsafeSvg(
                "href must reference a local #id fragment",
            ));
        }
        if !raw_val[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(StickerPackError::UnsafeSvg("invalid href fragment id"));
        }
        return Ok(raw_val.to_owned());
    }

    // Zero-alloc fast path for plain safe attribute values (numbers, hex colors, IDs, paths)
    if has_illegal_xml_control(raw_val) {
        return Err(StickerPackError::UnsafeSvg(
            "illegal XML control character in attribute",
        ));
    }
    if !raw_val
        .as_bytes()
        .iter()
        .any(|&b| matches!(b, b'&' | b'\\' | b'/' | b':' | b'('))
    {
        if matches!(canonical_name, "fill" | "stroke" | "stop-color") && !is_safe_svg_paint(raw_val)
        {
            return Err(StickerPackError::UnsafeSvg("invalid SVG paint attribute"));
        }
        return Ok(raw_val.to_owned());
    }

    let decoded = decode_safe_xml_entities(raw_val)?;
    if decoded.contains('\\') || decoded.contains("/*") {
        return Err(StickerPackError::UnsafeSvg(
            "CSS escapes and comments are disallowed in attribute",
        ));
    }

    let compact_lower: String = decoded
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && !c.is_control())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    for forbidden_scheme in [
        "javascript:",
        "vbscript:",
        "data:",
        "http://",
        "https://",
        "file:",
        "blob:",
        "ftp:",
    ] {
        if compact_lower.contains(forbidden_scheme) {
            return Err(StickerPackError::UnsafeSvg(
                "forbidden URI scheme in attribute",
            ));
        }
    }
    if compact_lower.contains("//") {
        return Err(StickerPackError::UnsafeSvg(
            "protocol-relative url() reference",
        ));
    }

    let mut url_cursor = 0usize;
    while let Some(rel_idx) = compact_lower[url_cursor..].find("url(") {
        let after_open = url_cursor + rel_idx + 4;
        let rest_url = &compact_lower[after_open..];
        let Some(close_rel) = rest_url.find(')') else {
            return Err(StickerPackError::UnsafeSvg("unclosed url() reference"));
        };
        let inner = &rest_url[..close_rel];
        let unquoted = if inner.len() >= 2
            && ((inner.starts_with('"') && inner.ends_with('"'))
                || (inner.starts_with('\'') && inner.ends_with('\'')))
        {
            &inner[1..inner.len() - 1]
        } else {
            inner
        };
        if unquoted.starts_with("//") {
            return Err(StickerPackError::UnsafeSvg(
                "protocol-relative url() reference",
            ));
        }
        if !unquoted.starts_with('#') || unquoted.len() < 2 {
            return Err(StickerPackError::UnsafeSvg("external url() reference"));
        }
        if !unquoted[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(StickerPackError::UnsafeSvg("invalid url() fragment id"));
        }
        url_cursor = after_open + close_rel + 1;
    }

    if matches!(canonical_name, "fill" | "stroke" | "stop-color") && !is_safe_svg_paint(&decoded) {
        return Err(StickerPackError::UnsafeSvg("invalid SVG paint attribute"));
    }

    Ok(decoded)
}

fn push_escaped_attr(out: &mut String, val: &str) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn push_escaped_text(out: &mut String, val: &str) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn serialize_element(el: &SvgElement, out: &mut String) {
    out.push('<');
    out.push_str(&el.name);
    for (k, v) in &el.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        push_escaped_attr(out, v);
        out.push('"');
    }

    if el.children.is_empty() && el.name != "svg" {
        out.push_str("/>");
        return;
    }

    out.push('>');
    for child in &el.children {
        match child {
            SvgChild::Element(sub) => serialize_element(sub, out),
            SvgChild::Text(t) => push_escaped_text(out, t),
        }
    }
    out.push_str("</");
    out.push_str(&el.name);
    out.push('>');
}

/// Strict pure-Rust XML tokenizer/AST allowlist SVG sanitizer and canonical re-serializer.
pub fn sanitize_svg(raw: &str) -> Result<String, StickerPackError> {
    if raw.len() > MAX_SVG_BYTES {
        return Err(StickerPackError::SvgTooLarge(raw.len()));
    }
    let trimmed = raw.trim_start_matches('\u{FEFF}');
    let mut parser = XmlParser::new(trimmed);
    let ast = parser.parse_document()?;
    let mut out = String::with_capacity(trimmed.len());
    serialize_element(&ast, &mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_sanitizer_blocks_xss_and_allows_clean_vector() {
        let clean = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        assert_eq!(sanitize_svg(clean).unwrap(), clean);

        let gradient = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24">"#,
            r##"<defs><linearGradient id="g"><stop offset="0%" stop-color="#4F7CFF"/></linearGradient></defs>"##,
            r##"<g><rect width="20" height="20" fill="url(#g)"/><circle cx="10" cy="10" r="4"/><title>Icon &amp; Badge</title><desc>Safe</desc></g></svg>"##
        );
        assert_eq!(sanitize_svg(gradient).unwrap(), gradient);

        let xss = r#"<svg onload="alert(1)"><script>fetch('https://evil.test')</script></svg>"#;
        assert!(matches!(
            sanitize_svg(xss),
            Err(StickerPackError::UnsafeSvg(_))
        ));
    }

    #[test]
    fn svg_sanitizer_blocks_all_known_bypasses() {
        let bypasses = [
            // Whitespace around '=' on event handler
            r#"<svg viewBox="0 0 10 10" onload = "alert(1)"><path d="M0 0"/></svg>"#,
            // Namespaced script tag
            r#"<svg xmlns:svg="http://www.w3.org/2000/svg"><svg:script>alert(1)</svg:script></svg>"#,
            // Disallowed SMIL animation and foreignObject
            r#"<svg><animate attributeName="href" to="javascript:alert(1)"/></svg>"#,
            r#"<svg><foreignObject><body xmlns="http://www.w3.org/1999/xhtml"/></foreignObject></svg>"#,
            // Namespace prefix spoofing
            r#"<svg xmlns="http://www.w3.org/2000/svg.evil.test"><path d="M0 0"/></svg>"#,
            // Entity-encoded javascript: URI
            r#"<svg><path href="&#x6a;avascript:alert(1)" d="M0 0"/></svg>"#,
            r#"<svg xmlns:xlink="http://www.w3.org/1999/xlink"><rect xlink:href="&#106;avascript:alert(1)"/></svg>"#,
            // External href / style / src
            r#"<svg><path href="https://evil.test/#id" d="M0 0"/></svg>"#,
            r#"<svg><path style="fill:url(https://evil.test/x)" d="M0 0"/></svg>"#,
            r#"<svg><rect src="https://evil.test/x"/></svg>"#,
            r#"<svg><rect fill="url(https://evil.test/x)"/></svg>"#,
            // XML prolog / DOCTYPE / ENTITY / comment
            r#"<!DOCTYPE svg><svg><path d="M0 0"/></svg>"#,
            r#"<!ENTITY xxe SYSTEM "file:///etc/passwd"><svg/>"#,
            r#"<?xml version="1.0"?><svg><path d="M0 0"/></svg>"#,
            r#"<svg><!-- comment --><path d="M0 0"/></svg>"#,
            // Non-svg root
            r#"<g><path d="M0 0"/></g>"#,
            r#"<div><svg><path d="M0 0"/></svg></div>"#,
            // NUL / C0 control chars
            "<svg><path d=\"M0\x00 0\"/></svg>",
            "<svg><title>Bad\x07Title</title></svg>",
        ];

        for payload in bypasses {
            assert!(
                sanitize_svg(payload).is_err(),
                "expected sanitizer to reject payload: {payload}"
            );
        }
        assert!(is_windows_reserved_stem("CON .svg"));
        assert!(is_windows_reserved_stem("nul .svg"));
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

        let bad_paths = [
            "../../etc/passwd",
            "icons/../../secret.svg",
            "/etc/passwd.svg",
            "\\windows\\system32.svg",
            "C:evil.svg",
            "C:\\evil.svg",
            "icons/evil.svg\0.png",
            "icons/not_svg.png",
            ".svg",
            "",
        ];
        for path in bad_paths {
            let mut bad = ok.clone();
            bad.items[0].path = path.to_owned();
            assert!(
                matches!(validate_manifest(&bad), Err(StickerPackError::UnsafeSvg(_))),
                "expected manifest validator to reject path: {path:?}"
            );
        }
    }

    #[test]
    fn manifest_validation_covers_all_errors_and_licenses() {
        let base = StickerManifest {
            manifest_version: 1,
            id: "sys-arch".to_owned(),
            name: "System Architecture".to_owned(),
            version: "1.0.0".to_owned(),
            author: "CAPDESIS".to_owned(),
            license: "CC0-1.0".to_owned(),
            tags: vec![],
            items: vec![StickerItem {
                id: "db".to_owned(),
                title: "Database".to_owned(),
                path: "icons/db.svg".to_owned(),
                tags: vec![],
            }],
        };

        let mut bad_ver = base.clone();
        bad_ver.manifest_version = 2;
        assert_eq!(
            validate_manifest(&bad_ver),
            Err(StickerPackError::UnsupportedVersion(2))
        );

        let mut missing_id = base.clone();
        missing_id.id = "  ".to_owned();
        assert_eq!(
            validate_manifest(&missing_id),
            Err(StickerPackError::MissingField("id"))
        );

        let mut missing_name = base.clone();
        missing_name.name = "\t".to_owned();
        assert_eq!(
            validate_manifest(&missing_name),
            Err(StickerPackError::MissingField("name"))
        );

        let mut missing_items = base.clone();
        missing_items.items.clear();
        assert_eq!(
            validate_manifest(&missing_items),
            Err(StickerPackError::MissingField("items"))
        );

        let mut bad_lic = base.clone();
        bad_lic.license = "GPL-3.0".to_owned();
        assert_eq!(
            validate_manifest(&bad_lic),
            Err(StickerPackError::DisallowedLicense("GPL-3.0".to_owned()))
        );

        for lic in ["cc-by-4.0", "MIT", "mit", "Apache-2.0", "apache-2.0"] {
            let mut ok_lic = base.clone();
            ok_lic.license = lic.to_owned();
            assert_eq!(validate_manifest(&ok_lic), Ok(()), "license={lic}");
        }

        let mut cur_dir = base.clone();
        cur_dir.items[0].path = "./icons/a.svg".to_owned();
        assert!(matches!(
            validate_manifest(&cur_dir),
            Err(StickerPackError::UnsafeSvg(_))
        ));

        let mut upper_ext = base;
        upper_ext.items[0].path = "icons/A.SVG".to_owned();
        assert_eq!(validate_manifest(&upper_ext), Ok(()));
    }

    #[test]
    fn svg_sanitizer_limits_entities_href_and_malformed_xml() {
        // SvgTooLarge
        let oversized = format!("<svg>{}</svg>", " ".repeat(MAX_SVG_BYTES));
        assert_eq!(
            sanitize_svg(&oversized),
            Err(StickerPackError::SvgTooLarge(oversized.len()))
        );

        // NotSvg cases
        for not_svg in [
            "",
            "   \n\t ",
            "plain text",
            "<g><path d='M0 0'/></g>",
            "<svg><g></svg>",
            "<svg",
        ] {
            assert_eq!(
                sanitize_svg(not_svg),
                Err(StickerPackError::NotSvg),
                "payload={not_svg:?}"
            );
        }

        // Depth limit: 64 allowed, 65 rejected
        let ok_64 = format!("<svg>{}{}</svg>", "<g>".repeat(64), "</g>".repeat(64));
        assert!(sanitize_svg(&ok_64).is_ok());
        let bad_65 = format!("<svg>{}{}</svg>", "<g>".repeat(65), "</g>".repeat(65));
        assert_eq!(
            sanitize_svg(&bad_65),
            Err(StickerPackError::UnsafeSvg("SVG nesting exceeds limit"))
        );

        // Element limit: 10_000 total (<svg> + 9_999 <path/>) ok, 10_001 rejected
        let bad_elements = format!("<svg>{}</svg>", "<path/>".repeat(10_000));
        assert_eq!(
            sanitize_svg(&bad_elements),
            Err(StickerPackError::UnsafeSvg(
                "SVG element count exceeds limit"
            ))
        );

        // Attribute limit: > MAX_SVG_ATTRS allowed attributes rejected
        let attrs_over: String = ALLOWED_ATTRS
            .iter()
            .filter(|a| !matches!(**a, "xmlns" | "xmlns:xlink" | "href" | "xlink:href"))
            .take(MAX_SVG_ATTRS + 1)
            .map(|a| match *a {
                "fill" | "stroke" | "stop-color" => format!(" {a}=\"#000\""),
                "id" => format!(" {a}=\"id1\""),
                _ => format!(" {a}=\"1\""),
            })
            .collect();
        let bad_attrs = format!("<svg{attrs_over}/>");
        assert_eq!(
            sanitize_svg(&bad_attrs),
            Err(StickerPackError::UnsafeSvg(
                "too many attributes on element"
            ))
        );

        // Duplicate case-insensitive attribute
        assert_eq!(
            sanitize_svg(r##"<svg><rect fill="#000" FILL="#fff"/></svg>"##),
            Err(StickerPackError::UnsafeSvg("duplicate attribute name"))
        );

        // Text inside <g>
        assert_eq!(
            sanitize_svg("<svg><g>hello</g></svg>"),
            Err(StickerPackError::UnsafeSvg("disallowed text content"))
        );

        // Trailing content after </svg>
        assert_eq!(
            sanitize_svg("<svg></svg><svg></svg>"),
            Err(StickerPackError::UnsafeSvg(
                "trailing content after root </svg>"
            ))
        );

        // Unknown / malformed / numeric entities
        assert_eq!(
            sanitize_svg("<svg><title>&nbsp;</title></svg>"),
            Err(StickerPackError::UnsafeSvg(
                "unknown named XML entity is disallowed"
            ))
        );
        assert_eq!(
            sanitize_svg("<svg><title>&amp</title></svg>"),
            Err(StickerPackError::UnsafeSvg("malformed XML entity"))
        );
        assert_eq!(
            sanitize_svg("<svg><title>&#65;</title></svg>"),
            Err(StickerPackError::UnsafeSvg(
                "numeric XML character entity is disallowed"
            ))
        );

        // Forbidden schemes: vbscript:, data:, file:
        for attr_val in [
            "vbscript:msgbox(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
        ] {
            let payload = format!(r#"<svg><rect fill="{attr_val}"/></svg>"#);
            assert_eq!(
                sanitize_svg(&payload),
                Err(StickerPackError::UnsafeSvg(
                    "forbidden URI scheme in attribute"
                ))
            );
        }

        // href validation on gradient elements & rejection on non-gradient elements
        assert_eq!(
            sanitize_svg(r##"<svg><linearGradient href="#"/></svg>"##),
            Err(StickerPackError::UnsafeSvg(
                "href must reference a local #id fragment"
            ))
        );
        assert_eq!(
            sanitize_svg(r##"<svg><linearGradient href="#a/b"/></svg>"##),
            Err(StickerPackError::UnsafeSvg("invalid href fragment id"))
        );
        assert_eq!(
            sanitize_svg(r##"<svg><path href="#grad-1"/></svg>"##),
            Err(StickerPackError::UnsafeSvg(
                "href is only allowed on gradient elements"
            ))
        );

        // Multi-url() bypass regression & unclosed/invalid url()
        assert!(matches!(
            sanitize_svg(r##"<svg><rect fill="url(#ok) url(//evil.test/x)"/></svg>"##),
            Err(StickerPackError::UnsafeSvg(_))
        ));
        assert!(matches!(
            sanitize_svg(r##"<svg><rect fill="url(#ok"/></svg>"##),
            Err(StickerPackError::UnsafeSvg(_))
        ));
        assert!(matches!(
            sanitize_svg(r##"<svg><rect fill="url(#a/b)"/></svg>"##),
            Err(StickerPackError::UnsafeSvg(_))
        ));

        // Positive normalization: BOM stripping, <svg/> -> <svg></svg>, single -> double quotes, gradient xlink:href="#grad-1", entities
        assert_eq!(sanitize_svg("\u{FEFF}<svg/>").unwrap(), "<svg></svg>");
        assert_eq!(
            sanitize_svg(r##"<svg viewBox='0 0 10 10'><linearGradient xlink:href='#grad-1'/><path fill="url('#ok')"/><title title='&lt;&gt;&quot;&apos;'>&lt;&gt;&quot;&apos;</title></svg>"##).unwrap(),
            r##"<svg viewBox="0 0 10 10"><linearGradient xlink:href="#grad-1"/><path fill="url('#ok')"/><title title="&lt;&gt;&quot;'">&lt;&gt;"'</title></svg>"##
        );
    }

    #[test]
    fn svg_strict_allowlist_xml_names_and_path_hardening() {
        // Strict allowlist blocks xml:base, class, style, src, action, formaction, background, poster, data, data-*, on*
        for attr_svg in [
            r#"<svg xml:base="//evil.test/"><path d="M0 0"/></svg>"#,
            r#"<svg class="icon"><path d="M0 0"/></svg>"#,
            r#"<svg data-foo="bar"/>"#,
            r#"<svg action="https://evil.test"/>"#,
            r#"<svg formaction="https://evil.test"/>"#,
            r#"<svg background="x"/>"#,
            r#"<svg poster="x"/>"#,
            r#"<svg data="x"/>"#,
            r#"<svg ONLOAD="alert(1)"/>"#,
            r#"<svg xmlns:xlink="https://evil.test"/>"#,
            r#"<svg><rect fill="url(foo.svg#a)"/></svg>"#,
            r#"<svg 1attr="val"/>"#,
            r#"<svg -attr="val"/>"#,
            r#"<svg attr.name="val"/>"#,
        ] {
            assert!(
                matches!(sanitize_svg(attr_svg), Err(StickerPackError::UnsafeSvg(_))),
                "expected UnsafeSvg for: {attr_svg}"
            );
        }

        // Digit-leading element name rejected
        assert_eq!(sanitize_svg("<1svg/>"), Err(StickerPackError::NotSvg));

        // Case-insensitive allowlisted attributes are canonicalized and quoted url('#ok') succeeds
        let ok_svg = r##"<svg VIEWBOX="0 0 24 24" Version="1.1"><rect x="0" y="0" width="24" height="24" fill="url('#ok')" stroke-width="2" opacity="0.9"/></svg>"##;
        let expected_svg = r##"<svg viewBox="0 0 24 24" version="1.1"><rect x="0" y="0" width="24" height="24" fill="url('#ok')" stroke-width="2" opacity="0.9"/></svg>"##;
        assert_eq!(sanitize_svg(ok_svg).unwrap(), expected_svg);

        // Path validation rejects interior backslash and control characters
        let base = StickerManifest {
            manifest_version: 1,
            id: "sys-arch".to_owned(),
            name: "System Architecture".to_owned(),
            version: "1.0.0".to_owned(),
            author: "CAPDESIS".to_owned(),
            license: "CC0-1.0".to_owned(),
            tags: vec![],
            items: vec![StickerItem {
                id: "db".to_owned(),
                title: "Database".to_owned(),
                path: "icons/db.svg".to_owned(),
                tags: vec![],
            }],
        };
        for bad_path in [
            r"icons\db.svg",
            "icons/db\x07.svg",
            "icons/db\n.svg",
            "icons/db\x7F.svg",
        ] {
            let mut m = base.clone();
            m.items[0].path = bad_path.to_owned();
            assert!(
                matches!(validate_manifest(&m), Err(StickerPackError::UnsafeSvg(_))),
                "expected UnsafeSvg for path {bad_path:?}"
            );
        }
    }

    #[test]
    fn svg_sanitizer_rejects_css_escapes_comments_schemes_title_children_and_nested_svg() {
        for payload in [
            // CSS escape bypasses
            r#"<svg><rect fill="u\72l(https://evil.test/x)"/></svg>"#,
            r#"<svg><rect fill="url(\#ok)"/></svg>"#,
            // CSS comment bypasses
            r#"<svg><rect fill="url(/*comment*/#ok)"/></svg>"#,
            r#"<svg><rect fill="u/*x*/rl(https://evil.test/x)"/></svg>"#,
            // blob: and ftp: schemes
            r#"<svg><rect fill="blob:https://evil.test/123"/></svg>"#,
            r#"<svg><rect fill="ftp://evil.test/x"/></svg>"#,
            // Nested tags inside <title> or <desc>
            r#"<svg><title><script>alert(1)</script></title></svg>"#,
            r#"<svg><title>hi<g/>there</title></svg>"#,
            r#"<svg><desc><path d="M0 0"/></desc></svg>"#,
            // Nested <svg>
            r#"<svg><svg><path d="M0 0"/></svg></svg>"#,
            r#"<svg><g><svg/></g></svg>"#,
        ] {
            assert!(
                matches!(sanitize_svg(payload), Err(StickerPackError::UnsafeSvg(_))),
                "expected UnsafeSvg for payload: {payload}"
            );
        }
    }

    #[test]
    fn svg_sanitizer_canonicalizes_mixed_case_attributes() {
        let input = concat!(
            r#"<svg VIEWBOX="0 0 24 24" PRESERVEASPECTRATIO="xMidYMid meet" VERSION="1.1">"#,
            r##"<defs><linearGradient ID="g" GRADIENTUNITS="userSpaceOnUse" GRADIENTTRANSFORM="scale(2)" SPREADMETHOD="pad">"##,
            r##"<stop OFFSET="0%" STOP-COLOR="#000"/></linearGradient>"##,
            r##"<linearGradient ID="g2" XLINK:HREF="#g"/><radialGradient ID="g3" HREF="#g"/></defs>"##,
            r##"<path FILL="url('#g')"/></svg>"##
        );
        let expected = concat!(
            r#"<svg viewBox="0 0 24 24" preserveAspectRatio="xMidYMid meet" version="1.1">"#,
            r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" gradientTransform="scale(2)" spreadMethod="pad">"##,
            r##"<stop offset="0%" stop-color="#000"/></linearGradient>"##,
            r##"<linearGradient id="g2" xlink:href="#g"/><radialGradient id="g3" href="#g"/></defs>"##,
            r##"<path fill="url('#g')"/></svg>"##
        );
        assert_eq!(sanitize_svg(input).unwrap(), expected);
    }

    #[test]
    fn svg_sanitizer_enforces_id_ncname_and_gradient_only_href() {
        // Valid XML NCNames for id
        for ok_id in ["g", "_grad_1.v2-ok", "A0"] {
            let payload = format!(r#"<svg><g id="{ok_id}"/></svg>"#);
            assert_eq!(sanitize_svg(&payload).unwrap(), payload);
        }

        // Invalid XML NCNames for id
        for bad_id in [
            "", "123-bad", "-bad", ".bad", "a b", "a:b", "a/b", "a&amp;b", "&#65;",
        ] {
            let payload = format!(r#"<svg><path id="{bad_id}" d="M0 0"/></svg>"#);
            assert_eq!(
                sanitize_svg(&payload),
                Err(StickerPackError::UnsafeSvg("invalid SVG id attribute")),
                "expected invalid id rejection for {bad_id:?}"
            );
        }

        // href / xlink:href allowed on linearGradient and radialGradient
        for ok_grad in [
            r##"<svg><linearGradient xlink:href="#g"/></svg>"##,
            r##"<svg><linearGradient href="#g"/></svg>"##,
            r##"<svg><radialGradient xlink:href="#g"/></svg>"##,
            r##"<svg><radialGradient href="#g"/></svg>"##,
        ] {
            assert_eq!(sanitize_svg(ok_grad).unwrap(), ok_grad);
        }

        // href / xlink:href rejected on non-gradient elements
        for non_grad in [
            r##"<svg><path href="#g"/></svg>"##,
            r##"<svg><path xlink:href="#g"/></svg>"##,
            r##"<svg><rect href="#g"/></svg>"##,
            r##"<svg><circle xlink:href="#g"/></svg>"##,
            r##"<svg><g href="#g"/></svg>"##,
            r##"<svg xlink:href="#g"/>"##,
        ] {
            assert_eq!(
                sanitize_svg(non_grad),
                Err(StickerPackError::UnsafeSvg(
                    "href is only allowed on gradient elements"
                )),
                "expected non-gradient href rejection for {non_grad}"
            );
        }

        // External / entity-encoded href still rejected on gradient elements
        for bad_grad in [
            r#"<svg><linearGradient href="&#x6a;avascript:alert(1)"/></svg>"#,
            r#"<svg><radialGradient xlink:href="https://evil.test/#g"/></svg>"#,
        ] {
            assert!(
                matches!(sanitize_svg(bad_grad), Err(StickerPackError::UnsafeSvg(_))),
                "expected UnsafeSvg for {bad_grad}"
            );
        }
    }

    #[test]
    fn manifest_rejects_reserved_device_names_trailing_dot_space_and_bad_slugs() {
        let base = StickerManifest {
            manifest_version: 1,
            id: "sys-arch".to_owned(),
            name: "System Architecture".to_owned(),
            version: "1.0.0".to_owned(),
            author: "CAPDESIS".to_owned(),
            license: "CC0-1.0".to_owned(),
            tags: vec![],
            items: vec![StickerItem {
                id: "db".to_owned(),
                title: "Database".to_owned(),
                path: "icons/db.svg".to_owned(),
                tags: vec![],
            }],
        };

        // Windows reserved device stems in path segments (with or without extension)
        for bad_path in [
            "CON.svg",
            "icons/nul.svg",
            "icons/com1.svg",
            "icons/LPT9.svg",
            "aux/db.svg",
            "prn.foo.svg",
            "icons/db./a.svg",
            "icons/db /a.svg",
            "icons/db.svg ",
            "icons/db.svg.",
            "icons//db.svg",
        ] {
            let mut m = base.clone();
            m.items[0].path = bad_path.to_owned();
            assert!(
                matches!(validate_manifest(&m), Err(StickerPackError::UnsafeSvg(_))),
                "expected UnsafeSvg for path {bad_path:?}"
            );
        }

        // Unsafe item.id and manifest.id slugs
        let long_slug = "a".repeat(129);
        for bad_slug in [
            "",
            long_slug.as_str(),
            ".hidden",
            "a..b",
            "icons/db",
            r"icons\db",
            "bad slug",
            "CON",
            "nul",
            "com1",
            "LPT9.ext",
        ] {
            let mut m_item = base.clone();
            m_item.items[0].id = bad_slug.to_owned();
            assert!(
                matches!(
                    validate_manifest(&m_item),
                    Err(StickerPackError::UnsafeSvg(_))
                ),
                "expected UnsafeSvg for item.id {bad_slug:?}"
            );

            if !bad_slug.is_empty() {
                let mut m_id = base.clone();
                m_id.id = bad_slug.to_owned();
                assert!(
                    matches!(
                        validate_manifest(&m_id),
                        Err(StickerPackError::UnsafeSvg(_))
                    ),
                    "expected UnsafeSvg for manifest.id {bad_slug:?}"
                );
            }
        }

        // Duplicate item.id rejected
        let mut dup = base.clone();
        dup.items.push(StickerItem {
            id: "db".to_owned(),
            title: "Database 2".to_owned(),
            path: "icons/db2.svg".to_owned(),
            tags: vec![],
        });
        assert!(matches!(
            validate_manifest(&dup),
            Err(StickerPackError::UnsafeSvg(_))
        ));

        // 128-char valid slug succeeds
        let mut ok_128 = base;
        ok_128.id = "a".repeat(128);
        ok_128.items[0].id = "item_1.v2-ok".to_owned();
        assert_eq!(validate_manifest(&ok_128), Ok(()));

        // DEL / C1 control characters and non-paint CSS injection in fill are blocked
        assert!(matches!(
            sanitize_svg("<svg><rect fill=\"red\x7f\"/></svg>"),
            Err(StickerPackError::UnsafeSvg(_))
        ));
        assert!(matches!(
            sanitize_svg("<svg><rect fill=\"expression(alert(1))\"/></svg>"),
            Err(StickerPackError::UnsafeSvg(_))
        ));
    }
}
