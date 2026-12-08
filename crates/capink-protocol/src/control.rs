use capink_core::{
    CameraFilter, ColorRgba, KeyCastStyle, PenButton, PointSample, PointerPhase, PointerSource,
    ToolKind,
};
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
    ToggleShapeFilled,
    CycleStrokeStyle,
    SetTextFont {
        font_family: String,
    },
    CycleTextFont,
    ToggleTextBackdrop,
    ToggleTimer,
    AdjustTimerSecs(i32),
    ResetTimer,
    ToggleLoupe,
    ToggleRainbowInk,
    ToggleCursorHighlight,
    ToggleCameraBubble,
    CycleCameraShape,
    ToggleCameraMirror,
    SetCameraZoom {
        zoom: f32,
    },
    CycleCameraFilter,
    SetCameraFilter {
        filter: CameraFilter,
    },
    CycleCameraRingLight,
    ToggleCursorHaloStyle,
    ToggleCursorHaloShape,
    ToggleKeyCastHud,
    CycleKeyCastStyle,
    SetKeyCastStyle {
        style: KeyCastStyle,
    },
    ShowKeyCap {
        keys: String,
        #[serde(default)]
        label: Option<String>,
    },
    ScreenshotClipboard,
    SaveSnapshotPng,
    ExportPdf,
    SetTool(ToolKind),
    SetColor(ColorRgba),
    IncreaseWidth,
    DecreaseWidth,
    SetWidth {
        width_dip: f32,
    },
    Ping,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlRequest {
    pub id: u64,
    pub command: RemoteCommand,
    #[serde(default)]
    pub auth_token: Option<String>,
}

impl std::fmt::Debug for ControlRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlRequest")
            .field("id", &self.id)
            .field("command", &self.command)
            .field(
                "auth_token",
                &self.auth_token.as_ref().map(|_| "<REDACTED>"),
            )
            .finish()
    }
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

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.device_name.trim().is_empty() {
            return Err("device_name must not be empty");
        }
        if self.device_name.len() > 128 {
            return Err("device_name must be <= 128 bytes");
        }
        if self.device_name.chars().any(|c| c.is_control()) {
            return Err("device_name must not contain control characters");
        }
        if !self.is_valid_pin() {
            return Err("pin_6 must be 6 ASCII digits");
        }
        Ok(())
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

    pub fn validate(&self) -> Result<(), &'static str> {
        let char_count = self.session_id.chars().count();
        if char_count == 0 || char_count > 64 {
            return Err("session_id must be 1..=64 characters");
        }
        if self.session_id.chars().any(|c| c.is_control()) {
            return Err("session_id must not contain control characters");
        }
        if self.parsed_phase().is_none() {
            return Err("invalid pointer phase");
        }
        if !self.sample.x.is_finite()
            || !self.sample.y.is_finite()
            || !self.sample.pressure.is_finite()
            || !self.sample.tilt_x.is_finite()
            || !self.sample.tilt_y.is_finite()
        {
            return Err("non-finite pointer sample values");
        }
        if !(-4.0..=5.0).contains(&self.sample.x) || !(-4.0..=5.0).contains(&self.sample.y) {
            return Err("pointer sample x/y out of range (-4.0..=5.0)");
        }
        if !(0.0..=1.0).contains(&self.sample.pressure) {
            return Err("pointer sample pressure out of range (0.0..=1.0)");
        }
        if !(-90.0..=90.0).contains(&self.sample.tilt_x)
            || !(-90.0..=90.0).contains(&self.sample.tilt_y)
        {
            return Err("pointer sample tilt out of range (-90.0..=90.0)");
        }
        Ok(())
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
            RemoteCommand::IncreaseWidth,
            RemoteCommand::DecreaseWidth,
            RemoteCommand::SetWidth { width_dip: 12.5 },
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
        assert_eq!(commands.len(), 19 + 12);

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

    #[test]
    fn control_request_debug_redacts_auth_token_and_mobile_packet_validates() {
        let secret = "super-secret-bearer-token-999";
        let req_with = ControlRequest {
            id: 1,
            command: RemoteCommand::Ping,
            auth_token: Some(secret.to_owned()),
        };
        let dbg_with = format!("{req_with:?}");
        assert!(!dbg_with.contains(secret));
        assert!(dbg_with.contains("Some(\"<REDACTED>\")"));

        let req_without = ControlRequest {
            id: 2,
            command: RemoteCommand::Undo,
            auth_token: None,
        };
        let dbg_without = format!("{req_without:?}");
        assert!(dbg_without.contains("auth_token: None"));

        let base_pkt = MobileStrokePacket {
            session_id: "ipad-classroom-1".to_owned(),
            seq: 1,
            phase: "down".to_owned(),
            source: PointerSource::Pen,
            button: PenButton::Primary,
            sample: PointSample::new(0.25, 0.75, 0.8, 1_000).with_tilt(10.0, -5.0),
        };
        assert!(base_pkt.validate().is_ok());

        // session_id boundaries & control chars
        let mut bad_sess = base_pkt.clone();
        bad_sess.session_id = String::new();
        assert!(bad_sess.validate().is_err());

        bad_sess.session_id = "a".repeat(65);
        assert!(bad_sess.validate().is_err());

        bad_sess.session_id = "a".repeat(64);
        assert!(bad_sess.validate().is_ok());

        bad_sess.session_id = "sess\n1".to_owned();
        assert!(bad_sess.validate().is_err());

        bad_sess.session_id = "sess\x7F1".to_owned();
        assert!(bad_sess.validate().is_err());

        // invalid phase
        let mut bad_phase = base_pkt.clone();
        bad_phase.phase = "hover".to_owned();
        assert!(bad_phase.validate().is_err());

        // non-finite sample fields
        for bad_sample in [
            PointSample {
                x: f32::NAN,
                ..base_pkt.sample
            },
            PointSample {
                y: f32::INFINITY,
                ..base_pkt.sample
            },
            PointSample {
                pressure: f32::NEG_INFINITY,
                ..base_pkt.sample
            },
            PointSample {
                tilt_x: f32::NAN,
                ..base_pkt.sample
            },
            PointSample {
                tilt_y: f32::INFINITY,
                ..base_pkt.sample
            },
        ] {
            let mut pkt = base_pkt.clone();
            pkt.sample = bad_sample;
            assert!(pkt.validate().is_err());
        }
    }

    #[test]
    fn mobile_packet_range_bounds_and_pairing_challenge_validation() {
        let base_pkt = MobileStrokePacket {
            session_id: "ipad-classroom-1".to_owned(),
            seq: 1,
            phase: "move".to_owned(),
            source: PointerSource::Pen,
            button: PenButton::Primary,
            sample: PointSample::new(0.5, 0.5, 0.5, 1_000),
        };

        // Exact inclusive bounds succeed
        for good_sample in [
            PointSample::new(-4.0, -4.0, 0.0, 1).with_tilt(-90.0, -90.0),
            PointSample::new(5.0, 5.0, 1.0, 2).with_tilt(90.0, 90.0),
        ] {
            let mut pkt = base_pkt.clone();
            pkt.sample = good_sample;
            assert!(pkt.validate().is_ok());
        }

        // Out-of-range finite values rejected
        for bad_sample in [
            PointSample {
                x: -4.01,
                ..base_pkt.sample
            },
            PointSample {
                x: 5.01,
                ..base_pkt.sample
            },
            PointSample {
                y: -4.01,
                ..base_pkt.sample
            },
            PointSample {
                y: 5.01,
                ..base_pkt.sample
            },
            PointSample {
                pressure: -0.01,
                ..base_pkt.sample
            },
            PointSample {
                pressure: 1.01,
                ..base_pkt.sample
            },
            PointSample {
                tilt_x: -90.1,
                ..base_pkt.sample
            },
            PointSample {
                tilt_x: 90.1,
                ..base_pkt.sample
            },
            PointSample {
                tilt_y: -90.1,
                ..base_pkt.sample
            },
            PointSample {
                tilt_y: 90.1,
                ..base_pkt.sample
            },
        ] {
            let mut pkt = base_pkt.clone();
            pkt.sample = bad_sample;
            assert!(pkt.validate().is_err());
        }

        // PairingChallenge validation
        let valid_challenge = PairingChallenge {
            device_name: "a".repeat(128),
            pin_6: "012345".to_owned(),
            protocol_version: 1,
        };
        assert!(valid_challenge.validate().is_ok());

        for bad_name in [
            "".to_owned(),
            "   \t ".to_owned(),
            "a".repeat(129),
            "iPad\nPro".to_owned(),
            "iPad\x00Pro".to_owned(),
            "iPad\x7FPro".to_owned(),
        ] {
            let mut c = valid_challenge.clone();
            c.device_name = bad_name;
            assert!(c.validate().is_err());
        }

        let mut bad_pin = valid_challenge;
        bad_pin.pin_6 = "12ab56".to_owned();
        assert!(bad_pin.validate().is_err());
    }
}
