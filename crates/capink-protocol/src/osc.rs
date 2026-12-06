use crate::control::RemoteCommand;
use capink_core::{ColorRgba, ToolKind};
use thiserror::Error;

pub const MAX_OSC_ARGS: usize = 32;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OscError {
    #[error("empty or truncated OSC packet")]
    Truncated,
    #[error("invalid OSC address (must start with '/')")]
    InvalidAddress,
    #[error("missing or invalid OSC type tag string")]
    InvalidTypeTag,
    #[error("invalid UTF-8 string in OSC packet")]
    InvalidUtf8,
    #[error("non-finite float (NaN or Inf) in OSC packet")]
    InvalidFloat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OscArg {
    Int(i32),
    Float(f32),
    String(String),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OscMessage {
    pub address: String,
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
    *cursor += step;
    Ok(s)
}

fn push_osc_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

impl OscMessage {
    pub fn parse(buf: &[u8]) -> Result<Self, OscError> {
        let mut cursor = 0;
        let address = read_osc_str(buf, &mut cursor)?;
        if !address.starts_with('/') {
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
        Ok(Self { address, args })
    }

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
            "/capink/screenshot" => Some(RemoteCommand::ScreenshotClipboard),
            "/capink/export/pdf" => Some(RemoteCommand::ExportPdf),
            "/capink/pen/color" => match self.args.first() {
                Some(OscArg::String(hex)) => {
                    ColorRgba::from_hex(hex).ok().map(RemoteCommand::SetColor)
                }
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
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
