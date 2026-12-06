use capink_core::{ColorRgba, PenButton, PointSample, PointerPhase, PointerSource, ToolKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RemoteCommand {
    ClearBoard,
    Undo,
    Redo,
    NextPage,
    PrevPage,
    ToggleOverlay,
    ToggleClickThrough,
    ToggleToolbarCapture,
    ToggleWhiteboard,
    ToggleBlackboard,
    ToggleFreezeZoom,
    ToggleFadingInk,
    ScreenshotClipboard,
    ExportPdf,
    SetTool(ToolKind),
    SetColor(ColorRgba),
    Ping,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlRequest {
    pub id: u64,
    pub command: RemoteCommand,
    #[serde(default)]
    pub auth_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlResponse {
    pub id: u64,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingChallenge {
    pub device_name: String,
    pub pin_6: String,
    pub protocol_version: u16,
}

impl PairingChallenge {
    pub fn is_valid_pin(&self) -> bool {
        self.pin_6.len() == 6 && self.pin_6.bytes().all(|b| b.is_ascii_digit())
    }
}

/// Low-latency LAN packet sent by iPadOS (`PencilKit`) or Android Companion at 120Hz+.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MobileStrokePacket {
    pub session_id: String,
    pub seq: u64,
    pub phase: String,
    pub source: PointerSource,
    pub button: PenButton,
    pub sample: PointSample,
}

impl MobileStrokePacket {
    pub fn parsed_phase(&self) -> Option<PointerPhase> {
        match self.phase.as_str() {
            "down" => Some(PointerPhase::Down),
            "move" => Some(PointerPhase::Move),
            "up" => Some(PointerPhase::Up),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_stroke_packet_roundtrip_and_pin_validation() {
        let challenge = PairingChallenge {
            device_name: "iPad Pro M4".to_owned(),
            pin_6: "482910".to_owned(),
            protocol_version: 1,
        };
        assert!(challenge.is_valid_pin());

        let pkt = MobileStrokePacket {
            session_id: "sess-1".to_owned(),
            seq: 42,
            phase: "move".to_owned(),
            source: PointerSource::Pen,
            button: PenButton::Primary,
            sample: PointSample::new(0.45, 0.52, 0.78, 12_345),
        };
        let json = serde_json::to_string(&pkt).unwrap();
        let decoded: MobileStrokePacket = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, pkt);
        assert_eq!(decoded.parsed_phase(), Some(PointerPhase::Move));
    }

    #[test]
    fn rejects_invalid_pins_and_phases_and_parses_auth_token() {
        for bad_pin in ["", "12345", "1234567", "12a456", "482 10"] {
            let challenge = PairingChallenge {
                device_name: "Android Tablet".to_owned(),
                pin_6: bad_pin.to_owned(),
                protocol_version: 1,
            };
            assert!(!challenge.is_valid_pin(), "pin {bad_pin:?} must be invalid");
        }

        for (raw, expected) in [
            ("down", Some(PointerPhase::Down)),
            ("move", Some(PointerPhase::Move)),
            ("up", Some(PointerPhase::Up)),
            ("hover", None),
            ("DOWN", None),
            ("", None),
        ] {
            let pkt = MobileStrokePacket {
                session_id: "s".to_owned(),
                seq: 1,
                phase: raw.to_owned(),
                source: PointerSource::Pen,
                button: PenButton::Primary,
                sample: PointSample::new(0.1, 0.2, 0.5, 1),
            };
            assert_eq!(pkt.parsed_phase(), expected);
        }

        // ControlRequest auth_token defaults to None when omitted
        let req_no_tok: ControlRequest =
            serde_json::from_str(r#"{"id":7,"command":"Ping"}"#).unwrap();
        assert_eq!(req_no_tok.auth_token, None);

        let req_with_tok: ControlRequest =
            serde_json::from_str(r#"{"id":8,"command":"NextPage","auth_token":"secret"}"#).unwrap();
        assert_eq!(req_with_tok.auth_token.as_deref(), Some("secret"));
    }

    #[test]
    fn all_remote_commands_and_control_response_serde_roundtrip() {
        let mut commands = vec![
            RemoteCommand::ClearBoard,
            RemoteCommand::Undo,
            RemoteCommand::Redo,
            RemoteCommand::NextPage,
            RemoteCommand::PrevPage,
            RemoteCommand::ToggleOverlay,
            RemoteCommand::ToggleClickThrough,
            RemoteCommand::ToggleToolbarCapture,
            RemoteCommand::ToggleWhiteboard,
            RemoteCommand::ToggleBlackboard,
            RemoteCommand::ToggleFreezeZoom,
            RemoteCommand::ToggleFadingInk,
            RemoteCommand::ScreenshotClipboard,
            RemoteCommand::ExportPdf,
            RemoteCommand::SetColor(ColorRgba::from_hex("#4F7CFF").unwrap()),
            RemoteCommand::Ping,
        ];
        let tools = [
            ToolKind::Pen,
            ToolKind::Highlighter,
            ToolKind::EraserStroke,
            ToolKind::EraserArea,
            ToolKind::Line,
            ToolKind::Arrow,
            ToolKind::Rect,
            ToolKind::Ellipse,
            ToolKind::TextBlock,
            ToolKind::StepBadge,
            ToolKind::Laser,
            ToolKind::Spotlight,
        ];
        for tool in tools {
            commands.push(RemoteCommand::SetTool(tool));
        }
        assert_eq!(commands.len(), 16 + 12);

        for (idx, cmd) in commands.into_iter().enumerate() {
            let req = ControlRequest {
                id: idx as u64 + 1,
                command: cmd,
                auth_token: if idx % 2 == 0 {
                    Some("tok-123".to_owned())
                } else {
                    None
                },
            };
            let json = serde_json::to_string(&req).unwrap();
            let decoded: ControlRequest = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, req);
        }

        for ok in [true, false] {
            let resp = ControlResponse {
                id: 99,
                ok,
                message: if ok { "ok" } else { "denied" }.to_owned(),
            };
            let json = serde_json::to_string(&resp).unwrap();
            let decoded: ControlResponse = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, resp);
        }

        let challenge = PairingChallenge {
            device_name: "Classroom iPad".to_owned(),
            pin_6: "ééé".to_owned(),
            protocol_version: 2,
        };
        assert_eq!(challenge.pin_6.len(), 6);
        assert!(!challenge.is_valid_pin());
        let challenge_json = serde_json::to_string(&challenge).unwrap();
        let decoded_challenge: PairingChallenge = serde_json::from_str(&challenge_json).unwrap();
        assert_eq!(decoded_challenge, challenge);
    }
}
