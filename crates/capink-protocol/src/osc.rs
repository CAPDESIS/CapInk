//! OSC 1.0 UDP message parsing, encoding, and mapping to [`RemoteCommand`].

use crate::control::RemoteCommand;
use capink_core::{ColorRgba, ToolKind};
use thiserror::Error;

/// Maximum number of arguments permitted in a single OSC message.
pub const MAX_OSC_ARGS: usize = 32;
/// Maximum allowed wire size in bytes for an OSC UDP packet.
pub const MAX_OSC_PACKET_BYTES: usize = 8_192;

/// Error returned when decoding or validating an OSC 1.0 message.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OscError {
    /// Packet ended before a required string, argument, or 4-byte padding boundary completed.
    #[error("empty or truncated OSC packet")]
    Truncated,
    /// OSC address is malformed, oversized, or missing its leading `/`.
    #[error("invalid OSC address (must start with '/')")]
    InvalidAddress,
    /// Type tag string is missing its leading `,`, contains unsupported tags, or exceeds [`MAX_OSC_ARGS`].
    #[error("missing or invalid OSC type tag string")]
    InvalidTypeTag,
    /// Address, type tag, or string argument is not valid UTF-8.
    #[error("invalid UTF-8 string in OSC packet")]
    InvalidUtf8,
    /// Floating-point argument is `NaN` or infinite.
    #[error("non-finite float (NaN or Inf) in OSC packet")]
    InvalidFloat,
    /// Alignment padding bytes after a string terminator are not all zero.
    #[error("non-zero padding byte in OSC string")]
    InvalidPadding,
    /// Packet contains unread bytes after the declared argument list.
    #[error("trailing bytes after OSC arguments")]
    TrailingBytes,
    /// Address or string argument contains an interior NUL byte.
    #[error("interior NUL byte in OSC string")]
    InteriorNul,
}

/// Typed argument carried inside an [`OscMessage`].
#[derive(Debug, Clone, PartialEq)]
pub enum OscArg {
    /// 32-bit signed big-endian integer (`i`).
    Int(i32),
    /// Finite 32-bit big-endian IEEE 754 float (`f`).
    Float(f32),
    /// NUL-terminated UTF-8 string (`s`).
    String(String),
    /// Boolean flag encoded as `T` or `F` with zero payload bytes.
    Bool(bool),
}

/// Decoded OSC 1.0 message containing a command address and typed arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct OscMessage {
    /// OSC address pattern (for example, `"/capink/undo"`).
    pub address: String,
    /// Ordered list of decoded message arguments.
    pub args: Vec<OscArg>,
}

fn pad4(len: usize) -> usize {
    (len + 3) & !3
}

fn read_osc_str(buf: &[u8], cursor: &mut usize) -> Result<String, OscError> {
    if *cursor >= buf.len() {
        return Err(OscError::Truncated);
    }
    let rel_nul = buf[*cursor..]
        .iter()
        .position(|&b| b == 0)
        .ok_or(OscError::Truncated)?;
    let s = std::str::from_utf8(&buf[*cursor..*cursor + rel_nul])
        .map_err(|_| OscError::InvalidUtf8)?
        .to_owned();
    let step = pad4(rel_nul + 1);
    if *cursor + step > buf.len() {
        return Err(OscError::Truncated);
    }
    let pad_start = *cursor + rel_nul + 1;
    let pad_end = *cursor + step;
    if buf[pad_start..pad_end].iter().any(|&b| b != 0) {
        return Err(OscError::InvalidPadding);
    }
    *cursor += step;
    Ok(s)
}

fn push_osc_str(out: &mut Vec<u8>, s: &str) {
    for &b in s.as_bytes() {
        if b != 0 {
            out.push(b);
        }
    }
    out.push(0);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn is_valid_osc_address(addr: &str) -> bool {
    if !addr.starts_with('/') || addr.len() > MAX_OSC_PACKET_BYTES || addr.contains("//") {
        return false;
    }
    addr.bytes().all(|b| {
        b >= 0x21
            && b != 0x7F
            && !matches!(
                b,
                b' ' | b'#' | b'*' | b',' | b'?' | b'[' | b']' | b'{' | b'}'
            )
    })
}

impl OscMessage {
    /// Decodes a raw OSC 1.0 UDP packet while enforcing packet size, padding, UTF-8, and finiteness checks.
    pub fn parse(buf: &[u8]) -> Result<Self, OscError> {
        if buf.len() > MAX_OSC_PACKET_BYTES {
            return Err(OscError::InvalidAddress);
        }
        let mut cursor = 0;
        let address = read_osc_str(buf, &mut cursor)?;
        if !is_valid_osc_address(&address) {
            return Err(OscError::InvalidAddress);
        }
        let tags = read_osc_str(buf, &mut cursor)?;
        let Some(tag_chars) = tags.strip_prefix(',') else {
            return Err(OscError::InvalidTypeTag);
        };
        if tag_chars.len() > MAX_OSC_ARGS {
            return Err(OscError::InvalidTypeTag);
        }

        let mut args = Vec::with_capacity(tag_chars.len());
        for tag in tag_chars.chars() {
            match tag {
                'i' => {
                    if cursor + 4 > buf.len() {
                        return Err(OscError::Truncated);
                    }
                    let v = i32::from_be_bytes(
                        buf[cursor..cursor + 4]
                            .try_into()
                            .map_err(|_| OscError::Truncated)?,
                    );
                    cursor += 4;
                    args.push(OscArg::Int(v));
                }
                'f' => {
                    if cursor + 4 > buf.len() {
                        return Err(OscError::Truncated);
                    }
                    let v = f32::from_be_bytes(
                        buf[cursor..cursor + 4]
                            .try_into()
                            .map_err(|_| OscError::Truncated)?,
                    );
                    if !v.is_finite() {
                        return Err(OscError::InvalidFloat);
                    }
                    cursor += 4;
                    args.push(OscArg::Float(v));
                }
                's' => {
                    args.push(OscArg::String(read_osc_str(buf, &mut cursor)?));
                }
                'T' => args.push(OscArg::Bool(true)),
                'F' => args.push(OscArg::Bool(false)),
                _ => return Err(OscError::InvalidTypeTag),
            }
        }
        if cursor != buf.len() {
            return Err(OscError::TrailingBytes);
        }
        Ok(Self { address, args })
    }

    /// Encodes this message into a 4-byte-aligned OSC 1.0 wire buffer.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        push_osc_str(&mut out, &self.address);
        let mut tags = String::from(",");
        for arg in &self.args {
            match arg {
                OscArg::Int(_) => tags.push('i'),
                OscArg::Float(_) => tags.push('f'),
                OscArg::String(_) => tags.push('s'),
                OscArg::Bool(true) => tags.push('T'),
                OscArg::Bool(false) => tags.push('F'),
            }
        }
        push_osc_str(&mut out, &tags);
        for arg in &self.args {
            match arg {
                OscArg::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
                OscArg::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
                OscArg::String(s) => push_osc_str(&mut out, s),
                OscArg::Bool(_) => {}
            }
        }
        out
    }

    /// Validates address, argument count, finiteness, interior NUL bytes, and packet size before encoding.
    pub fn encode_checked(&self) -> Result<Vec<u8>, OscError> {
        if self.address.as_bytes().contains(&0) {
            return Err(OscError::InteriorNul);
        }
        if !is_valid_osc_address(&self.address) {
            return Err(OscError::InvalidAddress);
        }
        if self.args.len() > MAX_OSC_ARGS {
            return Err(OscError::InvalidTypeTag);
        }
        for arg in &self.args {
            match arg {
                OscArg::Float(v) if !v.is_finite() => return Err(OscError::InvalidFloat),
                OscArg::String(s) if s.as_bytes().contains(&0) => {
                    return Err(OscError::InteriorNul);
                }
                _ => {}
            }
        }
        let encoded = self.encode();
        if encoded.len() > MAX_OSC_PACKET_BYTES {
            return Err(OscError::InvalidAddress);
        }
        Ok(encoded)
    }

    /// Maps a `/capink/*` OSC message into a [`RemoteCommand`], returning `None` if unknown or malformed.
    pub fn to_remote_command(&self) -> Option<RemoteCommand> {
        match self.address.as_str() {
            "/capink/clear" => Some(RemoteCommand::ClearBoard),
            "/capink/undo" => Some(RemoteCommand::Undo),
            "/capink/redo" => Some(RemoteCommand::Redo),
            "/capink/page/next" => Some(RemoteCommand::NextPage),
            "/capink/page/prev" => Some(RemoteCommand::PrevPage),
            "/capink/overlay/toggle" => Some(RemoteCommand::ToggleOverlay),
            "/capink/clickthrough/toggle" => Some(RemoteCommand::ToggleClickThrough),
            "/capink/toolbar/capture_visibility" => Some(RemoteCommand::ToggleToolbarCapture),
            "/capink/board/white" => Some(RemoteCommand::ToggleWhiteboard),
            "/capink/board/black" => Some(RemoteCommand::ToggleBlackboard),
            "/capink/freeze/toggle" => Some(RemoteCommand::ToggleFreezeZoom),
            "/capink/fading/toggle" => Some(RemoteCommand::ToggleFadingInk),
            "/capink/shape/filled" => Some(RemoteCommand::ToggleShapeFilled),
            "/capink/stroke/style" => Some(RemoteCommand::CycleStrokeStyle),
            "/capink/text_font" => match self.args.first() {
                Some(OscArg::String(font)) if !font.trim().is_empty() => {
                    Some(RemoteCommand::SetTextFont {
                        font_family: font.clone(),
                    })
                }
                None => Some(RemoteCommand::CycleTextFont),
                _ => None,
            },
            "/capink/text_backdrop" => Some(RemoteCommand::ToggleTextBackdrop),
            "/capink/timer/toggle" => Some(RemoteCommand::ToggleTimer),
            "/capink/timer/adjust" => match self.args.first() {
                Some(OscArg::Int(secs)) => Some(RemoteCommand::AdjustTimerSecs(*secs)),
                _ => None,
            },
            "/capink/timer/reset" => Some(RemoteCommand::ResetTimer),
            "/capink/loupe/toggle" => Some(RemoteCommand::ToggleLoupe),
            "/capink/ink/rainbow" => Some(RemoteCommand::ToggleRainbowInk),
            "/capink/cursor_highlight" => Some(RemoteCommand::ToggleCursorHighlight),
            "/capink/camera/toggle" => Some(RemoteCommand::ToggleCameraBubble),
            "/capink/camera/shape" => Some(RemoteCommand::CycleCameraShape),
            "/capink/camera/mirror" => Some(RemoteCommand::ToggleCameraMirror),
            "/capink/camera/zoom" => match self.args.first() {
                Some(OscArg::Float(z)) if z.is_finite() => {
                    Some(RemoteCommand::SetCameraZoom { zoom: *z })
                }
                Some(OscArg::Int(z)) => Some(RemoteCommand::SetCameraZoom { zoom: *z as f32 }),
                _ => None,
            },
            "/capink/camera/filter" => match self.args.first() {
                None => Some(RemoteCommand::CycleCameraFilter),
                Some(OscArg::String(name)) => capink_core::CameraFilter::parse_name(name)
                    .map(|filter| RemoteCommand::SetCameraFilter { filter }),
                _ => None,
            },
            "/capink/camera/ringlight" => Some(RemoteCommand::CycleCameraRingLight),
            "/capink/cursor_halo/style" => Some(RemoteCommand::ToggleCursorHaloStyle),
            "/capink/cursor_halo/shape" => Some(RemoteCommand::ToggleCursorHaloShape),
            "/capink/keycast/toggle" => Some(RemoteCommand::ToggleKeyCastHud),
            "/capink/keycast/style" => match self.args.first() {
                None => Some(RemoteCommand::CycleKeyCastStyle),
                Some(OscArg::String(name)) => capink_core::KeyCastStyle::parse_name(name)
                    .map(|style| RemoteCommand::SetKeyCastStyle { style }),
                _ => None,
            },
            "/capink/keycast" => match self.args.as_slice() {
                [OscArg::String(keys)] if !keys.trim().is_empty() => {
                    Some(RemoteCommand::ShowKeyCap {
                        keys: keys.clone(),
                        label: None,
                    })
                }
                [OscArg::String(keys), OscArg::String(label), ..] if !keys.trim().is_empty() => {
                    Some(RemoteCommand::ShowKeyCap {
                        keys: keys.clone(),
                        label: Some(label.clone()),
                    })
                }
                _ => None,
            },
            "/capink/screenshot" => Some(RemoteCommand::ScreenshotClipboard),
            "/capink/snapshot/png" => Some(RemoteCommand::SaveSnapshotPng),
            "/capink/export/pdf" => Some(RemoteCommand::ExportPdf),
            "/capink/pen/color" => match self.args.first() {
                Some(OscArg::String(hex)) => {
                    ColorRgba::from_hex(hex).ok().map(RemoteCommand::SetColor)
                }
                _ => None,
            },
            "/capink/width/increase" => Some(RemoteCommand::IncreaseWidth),
            "/capink/width/decrease" => Some(RemoteCommand::DecreaseWidth),
            "/capink/pen/width" | "/capink/width/set" => match self.args.first() {
                Some(OscArg::Float(w)) if w.is_finite() => {
                    Some(RemoteCommand::SetWidth { width_dip: *w })
                }
                Some(OscArg::Int(w)) => Some(RemoteCommand::SetWidth {
                    width_dip: *w as f32,
                }),
                _ => None,
            },
            "/capink/tool" => match self.args.first() {
                Some(OscArg::String(name)) => parse_tool(name).map(RemoteCommand::SetTool),
                _ => None,
            },
            _ => None,
        }
    }
}

fn parse_tool(name: &str) -> Option<ToolKind> {
    match name.to_ascii_lowercase().as_str() {
        "pen" => Some(ToolKind::Pen),
        "highlighter" => Some(ToolKind::Highlighter),
        "eraser" | "eraser_stroke" | "eraserstroke" => Some(ToolKind::EraserStroke),
        "eraser_area" | "eraserarea" => Some(ToolKind::EraserArea),
        "arrow" => Some(ToolKind::Arrow),
        "rect" => Some(ToolKind::Rect),
        "ellipse" => Some(ToolKind::Ellipse),
        "line" => Some(ToolKind::Line),
        "text" | "text_block" | "textblock" => Some(ToolKind::TextBlock),
        "step" | "step_badge" | "stepbadge" => Some(ToolKind::StepBadge),
        "laser" => Some(ToolKind::Laser),
        "spotlight" => Some(ToolKind::Spotlight),
        "redact" | "mosaic" | "pixelate" => Some(ToolKind::Redact),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_packet_cap_matches_documented_value() {
        // docs/ARCHITECTURE.md and AGENTS.md document 8192 bytes; change both together.
        assert_eq!(MAX_OSC_PACKET_BYTES, 8192);
    }

    #[test]
    fn osc_roundtrip_and_truncated_packet_rejection() {
        let msg = OscMessage {
            address: "/capink/pen/color".to_owned(),
            args: vec![OscArg::String("#4F7CFF".to_owned()), OscArg::Int(4)],
        };
        let bytes = msg.encode();
        assert_eq!(bytes.len() % 4, 0);
        let decoded = OscMessage::parse(&bytes).unwrap();
        assert_eq!(decoded, msg);
        assert_eq!(
            decoded.to_remote_command(),
            Some(RemoteCommand::SetColor(ColorRgba::BLUE_ACCENT))
        );

        // Truncated packet must return error without panicking
        assert_eq!(OscMessage::parse(&bytes[..5]), Err(OscError::Truncated));
        assert_eq!(OscMessage::parse(&[]), Err(OscError::Truncated));
    }

    #[test]
    fn osc_rejects_invalid_packets_and_non_finite_floats() {
        // InvalidAddress (missing leading '/')
        let no_slash = OscMessage {
            address: "capink/undo".to_owned(),
            args: vec![],
        }
        .encode();
        assert_eq!(OscMessage::parse(&no_slash), Err(OscError::InvalidAddress));

        // InvalidTypeTag: missing ',' prefix
        let mut bad_tag = Vec::new();
        push_osc_str(&mut bad_tag, "/capink/undo");
        push_osc_str(&mut bad_tag, "i");
        assert_eq!(OscMessage::parse(&bad_tag), Err(OscError::InvalidTypeTag));

        // InvalidTypeTag: unknown type tag 'b'
        let mut unknown_tag = Vec::new();
        push_osc_str(&mut unknown_tag, "/capink/undo");
        push_osc_str(&mut unknown_tag, ",b");
        assert_eq!(
            OscMessage::parse(&unknown_tag),
            Err(OscError::InvalidTypeTag)
        );

        // InvalidTypeTag: > 32 args
        let mut too_many_tags = Vec::new();
        push_osc_str(&mut too_many_tags, "/capink/undo");
        push_osc_str(&mut too_many_tags, &format!(",{}", "T".repeat(33)));
        assert_eq!(
            OscMessage::parse(&too_many_tags),
            Err(OscError::InvalidTypeTag)
        );

        // 32 Bool args succeeds
        let msg_32 = OscMessage {
            address: "/capink/undo".to_owned(),
            args: (0..32).map(|i| OscArg::Bool(i % 2 == 0)).collect(),
        };
        assert_eq!(OscMessage::parse(&msg_32.encode()).unwrap(), msg_32);

        // InvalidUtf8 in address
        let bad_utf8 = b"/\xff\xfe\0,\0\0\0";
        assert_eq!(OscMessage::parse(bad_utf8), Err(OscError::InvalidUtf8));

        // Non-finite Float (NaN, +Inf, -Inf) rejected; finite Float accepted
        for bad_f in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let pkt = OscMessage {
                address: "/capink/zoom".to_owned(),
                args: vec![OscArg::Float(bad_f)],
            }
            .encode();
            assert_eq!(OscMessage::parse(&pkt), Err(OscError::InvalidFloat));
        }

        let good_f = OscMessage {
            address: "/capink/zoom".to_owned(),
            args: vec![OscArg::Float(1.5), OscArg::Bool(true), OscArg::Bool(false)],
        };
        assert_eq!(OscMessage::parse(&good_f.encode()).unwrap(), good_f);
    }

    #[test]
    fn osc_maps_new_tools_and_commands() {
        for (addr, expected) in [
            ("/capink/page/next", RemoteCommand::NextPage),
            ("/capink/page/prev", RemoteCommand::PrevPage),
            ("/capink/fading/toggle", RemoteCommand::ToggleFadingInk),
            ("/capink/screenshot", RemoteCommand::ScreenshotClipboard),
            ("/capink/export/pdf", RemoteCommand::ExportPdf),
        ] {
            let msg = OscMessage {
                address: addr.to_owned(),
                args: vec![],
            };
            assert_eq!(msg.to_remote_command(), Some(expected));
        }

        for (tool_name, expected) in [
            ("textblock", ToolKind::TextBlock),
            ("TextBlock", ToolKind::TextBlock),
            ("stepbadge", ToolKind::StepBadge),
            ("step_badge", ToolKind::StepBadge),
            ("eraser_area", ToolKind::EraserArea),
            ("EraserArea", ToolKind::EraserArea),
        ] {
            let msg = OscMessage {
                address: "/capink/tool".to_owned(),
                args: vec![OscArg::String(tool_name.to_owned())],
            };
            assert_eq!(
                msg.to_remote_command(),
                Some(RemoteCommand::SetTool(expected))
            );
        }
    }

    #[test]
    fn osc_wire_format_alignment_truncation_and_all_commands() {
        // Exact big-endian wire bytes for Int(-1), Int(0x01020304), Float(-1.5)
        let wire_msg = OscMessage {
            address: "/a".to_owned(),
            args: vec![
                OscArg::Int(-1),
                OscArg::Int(0x0102_0304),
                OscArg::Float(-1.5),
            ],
        };
        let encoded = wire_msg.encode();
        // "/a\0\0" (4) + ",iif\0\0\0\0" (8) + 4 + 4 + 4 = 24 bytes
        assert_eq!(encoded.len(), 24);
        assert_eq!(&encoded[0..4], b"/a\0\0");
        assert_eq!(&encoded[4..12], b",iif\0\0\0\0");
        assert_eq!(&encoded[12..16], &[0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(&encoded[16..20], &[0x01, 0x02, 0x03, 0x04]);
        assert_eq!(&encoded[20..24], &[0xBF, 0xC0, 0x00, 0x00]);
        assert_eq!(OscMessage::parse(&encoded).unwrap(), wire_msg);

        // String padding for lengths 0..=8
        for len in 0usize..=8 {
            let s = "x".repeat(len);
            let mut str_bytes = Vec::new();
            push_osc_str(&mut str_bytes, &s);
            let expected_len = match len {
                0..=3 => 4,
                4..=7 => 8,
                8 => 12,
                _ => unreachable!(),
            };
            assert_eq!(str_bytes.len(), expected_len, "len={len}");
            assert_eq!(str_bytes[len], 0);
            assert!(str_bytes[len..].iter().all(|&b| b == 0));

            let msg = OscMessage {
                address: "/s".to_owned(),
                args: vec![OscArg::String(s.clone())],
            };
            assert_eq!(OscMessage::parse(&msg.encode()).unwrap(), msg);
        }

        // Truncation errors
        assert_eq!(OscMessage::parse(b"/a\0"), Err(OscError::Truncated));
        assert_eq!(
            OscMessage::parse(b"/a\0\0,i\0\0\x01\x02\x03"),
            Err(OscError::Truncated)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,f\0\0\xbf\xc0"),
            Err(OscError::Truncated)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,s\0\0hi\0"),
            Err(OscError::Truncated)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,s\0\0hi"),
            Err(OscError::Truncated)
        );

        // Invalid UTF-8 in tags & 's'
        assert_eq!(
            OscMessage::parse(b"/a\0\0,\xff\0\0"),
            Err(OscError::InvalidUtf8)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,s\0\0\xff\xfe\0\0"),
            Err(OscError::InvalidUtf8)
        );

        // #bundle\0 rejected as InvalidAddress
        assert_eq!(
            OscMessage::parse(b"#bundle\0\0\0\0\0\0\0\0\0"),
            Err(OscError::InvalidAddress)
        );

        // Exhaustive all 16 OSC addresses
        let all_cmds = [
            ("/capink/clear", vec![], RemoteCommand::ClearBoard),
            ("/capink/undo", vec![], RemoteCommand::Undo),
            ("/capink/redo", vec![], RemoteCommand::Redo),
            ("/capink/page/next", vec![], RemoteCommand::NextPage),
            ("/capink/page/prev", vec![], RemoteCommand::PrevPage),
            (
                "/capink/overlay/toggle",
                vec![],
                RemoteCommand::ToggleOverlay,
            ),
            (
                "/capink/clickthrough/toggle",
                vec![],
                RemoteCommand::ToggleClickThrough,
            ),
            (
                "/capink/toolbar/capture_visibility",
                vec![],
                RemoteCommand::ToggleToolbarCapture,
            ),
            (
                "/capink/board/white",
                vec![],
                RemoteCommand::ToggleWhiteboard,
            ),
            (
                "/capink/board/black",
                vec![],
                RemoteCommand::ToggleBlackboard,
            ),
            (
                "/capink/freeze/toggle",
                vec![],
                RemoteCommand::ToggleFreezeZoom,
            ),
            (
                "/capink/fading/toggle",
                vec![],
                RemoteCommand::ToggleFadingInk,
            ),
            (
                "/capink/shape/filled",
                vec![],
                RemoteCommand::ToggleShapeFilled,
            ),
            (
                "/capink/stroke/style",
                vec![],
                RemoteCommand::CycleStrokeStyle,
            ),
            ("/capink/timer/toggle", vec![], RemoteCommand::ToggleTimer),
            (
                "/capink/timer/adjust",
                vec![OscArg::Int(60)],
                RemoteCommand::AdjustTimerSecs(60),
            ),
            ("/capink/timer/reset", vec![], RemoteCommand::ResetTimer),
            ("/capink/loupe/toggle", vec![], RemoteCommand::ToggleLoupe),
            (
                "/capink/ink/rainbow",
                vec![],
                RemoteCommand::ToggleRainbowInk,
            ),
            (
                "/capink/screenshot",
                vec![],
                RemoteCommand::ScreenshotClipboard,
            ),
            (
                "/capink/snapshot/png",
                vec![],
                RemoteCommand::SaveSnapshotPng,
            ),
            ("/capink/export/pdf", vec![], RemoteCommand::ExportPdf),
            (
                "/capink/pen/color",
                vec![OscArg::String("#4F7CFF".to_owned())],
                RemoteCommand::SetColor(ColorRgba::BLUE_ACCENT),
            ),
            (
                "/capink/tool",
                vec![OscArg::String("redact".to_owned())],
                RemoteCommand::SetTool(ToolKind::Redact),
            ),
            (
                "/capink/width/increase",
                vec![],
                RemoteCommand::IncreaseWidth,
            ),
            (
                "/capink/width/decrease",
                vec![],
                RemoteCommand::DecreaseWidth,
            ),
            (
                "/capink/pen/width",
                vec![OscArg::Float(10.5)],
                RemoteCommand::SetWidth { width_dip: 10.5 },
            ),
            (
                "/capink/width/set",
                vec![OscArg::Int(14)],
                RemoteCommand::SetWidth { width_dip: 14.0 },
            ),
        ];
        assert_eq!(all_cmds.len(), 28);
        for (addr, args, expected) in all_cmds {
            let msg = OscMessage {
                address: addr.to_owned(),
                args,
            };
            assert_eq!(msg.to_remote_command(), Some(expected), "addr={addr}");
        }

        // All 12 ToolKind variants and all aliases
        for (alias, expected) in [
            ("pen", ToolKind::Pen),
            ("highlighter", ToolKind::Highlighter),
            ("eraser", ToolKind::EraserStroke),
            ("eraser_stroke", ToolKind::EraserStroke),
            ("eraserstroke", ToolKind::EraserStroke),
            ("eraser_area", ToolKind::EraserArea),
            ("eraserarea", ToolKind::EraserArea),
            ("arrow", ToolKind::Arrow),
            ("rect", ToolKind::Rect),
            ("ellipse", ToolKind::Ellipse),
            ("line", ToolKind::Line),
            ("text", ToolKind::TextBlock),
            ("text_block", ToolKind::TextBlock),
            ("textblock", ToolKind::TextBlock),
            ("step", ToolKind::StepBadge),
            ("step_badge", ToolKind::StepBadge),
            ("stepbadge", ToolKind::StepBadge),
            ("laser", ToolKind::Laser),
            ("spotlight", ToolKind::Spotlight),
        ] {
            let msg = OscMessage {
                address: "/capink/tool".to_owned(),
                args: vec![OscArg::String(alias.to_owned())],
            };
            assert_eq!(
                msg.to_remote_command(),
                Some(RemoteCommand::SetTool(expected)),
                "alias={alias}"
            );
        }

        // Invalid/missing args & unknown address -> None
        for (addr, args) in [
            ("/capink/unknown", vec![]),
            ("/capink/pen/color", vec![]),
            ("/capink/pen/color", vec![OscArg::Int(1)]),
            (
                "/capink/pen/color",
                vec![OscArg::String("badhex".to_owned())],
            ),
            ("/capink/tool", vec![]),
            ("/capink/tool", vec![OscArg::Int(1)]),
            ("/capink/tool", vec![OscArg::String("unknown".to_owned())]),
        ] {
            let msg = OscMessage {
                address: addr.to_owned(),
                args,
            };
            assert_eq!(msg.to_remote_command(), None, "addr={addr}");
        }
    }

    #[test]
    fn osc_rejects_oversized_packets_above_max_bytes() {
        // Construct an exact MAX_OSC_PACKET_BYTES packet: '/' + 'a's + '\0' + ",\0\0\0"
        let mut exact_ok = Vec::with_capacity(MAX_OSC_PACKET_BYTES);
        let addr_len = MAX_OSC_PACKET_BYTES - 4 - 1; // +1 NUL = MAX_OSC_PACKET_BYTES - 4
        exact_ok.push(b'/');
        exact_ok.extend(std::iter::repeat_n(b'a', addr_len - 1));
        exact_ok.push(0);
        exact_ok.extend_from_slice(b",\0\0\0");
        assert_eq!(exact_ok.len(), MAX_OSC_PACKET_BYTES);
        assert!(OscMessage::parse(&exact_ok).is_ok());

        let mut oversized = exact_ok;
        oversized.extend_from_slice(&[0u8; 4]);
        assert_eq!(oversized.len(), MAX_OSC_PACKET_BYTES + 4);
        assert_eq!(OscMessage::parse(&oversized), Err(OscError::InvalidAddress));

        let just_over = vec![b'/'; MAX_OSC_PACKET_BYTES + 1];
        assert_eq!(OscMessage::parse(&just_over), Err(OscError::InvalidAddress));
    }

    #[test]
    fn osc_rejects_nonzero_padding_trailing_bytes_and_interior_nul() {
        // Non-zero padding byte in address, type tag, and string argument
        assert_eq!(
            OscMessage::parse(b"/a\0\x01,\0\0\0"),
            Err(OscError::InvalidPadding)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,\0\0\xff"),
            Err(OscError::InvalidPadding)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,s\0\0hi\0\x02"),
            Err(OscError::InvalidPadding)
        );

        // Trailing garbage bytes after declared args
        assert_eq!(
            OscMessage::parse(b"/a\0\0,\0\0\0\x00\x00\x00\x01"),
            Err(OscError::TrailingBytes)
        );
        assert_eq!(
            OscMessage::parse(b"/a\0\0,i\0\0\x00\x00\x00\x01junk"),
            Err(OscError::TrailingBytes)
        );

        // encode() strips interior NUL so framing remains valid
        let nul_arg = OscMessage {
            address: "/capink/pen/color".to_owned(),
            args: vec![OscArg::String("#4F\x007CFF".to_owned())],
        };
        let encoded = nul_arg.encode();
        let reparsed = OscMessage::parse(&encoded).unwrap();
        assert_eq!(reparsed.args, vec![OscArg::String("#4F7CFF".to_owned())]);

        // encode_checked() rejects interior NUL, empty/non-slash address, and non-finite float
        assert_eq!(nul_arg.encode_checked(), Err(OscError::InteriorNul));

        let nul_addr = OscMessage {
            address: "/capink\0/undo".to_owned(),
            args: vec![],
        };
        assert_eq!(nul_addr.encode_checked(), Err(OscError::InteriorNul));

        let empty_addr = OscMessage {
            address: String::new(),
            args: vec![],
        };
        assert_eq!(empty_addr.encode_checked(), Err(OscError::InvalidAddress));

        let bad_addr = OscMessage {
            address: "capink/undo".to_owned(),
            args: vec![],
        };
        assert_eq!(bad_addr.encode_checked(), Err(OscError::InvalidAddress));

        let bad_float = OscMessage {
            address: "/capink/zoom".to_owned(),
            args: vec![OscArg::Float(f32::NAN)],
        };
        assert_eq!(bad_float.encode_checked(), Err(OscError::InvalidFloat));

        // Valid encode_checked() roundtrips cleanly
        let ok = OscMessage {
            address: "/capink/undo".to_owned(),
            args: vec![OscArg::Int(1), OscArg::Bool(true)],
        };
        let ok_bytes = ok.encode_checked().unwrap();
        assert_eq!(OscMessage::parse(&ok_bytes).unwrap(), ok);

        // OSC address validation rejects wildcards, spaces, control chars, and double slashes
        for bad in [
            "/capink//undo",
            "/capink/un do",
            "/capink/*",
            "/capink/[a-z]",
            "/capink/{a,b}",
        ] {
            let msg = OscMessage {
                address: bad.to_owned(),
                args: vec![],
            };
            assert_eq!(msg.encode_checked(), Err(OscError::InvalidAddress));
            let raw = msg.encode();
            assert_eq!(OscMessage::parse(&raw), Err(OscError::InvalidAddress));
        }

        // Text font & backdrop OSC mapping
        let set_font = OscMessage {
            address: "/capink/text_font".to_owned(),
            args: vec![OscArg::String("Georgia".to_owned())],
        };
        assert_eq!(
            set_font.to_remote_command(),
            Some(RemoteCommand::SetTextFont {
                font_family: "Georgia".to_owned()
            })
        );
        let cycle_font = OscMessage {
            address: "/capink/text_font".to_owned(),
            args: vec![],
        };
        assert_eq!(
            cycle_font.to_remote_command(),
            Some(RemoteCommand::CycleTextFont)
        );
        let toggle_backdrop = OscMessage {
            address: "/capink/text_backdrop".to_owned(),
            args: vec![],
        };
        assert_eq!(
            toggle_backdrop.to_remote_command(),
            Some(RemoteCommand::ToggleTextBackdrop)
        );

        // Presenter Studio Pack OSC routes
        for (addr, expected) in [
            (
                "/capink/cursor_highlight",
                RemoteCommand::ToggleCursorHighlight,
            ),
            (
                "/capink/cursor_halo/style",
                RemoteCommand::ToggleCursorHaloStyle,
            ),
            (
                "/capink/cursor_halo/shape",
                RemoteCommand::ToggleCursorHaloShape,
            ),
            ("/capink/camera/toggle", RemoteCommand::ToggleCameraBubble),
            ("/capink/camera/shape", RemoteCommand::CycleCameraShape),
            ("/capink/camera/mirror", RemoteCommand::ToggleCameraMirror),
            ("/capink/camera/filter", RemoteCommand::CycleCameraFilter),
            (
                "/capink/camera/ringlight",
                RemoteCommand::CycleCameraRingLight,
            ),
            ("/capink/keycast/toggle", RemoteCommand::ToggleKeyCastHud),
        ] {
            let m = OscMessage {
                address: addr.to_owned(),
                args: vec![],
            };
            assert_eq!(m.to_remote_command(), Some(expected));
        }

        let kc_only = OscMessage {
            address: "/capink/keycast".to_owned(),
            args: vec![OscArg::String("Ctrl+Z".to_owned())],
        };
        assert_eq!(
            kc_only.to_remote_command(),
            Some(RemoteCommand::ShowKeyCap {
                keys: "Ctrl+Z".to_owned(),
                label: None,
            })
        );
        let kc_labeled = OscMessage {
            address: "/capink/keycast".to_owned(),
            args: vec![
                OscArg::String("Ctrl+S".to_owned()),
                OscArg::String("Save".to_owned()),
            ],
        };
        assert_eq!(
            kc_labeled.to_remote_command(),
            Some(RemoteCommand::ShowKeyCap {
                keys: "Ctrl+S".to_owned(),
                label: Some("Save".to_owned()),
            })
        );
        let kc_empty = OscMessage {
            address: "/capink/keycast".to_owned(),
            args: vec![OscArg::String("   ".to_owned())],
        };
        assert_eq!(kc_empty.to_remote_command(), None);

        let kc_cycle = OscMessage {
            address: "/capink/keycast/style".to_owned(),
            args: vec![],
        };
        assert_eq!(
            kc_cycle.to_remote_command(),
            Some(RemoteCommand::CycleKeyCastStyle)
        );
        for (raw, expected) in [
            ("light", capink_core::KeyCastStyle::LightCard),
            ("chat", capink_core::KeyCastStyle::ChatBubble),
            ("contrast", capink_core::KeyCastStyle::HighContrast),
        ] {
            let m = OscMessage {
                address: "/capink/keycast/style".to_owned(),
                args: vec![OscArg::String(raw.to_owned())],
            };
            assert_eq!(
                m.to_remote_command(),
                Some(RemoteCommand::SetKeyCastStyle { style: expected })
            );
        }
        let kc_bad_style = OscMessage {
            address: "/capink/keycast/style".to_owned(),
            args: vec![OscArg::String("nope".to_owned())],
        };
        assert_eq!(kc_bad_style.to_remote_command(), None);
    }
}
