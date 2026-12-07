use crate::model::ToolKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyScope {
    AlwaysGlobal,
    WhenOverlayVisible,
    WhenCanvasInteractive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Action {
    ToggleOverlay,
    ToggleClickThrough,
    ToggleToolbarCaptureVisibility,
    ClearBoard,
    Undo,
    Redo,
    SelectTool(ToolKind),
    CycleColor,
    ToggleWhiteboard,
    ToggleBlackboard,
    ToggleFreezeZoom,
    ToggleFadingInk,
    ToggleShapeFilled,
    CycleStrokeStyle,
    CycleTextFont,
    ToggleTextBackdrop,
    ToggleTimer,
    AdjustTimerSecs(i32),
    ResetTimer,
    ToggleLoupe,
    ToggleRainbowInk,
    ToggleCursorHighlight,
    ToggleCameraBubble,
    ToggleKeyCastHud,
    ScreenshotClipboard,
    SaveSnapshotPng,
    ExportPdf,
    NextPage,
    PrevPage,
    NewPage,
    IncreaseWidth,
    DecreaseWidth,
}

impl Action {
    pub const fn hotkey_scope(self) -> HotkeyScope {
        match self {
            Self::ToggleOverlay => HotkeyScope::AlwaysGlobal,
            Self::ToggleClickThrough
            | Self::ToggleToolbarCaptureVisibility
            | Self::ToggleFreezeZoom
            | Self::ToggleTimer
            | Self::ToggleLoupe
            | Self::ToggleCursorHighlight
            | Self::ToggleCameraBubble
            | Self::ToggleKeyCastHud => HotkeyScope::WhenOverlayVisible,
            Self::ClearBoard
            | Self::Undo
            | Self::Redo
            | Self::SelectTool(_)
            | Self::CycleColor
            | Self::ToggleWhiteboard
            | Self::ToggleBlackboard
            | Self::ToggleFadingInk
            | Self::ToggleShapeFilled
            | Self::CycleStrokeStyle
            | Self::CycleTextFont
            | Self::ToggleTextBackdrop
            | Self::AdjustTimerSecs(_)
            | Self::ResetTimer
            | Self::ToggleRainbowInk
            | Self::ScreenshotClipboard
            | Self::SaveSnapshotPng
            | Self::ExportPdf
            | Self::NextPage
            | Self::PrevPage
            | Self::NewPage
            | Self::IncreaseWidth
            | Self::DecreaseWidth => HotkeyScope::WhenCanvasInteractive,
        }
    }

    /// Ordered catalog of all 41 user-configurable hotkey actions across mode, tools, style, presenter, studio, boards, and width.
    pub const ALL_CONFIGURABLE: &'static [Action] = &[
        Self::ToggleOverlay,
        Self::ToggleClickThrough,
        Self::ToggleToolbarCaptureVisibility,
        Self::ToggleFreezeZoom,
        Self::SelectTool(ToolKind::Pen),
        Self::SelectTool(ToolKind::Highlighter),
        Self::SelectTool(ToolKind::EraserStroke),
        Self::SelectTool(ToolKind::Arrow),
        Self::SelectTool(ToolKind::Rect),
        Self::SelectTool(ToolKind::Ellipse),
        Self::SelectTool(ToolKind::Line),
        Self::SelectTool(ToolKind::TextBlock),
        Self::SelectTool(ToolKind::StepBadge),
        Self::SelectTool(ToolKind::Laser),
        Self::SelectTool(ToolKind::Spotlight),
        Self::SelectTool(ToolKind::Redact),
        Self::ToggleShapeFilled,
        Self::CycleStrokeStyle,
        Self::CycleTextFont,
        Self::ToggleTextBackdrop,
        Self::CycleColor,
        Self::ToggleFadingInk,
        Self::ToggleRainbowInk,
        Self::ToggleLoupe,
        Self::ToggleTimer,
        Self::ToggleCursorHighlight,
        Self::ToggleCameraBubble,
        Self::ToggleKeyCastHud,
        Self::ToggleWhiteboard,
        Self::ToggleBlackboard,
        Self::Undo,
        Self::Redo,
        Self::ClearBoard,
        Self::NewPage,
        Self::PrevPage,
        Self::NextPage,
        Self::ScreenshotClipboard,
        Self::SaveSnapshotPng,
        Self::ExportPdf,
        Self::DecreaseWidth,
        Self::IncreaseWidth,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyboardLayout {
    UsAnsi,
    LatamEs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
    pub right_alt_gr: bool,
}

impl Modifiers {
    pub const CTRL_SHIFT: Self = Self {
        ctrl: true,
        shift: true,
        alt: false,
        meta: false,
        right_alt_gr: false,
    };

    pub const CTRL_ALT_SAFE: Self = Self {
        ctrl: true,
        shift: true,
        alt: true,
        meta: false,
        right_alt_gr: false,
    };

    /// On Windows Spanish/LATAM keyboards, `AltGr` generates `Ctrl + RightAlt` (or `Alt` + `Ctrl` without `Shift`)
    /// colliding with `{ } [ ] @ \ | ~`.
    pub const fn collides_with_alt_gr(self) -> bool {
        self.right_alt_gr || (self.ctrl && self.alt && !self.shift && !self.meta)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    BracketLeft,
    BracketRight,
    PageUp,
    PageDown,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Space,
    Escape,
}

impl KeyCode {
    /// All 54 bindable keys supported across core, settings UI, and Win32 VK translation.
    pub const ALL: &'static [KeyCode] = &[
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
        Self::J,
        Self::K,
        Self::L,
        Self::M,
        Self::N,
        Self::O,
        Self::P,
        Self::Q,
        Self::R,
        Self::S,
        Self::T,
        Self::U,
        Self::V,
        Self::W,
        Self::X,
        Self::Y,
        Self::Z,
        Self::Digit0,
        Self::Digit1,
        Self::Digit2,
        Self::Digit3,
        Self::Digit4,
        Self::Digit5,
        Self::Digit6,
        Self::Digit7,
        Self::Digit8,
        Self::Digit9,
        Self::BracketLeft,
        Self::BracketRight,
        Self::PageUp,
        Self::PageDown,
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::Space,
        Self::Escape,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub modifiers: Modifiers,
    pub key: KeyCode,
}

impl HotkeyBinding {
    pub const fn new(modifiers: Modifiers, key: KeyCode) -> Self {
        Self { modifiers, key }
    }

    pub fn format_display(&self) -> String {
        let mut parts: Vec<&'static str> = Vec::with_capacity(6);
        if self.modifiers.ctrl {
            parts.push("Ctrl");
        }
        if self.modifiers.shift {
            parts.push("Shift");
        }
        if self.modifiers.alt {
            parts.push("Alt");
        }
        if self.modifiers.meta {
            parts.push("Win");
        }
        if self.modifiers.right_alt_gr {
            parts.push("AltGr");
        }
        let key_str = match self.key {
            KeyCode::A => "A",
            KeyCode::B => "B",
            KeyCode::C => "C",
            KeyCode::D => "D",
            KeyCode::E => "E",
            KeyCode::F => "F",
            KeyCode::G => "G",
            KeyCode::H => "H",
            KeyCode::I => "I",
            KeyCode::J => "J",
            KeyCode::K => "K",
            KeyCode::L => "L",
            KeyCode::M => "M",
            KeyCode::N => "N",
            KeyCode::O => "O",
            KeyCode::P => "P",
            KeyCode::Q => "Q",
            KeyCode::R => "R",
            KeyCode::S => "S",
            KeyCode::T => "T",
            KeyCode::U => "U",
            KeyCode::V => "V",
            KeyCode::W => "W",
            KeyCode::X => "X",
            KeyCode::Y => "Y",
            KeyCode::Z => "Z",
            KeyCode::Digit0 => "0",
            KeyCode::Digit1 => "1",
            KeyCode::Digit2 => "2",
            KeyCode::Digit3 => "3",
            KeyCode::Digit4 => "4",
            KeyCode::Digit5 => "5",
            KeyCode::Digit6 => "6",
            KeyCode::Digit7 => "7",
            KeyCode::Digit8 => "8",
            KeyCode::Digit9 => "9",
            KeyCode::BracketLeft => "[",
            KeyCode::BracketRight => "]",
            KeyCode::PageUp => "PgUp",
            KeyCode::PageDown => "PgDn",
            KeyCode::F1 => "F1",
            KeyCode::F2 => "F2",
            KeyCode::F3 => "F3",
            KeyCode::F4 => "F4",
            KeyCode::F5 => "F5",
            KeyCode::F6 => "F6",
            KeyCode::F7 => "F7",
            KeyCode::F8 => "F8",
            KeyCode::F9 => "F9",
            KeyCode::F10 => "F10",
            KeyCode::F11 => "F11",
            KeyCode::F12 => "F12",
            KeyCode::Space => "Space",
            KeyCode::Escape => "Esc",
        };
        parts.push(key_str);
        parts.join("+")
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("binding for {action:?} requires a primary modifier (Ctrl, Alt, or Win)")]
    MissingModifier { action: Action },
    #[error("binding for {action:?} collides with LATAM AltGr (Ctrl+RightAlt)")]
    AltGrCollision { action: Action },
    #[error("duplicate binding shared between {first:?} and {second:?}")]
    DuplicateBinding { first: Action, second: Action },
    #[error("failed to parse hotkey profile JSON: {0}")]
    InvalidJson(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyProfile {
    pub name: String,
    pub layout: KeyboardLayout,
    #[serde(with = "bindings_as_vec")]
    pub bindings: BTreeMap<Action, HotkeyBinding>,
}

mod bindings_as_vec {
    use super::{Action, HotkeyBinding};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    #[derive(Serialize, Deserialize)]
    struct HotkeyEntry {
        action: Action,
        binding: HotkeyBinding,
    }

    pub fn serialize<S>(
        map: &BTreeMap<Action, HotkeyBinding>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<HotkeyEntry> = map
            .iter()
            .map(|(&action, &binding)| HotkeyEntry { action, binding })
            .collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<Action, HotkeyBinding>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<HotkeyEntry>::deserialize(deserializer)?;
        let mut map = BTreeMap::new();
        for entry in entries {
            map.insert(entry.action, entry.binding);
        }
        Ok(map)
    }
}

impl HotkeyProfile {
    /// Generates a conflict-free, mnemonic, VS Code-friendly, AltGr-safe default hotkey profile.
    pub fn default_for(layout: KeyboardLayout) -> Self {
        let mut bindings = BTreeMap::new();
        // Global hotkeys use Ctrl+Shift (or Ctrl+Shift+Alt for secondary actions) so they
        // stay memorable by initial letter, never collide with LATAM AltGr, and never steal
        // single-key typing inside code editors.

        // Mode & overlay controls
        bindings.insert(
            Action::ToggleOverlay,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::D),
        );
        bindings.insert(
            Action::ToggleClickThrough,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Space),
        );
        bindings.insert(
            Action::ToggleToolbarCaptureVisibility,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::V),
        );
        bindings.insert(
            Action::ToggleFreezeZoom,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::Z),
        );

        // Mnemonic drawing & shape tools
        bindings.insert(
            Action::SelectTool(ToolKind::Pen),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::P),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Highlighter),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::H),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::EraserStroke),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::E),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Arrow),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::A),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Rect),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::R),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Ellipse),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::O),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Line),
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::L),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::TextBlock),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::T),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::StepBadge),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Digit1),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Laser),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::L),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Spotlight),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::S),
        );
        bindings.insert(
            Action::SelectTool(ToolKind::Redact),
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::R),
        );

        // Shape fill, border style, color & presenter effects
        bindings.insert(
            Action::ToggleShapeFilled,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::F),
        );
        bindings.insert(
            Action::CycleStrokeStyle,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::D),
        );
        bindings.insert(
            Action::CycleTextFont,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::A),
        );
        bindings.insert(
            Action::ToggleTextBackdrop,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::B),
        );
        bindings.insert(
            Action::CycleColor,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::C),
        );
        bindings.insert(
            Action::ToggleFadingInk,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::F),
        );
        bindings.insert(
            Action::ToggleRainbowInk,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::C),
        );
        bindings.insert(
            Action::ToggleLoupe,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::M),
        );
        bindings.insert(
            Action::ToggleTimer,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::T),
        );
        bindings.insert(
            Action::ToggleCursorHighlight,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::H),
        );
        bindings.insert(
            Action::ToggleCameraBubble,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::V),
        );
        bindings.insert(
            Action::ToggleKeyCastHud,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::K),
        );

        // Boards, history & pages
        bindings.insert(
            Action::ToggleWhiteboard,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::W),
        );
        bindings.insert(
            Action::ToggleBlackboard,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::B),
        );
        bindings.insert(
            Action::Undo,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Z),
        );
        bindings.insert(
            Action::Redo,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Y),
        );
        bindings.insert(
            Action::ClearBoard,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::X),
        );
        bindings.insert(
            Action::NewPage,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::N),
        );
        bindings.insert(
            Action::PrevPage,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::PageUp),
        );
        bindings.insert(
            Action::NextPage,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::PageDown),
        );

        // Capture & export
        bindings.insert(
            Action::ScreenshotClipboard,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::S),
        );
        bindings.insert(
            Action::SaveSnapshotPng,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::P),
        );
        bindings.insert(
            Action::ExportPdf,
            HotkeyBinding::new(Modifiers::CTRL_ALT_SAFE, KeyCode::E),
        );

        // Stroke width
        bindings.insert(
            Action::DecreaseWidth,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::BracketLeft),
        );
        bindings.insert(
            Action::IncreaseWidth,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::BracketRight),
        );

        let name = match layout {
            KeyboardLayout::UsAnsi => "US ANSI Default".to_owned(),
            KeyboardLayout::LatamEs => "LATAM AltGr-Safe Default".to_owned(),
        };

        Self {
            name,
            layout,
            bindings,
        }
    }

    pub fn validate(&self) -> Result<(), HotkeyError> {
        let mut seen: HashSet<HotkeyBinding> = HashSet::new();
        let mut owner: BTreeMap<HotkeyBinding, Action> = BTreeMap::new();

        // Compare by binding uniqueness
        for (&action, &binding) in &self.bindings {
            if !(binding.modifiers.ctrl
                || binding.modifiers.alt
                || binding.modifiers.meta
                || binding.modifiers.right_alt_gr)
            {
                return Err(HotkeyError::MissingModifier { action });
            }
            if self.layout == KeyboardLayout::LatamEs && binding.modifiers.collides_with_alt_gr() {
                return Err(HotkeyError::AltGrCollision { action });
            }
            if !seen.insert(binding) {
                let first = owner[&binding];
                return Err(HotkeyError::DuplicateBinding {
                    first,
                    second: action,
                });
            }
            owner.insert(binding, action);
        }
        Ok(())
    }

    pub fn binding_label(&self, action: Action) -> Option<String> {
        self.bindings
            .get(&action)
            .map(HotkeyBinding::format_display)
    }

    pub fn to_json(&self) -> Result<String, HotkeyError> {
        serde_json::to_string_pretty(self).map_err(|e| HotkeyError::InvalidJson(e.to_string()))
    }

    pub fn from_json(raw: &str) -> Result<Self, HotkeyError> {
        let profile: Self =
            serde_json::from_str(raw).map_err(|e| HotkeyError::InvalidJson(e.to_string()))?;
        profile.validate()?;
        Ok(profile)
    }
}

impl Ord for HotkeyBinding {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.modifiers.ctrl,
            self.modifiers.shift,
            self.modifiers.alt,
            self.modifiers.meta,
            self.modifiers.right_alt_gr,
            self.key as u8,
        )
            .cmp(&(
                other.modifiers.ctrl,
                other.modifiers.shift,
                other.modifiers.alt,
                other.modifiers.meta,
                other.modifiers.right_alt_gr,
                other.key as u8,
            ))
    }
}

impl PartialOrd for HotkeyBinding {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_us_and_latam_profiles_have_zero_conflicts() {
        for layout in [KeyboardLayout::UsAnsi, KeyboardLayout::LatamEs] {
            let profile = HotkeyProfile::default_for(layout);
            assert!(profile.validate().is_ok());
            assert_eq!(profile.bindings.len(), Action::ALL_CONFIGURABLE.len());
            for action in Action::ALL_CONFIGURABLE {
                assert!(
                    profile.bindings.contains_key(action),
                    "missing default binding for configurable action {action:?}"
                );
            }
            let json = profile.to_json().unwrap();
            let roundtrip = HotkeyProfile::from_json(&json).unwrap();
            assert_eq!(profile, roundtrip);
        }
    }

    #[test]
    fn latam_profile_rejects_alt_gr_collision() {
        let mut profile = HotkeyProfile::default_for(KeyboardLayout::LatamEs);
        profile.bindings.insert(
            Action::ToggleClickThrough,
            HotkeyBinding::new(
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::default()
                },
                KeyCode::C,
            ),
        );
        assert_eq!(
            profile.validate(),
            Err(HotkeyError::AltGrCollision {
                action: Action::ToggleClickThrough
            })
        );
    }

    #[test]
    fn duplicate_binding_and_invalid_json_are_rejected() {
        let mut profile = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        let existing = profile.bindings[&Action::Undo];
        profile.bindings.insert(Action::Redo, existing);
        let err = profile.validate().unwrap_err();
        assert!(matches!(err, HotkeyError::DuplicateBinding { .. }));

        let json_err = HotkeyProfile::from_json("{ not valid json").unwrap_err();
        assert!(matches!(json_err, HotkeyError::InvalidJson(_)));
    }

    #[test]
    fn alt_gr_combinations_us_allow_and_invalid_json_profile() {
        // AltGr collision matrix
        assert!(
            Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::default()
            }
            .collides_with_alt_gr()
        );
        assert!(!Modifiers::CTRL_ALT_SAFE.collides_with_alt_gr()); // ctrl+alt+shift is safe
        assert!(
            !Modifiers {
                ctrl: true,
                alt: true,
                meta: true,
                ..Modifiers::default()
            }
            .collides_with_alt_gr()
        );
        assert!(
            Modifiers {
                right_alt_gr: true,
                shift: true,
                ..Modifiers::default()
            }
            .collides_with_alt_gr()
        );

        // UsAnsi allows Ctrl+Alt without AltGrCollision
        let mut us = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        us.bindings.insert(
            Action::ClearBoard,
            HotkeyBinding::new(
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::default()
                },
                KeyCode::X,
            ),
        );
        assert!(us.validate().is_ok());

        // Valid JSON structure for LatamEs with AltGr binding is rejected by from_json via validate()
        let mut latam = HotkeyProfile::default_for(KeyboardLayout::LatamEs);
        latam.bindings.insert(
            Action::ClearBoard,
            HotkeyBinding::new(
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::default()
                },
                KeyCode::X,
            ),
        );
        let invalid_latam_json = latam.to_json().unwrap();
        assert_eq!(
            HotkeyProfile::from_json(&invalid_latam_json),
            Err(HotkeyError::AltGrCollision {
                action: Action::ClearBoard
            })
        );

        // Valid JSON structure with duplicate binding is rejected by from_json
        let mut dup = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        let undo_binding = dup.bindings[&Action::Undo];
        dup.bindings.insert(Action::Redo, undo_binding);
        let dup_json = dup.to_json().unwrap();
        assert!(matches!(
            HotkeyProfile::from_json(&dup_json),
            Err(HotkeyError::DuplicateBinding { .. })
        ));
    }

    #[test]
    fn hotkey_scope_and_binding_display_formatting() {
        assert_eq!(
            Action::ToggleOverlay.hotkey_scope(),
            HotkeyScope::AlwaysGlobal
        );
        assert_eq!(
            Action::ToggleClickThrough.hotkey_scope(),
            HotkeyScope::WhenOverlayVisible
        );
        assert_eq!(
            Action::ToggleToolbarCaptureVisibility.hotkey_scope(),
            HotkeyScope::WhenOverlayVisible
        );
        assert_eq!(
            Action::ToggleFreezeZoom.hotkey_scope(),
            HotkeyScope::WhenOverlayVisible
        );
        assert_eq!(
            Action::SelectTool(ToolKind::Pen).hotkey_scope(),
            HotkeyScope::WhenCanvasInteractive
        );
        assert_eq!(
            Action::Undo.hotkey_scope(),
            HotkeyScope::WhenCanvasInteractive
        );

        let profile = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Pen))
                .as_deref(),
            Some("Ctrl+Shift+P")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Highlighter))
                .as_deref(),
            Some("Ctrl+Shift+H")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::EraserStroke))
                .as_deref(),
            Some("Ctrl+Shift+E")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Arrow))
                .as_deref(),
            Some("Ctrl+Shift+A")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Rect))
                .as_deref(),
            Some("Ctrl+Shift+R")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Ellipse))
                .as_deref(),
            Some("Ctrl+Shift+O")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::TextBlock))
                .as_deref(),
            Some("Ctrl+Shift+T")
        );
        assert_eq!(
            profile
                .binding_label(Action::SelectTool(ToolKind::Laser))
                .as_deref(),
            Some("Ctrl+Shift+L")
        );
        assert_eq!(
            profile.binding_label(Action::ToggleShapeFilled).as_deref(),
            Some("Ctrl+Shift+F")
        );
        assert_eq!(
            profile.binding_label(Action::ToggleFreezeZoom).as_deref(),
            Some("Ctrl+Shift+Alt+Z")
        );
        assert_eq!(
            profile.binding_label(Action::ToggleClickThrough).as_deref(),
            Some("Ctrl+Shift+Space")
        );
        assert_eq!(
            profile.binding_label(Action::DecreaseWidth).as_deref(),
            Some("Ctrl+Shift+[")
        );
        assert_eq!(
            profile.binding_label(Action::IncreaseWidth).as_deref(),
            Some("Ctrl+Shift+]")
        );
        assert_eq!(profile.binding_label(Action::ResetTimer), None);
        for key in KeyCode::ALL {
            assert!(
                !HotkeyBinding::new(Modifiers::CTRL_SHIFT, *key)
                    .format_display()
                    .is_empty()
            );
        }

        let ctrl_alt_s = HotkeyBinding::new(
            Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::default()
            },
            KeyCode::S,
        );
        assert_eq!(ctrl_alt_s.format_display(), "Ctrl+Alt+S");

        // Bare keys without a primary modifier are rejected
        let mut bare_profile = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        bare_profile.bindings.insert(
            Action::ClearBoard,
            HotkeyBinding::new(Modifiers::default(), KeyCode::C),
        );
        assert_eq!(
            bare_profile.validate(),
            Err(HotkeyError::MissingModifier {
                action: Action::ClearBoard
            })
        );
    }
}
