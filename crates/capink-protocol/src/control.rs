//! Remote control command, request/response, and LAN mobile stroke packet types.

use capink_core::{
    CameraFilter, ColorRgba, KeyCastStyle, PenButton, PointSample, PointerPhase, PointerSource,
    ToolKind,
};
use serde::{Deserialize, Serialize};

/// Command sent over OSC or the JSON-RPC control bridge to control the CapInk desktop overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RemoteCommand {
    /// Clears all annotations on the current page.
    ClearBoard,
    /// Reverts the most recent annotation action.
    Undo,
    /// Re-applies the most recently undone action.
    Redo,
    /// Advances to the next annotation page.
    NextPage,
    /// Returns to the previous annotation page.
    PrevPage,
    /// Toggles overlay visibility.
    ToggleOverlay,
    /// Toggles click-through input passthrough mode.
    ToggleClickThrough,
    /// Toggles whether the toolbar appears in screen capture.
    ToggleToolbarCapture,
    /// Toggles the solid whiteboard backdrop.
    ToggleWhiteboard,
    /// Toggles the solid blackboard backdrop.
    ToggleBlackboard,
    /// Toggles the freeze-zoom capture mode.
    ToggleFreezeZoom,
    /// Toggles fading ink mode.
    ToggleFadingInk,
    /// Toggles filled vs. outlined rendering for shape tools.
    ToggleShapeFilled,
    /// Cycles through available stroke styles.
    CycleStrokeStyle,
    /// Sets the active text-tool font family.
    SetTextFont {
        /// Font family name to select for text annotations.
        font_family: String,
    },
    /// Cycles to the next text-tool font family.
    CycleTextFont,
    /// Toggles the backdrop behind text annotations.
    ToggleTextBackdrop,
    /// Starts or pauses the presentation timer.
    ToggleTimer,
    /// Adds or subtracts seconds from the presentation timer.
    AdjustTimerSecs(i32),
    /// Resets the presentation timer to its initial duration.
    ResetTimer,
    /// Toggles the screen magnifier loupe.
    ToggleLoupe,
    /// Toggles rainbow ink color cycling.
    ToggleRainbowInk,
    /// Toggles the cursor highlight ring.
    ToggleCursorHighlight,
    /// Toggles the camera bubble overlay.
    ToggleCameraBubble,
    /// Cycles through camera bubble mask shapes.
    CycleCameraShape,
    /// Toggles horizontal mirroring of the camera feed.
    ToggleCameraMirror,
    /// Sets the digital zoom factor for the camera bubble.
    SetCameraZoom {
        /// Target zoom multiplier.
        zoom: f32,
    },
    /// Cycles through available camera color filters.
    CycleCameraFilter,
    /// Sets a specific camera color filter.
    SetCameraFilter {
        /// Camera filter preset to apply.
        filter: CameraFilter,
    },
    /// Cycles camera ring-light brightness/mode.
    CycleCameraRingLight,
    /// Toggles between cursor halo visual styles.
    ToggleCursorHaloStyle,
    /// Toggles between cursor halo shapes.
    ToggleCursorHaloShape,
    /// Toggles the on-screen key-cast HUD.
    ToggleKeyCastHud,
    /// Cycles through key-cast HUD visual styles.
    CycleKeyCastStyle,
    /// Sets a specific key-cast HUD visual style.
    SetKeyCastStyle {
        /// Key-cast HUD style preset to apply.
        style: KeyCastStyle,
    },
    /// Displays a transient keycap overlay in the key-cast HUD.
    ShowKeyCap {
        /// Key chord text to display.
        keys: String,
        /// Optional descriptive caption shown alongside the key chord.
        #[serde(default)]
        label: Option<String>,
    },
    /// Captures the annotated frame to the system clipboard.
    ScreenshotClipboard,
    /// Saves the current frame as a PNG snapshot.
    SaveSnapshotPng,
    /// Exports the current session pages to a PDF document.
    ExportPdf,
    /// Selects the active drawing tool.
    SetTool(ToolKind),
    /// Sets the active drawing color.
    SetColor(ColorRgba),
    /// Increases the active stroke width by one step.
    IncreaseWidth,
    /// Decreases the active stroke width by one step.
    DecreaseWidth,
    /// Sets an explicit stroke width in device-independent pixels.
    SetWidth {
        /// Target stroke width in DIPs.
        width_dip: f32,
    },
    /// Liveness check command that returns an acknowledgement without mutating state.
    Ping,
}

/// Request envelope sent over the JSON-RPC control bridge.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlRequest {
    /// Caller-assigned correlation identifier echoed in [`ControlResponse::id`].
    pub id: u64,
    /// Remote command to execute.
    pub command: RemoteCommand,
    /// Optional shared-secret bearer token for authenticating the request.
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

/// Response envelope returned by the JSON-RPC control bridge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlResponse {
    /// Correlation identifier copied from the matching [`ControlRequest::id`].
    pub id: u64,
    /// Whether the command was accepted and executed successfully.
    pub ok: bool,
    /// Human-readable status or error message.
    pub message: String,
}

/// Low-latency LAN packet sent by iPadOS (`PencilKit`) or Android Companion at 120Hz+.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MobileStrokePacket {
    /// Sender session identifier (1..=64 non-control characters).
    pub session_id: String,
    /// Monotonic packet sequence number within the session.
    pub seq: u64,
    /// Wire pointer phase name (`"down"`, `"move"`, or `"up"`).
    pub phase: String,
    /// Input device class producing the sample.
    pub source: PointerSource,
    /// Active stylus or pointer button state.
    pub button: PenButton,
    /// Normalized pointer coordinates, pressure, tilt, and timestamp.
    pub sample: PointSample,
}

impl MobileStrokePacket {
    /// Parses [`Self::phase`] into a typed [`PointerPhase`], returning `None` for unknown values.
    pub fn parsed_phase(&self) -> Option<PointerPhase> {
        match self.phase.as_str() {
            "down" => Some(PointerPhase::Down),
            "move" => Some(PointerPhase::Move),
            "up" => Some(PointerPhase::Up),
            _ => None,
        }
    }

    /// Validates identifier length/characters, phase name, finiteness, and numeric bounds.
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
    fn mobile_stroke_packet_roundtrip() {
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
    fn rejects_invalid_phases_and_parses_auth_token() {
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
    fn mobile_packet_range_bounds() {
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
    }
}
