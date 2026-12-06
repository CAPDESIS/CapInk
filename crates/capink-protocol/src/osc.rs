use crate::control::RemoteCommand;
use capink_core::{ColorRgba, ToolKind};
use thiserror::Error;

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
            "/capink/overlay/toggle" => Some(RemoteCommand::ToggleOverlay),
            "/capink/clickthrough/toggle" => Some(RemoteCommand::ToggleClickThrough),
            "/capink/toolbar/capture_visibility" => Some(RemoteCommand::ToggleToolbarCapture),
            "/capink/board/white" => Some(RemoteCommand::ToggleWhiteboard),
            "/capink/board/black" => Some(RemoteCommand::ToggleBlackboard),
            "/capink/freeze/toggle" => Some(RemoteCommand::ToggleFreezeZoom),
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
        "eraser" => Some(ToolKind::EraserStroke),
        "arrow" => Some(ToolKind::Arrow),
        "rect" => Some(ToolKind::Rect),
        "ellipse" => Some(ToolKind::Ellipse),
        "line" => Some(ToolKind::Line),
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
}
