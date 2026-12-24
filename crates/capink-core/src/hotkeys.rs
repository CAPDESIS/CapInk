use crate::model::ToolKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

/// Activation scope required for a hotkey binding to fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyScope {
    /// Active globally regardless of overlay visibility.
    AlwaysGlobal,
    /// Active only while the overlay window is visible.
    WhenOverlayVisible,
    /// Active only when the canvas is interactive (not click-through).
    WhenCanvasInteractive,
}

/// Logical command dispatched by hotkeys or toolbar actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Action {
    /// Toggle overlay window visibility.
    ToggleOverlay,
    /// Toggle click-through passthrough mode.
    ToggleClickThrough,
    /// Toggle excluding the toolbar from screen capture.
    ToggleToolbarCaptureVisibility,
    /// Clear all ink on the current page.
    ClearBoard,
    /// Undo the most recent ink operation.
    Undo,
    /// Redo the most recently undone ink operation.
    Redo,
    /// Switch the active drawing tool.
    SelectTool(ToolKind),
    /// Advance to the next color in the active palette.
    CycleColor,
    /// Toggle whiteboard background mode.
    ToggleWhiteboard,
    /// Toggle blackboard background mode.
    ToggleBlackboard,
    /// Toggle frozen-screen zoom mode.
    ToggleFreezeZoom,
    /// Toggle temporary fading ink mode.
    ToggleFadingInk,
    /// Toggle filled shape rendering.
    ToggleShapeFilled,
    /// Cycle solid, dashed, and dotted stroke styles.
    CycleStrokeStyle,
    /// Cycle the text annotation font family.
    CycleTextFont,
    /// Toggle the pill backdrop behind text annotations.
    ToggleTextBackdrop,
    /// Toggle the presenter timer.
    ToggleTimer,
    /// Adjust the presenter timer duration by the given number of seconds.
    AdjustTimerSecs(i32),
    /// Reset the presenter timer to its configured start value.
    ResetTimer,
    /// Toggle the screen magnifier loupe.
    ToggleLoupe,
    /// Toggle rainbow ink color cycling.
    ToggleRainbowInk,
    /// Toggle cursor highlight halo rendering.
    ToggleCursorHighlight,
    /// Toggle the presenter camera bubble overlay.
    ToggleCameraBubble,
    /// Toggle the keycast HUD overlay.
    ToggleKeyCastHud,
    /// Copy a board screenshot to the clipboard.
    ScreenshotClipboard,
    /// Save a PNG snapshot of the current board to disk.
    SaveSnapshotPng,
    /// Export the current board or deck to PDF.
    ExportPdf,
    /// Switch to the next board page.
    NextPage,
    /// Switch to the previous board page.
    PrevPage,
    /// Append and activate a new blank board page.
    NewPage,
    /// Increase the active tool stroke width.
    IncreaseWidth,
    /// Decrease the active tool stroke width.
    DecreaseWidth,
}

impl Action {
    /// Returns the [`HotkeyScope`] governing when this action may be triggered.
    pub const fn hotkey_scope(self) -> HotkeyScope {
        match self {
            Self::ToggleOverlay | Self::ToggleCameraBubble => HotkeyScope::AlwaysGlobal,
            Self::ToggleClickThrough
            | Self::ToggleToolbarCaptureVisibility
            | Self::ToggleFreezeZoom
            | Self::ToggleTimer
            | Self::ToggleLoupe
            | Self::ToggleCursorHighlight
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

/// Physical keyboard layout used when validating AltGr safety rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyboardLayout {
    /// Standard US ANSI layout.
    UsAnsi,
    /// Spanish / Latin American layout with `AltGr` dead/symbol keys.
    LatamEs,
}

/// Modifier key bitset associated with a [`HotkeyBinding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Modifiers {
    /// Control key modifier.
    pub ctrl: bool,
    /// Shift key modifier.
    pub shift: bool,
    /// Alt / Option key modifier.
    pub alt: bool,
    /// Super / Windows / Command key modifier.
    pub meta: bool,
    /// Explicit Right Alt (`AltGr`) state on international keyboards.
    pub right_alt_gr: bool,
}

impl Modifiers {
    /// Default `Ctrl+Shift` modifier chord.
    pub const CTRL_SHIFT: Self = Self {
        ctrl: true,
        shift: true,
        alt: false,
        meta: false,
        right_alt_gr: false,
    };

    /// AltGr-safe `Ctrl+Shift+Alt` modifier chord.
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

/// Logical bindable key code independent of OS virtual-key constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    /// Letter `A` key.
    A,
    /// Letter `B` key.
    B,
    /// Letter `C` key.
    C,
    /// Letter `D` key.
    D,
    /// Letter `E` key.
    E,
    /// Letter `F` key.
    F,
    /// Letter `G` key.
    G,
    /// Letter `H` key.
    H,
    /// Letter `I` key.
    I,
    /// Letter `J` key.
    J,
    /// Letter `K` key.
    K,
    /// Letter `L` key.
    L,
    /// Letter `M` key.
    M,
    /// Letter `N` key.
    N,
    /// Letter `O` key.
    O,
    /// Letter `P` key.
    P,
    /// Letter `Q` key.
    Q,
    /// Letter `R` key.
    R,
    /// Letter `S` key.
    S,
    /// Letter `T` key.
    T,
    /// Letter `U` key.
    U,
    /// Letter `V` key.
    V,
    /// Letter `W` key.
    W,
    /// Letter `X` key.
    X,
    /// Letter `Y` key.
    Y,
    /// Letter `Z` key.
    Z,
    /// Digit `0` key.
    Digit0,
    /// Digit `1` key.
    Digit1,
    /// Digit `2` key.
    Digit2,
    /// Digit `3` key.
    Digit3,
    /// Digit `4` key.
    Digit4,
    /// Digit `5` key.
    Digit5,
    /// Digit `6` key.
    Digit6,
    /// Digit `7` key.
    Digit7,
    /// Digit `8` key.
    Digit8,
    /// Digit `9` key.
    Digit9,
    /// Left bracket `[` key.
    BracketLeft,
    /// Right bracket `]` key.
    BracketRight,
    /// Page Up navigation key.
    PageUp,
    /// Page Down navigation key.
    PageDown,
    /// Function key `F1`.
    F1,
    /// Function key `F2`.
    F2,
    /// Function key `F3`.
    F3,
    /// Function key `F4`.
    F4,
    /// Function key `F5`.
    F5,
    /// Function key `F6`.
    F6,
    /// Function key `F7`.
    F7,
    /// Function key `F8`.
    F8,
    /// Function key `F9`.
    F9,
    /// Function key `F10`.
    F10,
    /// Function key `F11`.
    F11,
    /// Function key `F12`.
    F12,
    /// Space bar key.
    Space,
    /// Escape key.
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

/// Modifier chord paired with a primary [`KeyCode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HotkeyBinding {
    /// Required modifier keys.
    pub modifiers: Modifiers,
    /// Primary key to trigger the binding.
    pub key: KeyCode,
}

impl HotkeyBinding {
    /// Constructs a new hotkey binding from `modifiers` and `key`.
    pub const fn new(modifiers: Modifiers, key: KeyCode) -> Self {
        Self { modifiers, key }
    }

    /// Formats this binding as a human-readable shortcut label (for example `Ctrl+Shift+P`).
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

/// Validation or deserialization error produced by a [`HotkeyProfile`].
#[derive(Debug, Error, PartialEq, Eq)]
pub enum HotkeyError {
    /// Binding lacks any primary modifier (`Ctrl`, `Alt`, or `Win`/`Meta`).
    #[error("binding for {action:?} requires a primary modifier (Ctrl, Alt, or Win)")]
    MissingModifier {
        /// Action whose binding is missing a modifier.
        action: Action,
    },
    /// Binding collides with `AltGr` (`Ctrl+RightAlt`) on Spanish/LATAM keyboards.
    #[error("binding for {action:?} collides with LATAM AltGr (Ctrl+RightAlt)")]
    AltGrCollision {
        /// Action whose binding collides with `AltGr`.
        action: Action,
    },
    /// Two actions share the same hotkey binding.
    #[error("duplicate binding shared between {first:?} and {second:?}")]
    DuplicateBinding {
        /// First action using the binding.
        first: Action,
        /// Second action using the same binding.
        second: Action,
    },
    /// Hotkey profile JSON could not be parsed.
    #[error("failed to parse hotkey profile JSON: {0}")]
    InvalidJson(String),
}

/// Named collection of validated hotkey bindings for a keyboard layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyProfile {
    /// User-visible profile name.
    pub name: String,
    /// Target keyboard layout used for conflict/AltGr validation.
    pub layout: KeyboardLayout,
    /// Mapping from logical [`Action`] to [`HotkeyBinding`].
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

    /// Validates that every binding has a primary modifier, avoids LATAM `AltGr` collisions, and is unique.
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

    /// Returns the display label for the binding assigned to `action`, if present.
    pub fn binding_label(&self, action: Action) -> Option<String> {
        self.bindings
            .get(&action)
            .map(HotkeyBinding::format_display)
    }

    /// Serializes this hotkey profile as pretty-printed JSON.
    pub fn to_json(&self) -> Result<String, HotkeyError> {
        serde_json::to_string_pretty(self).map_err(|e| HotkeyError::InvalidJson(e.to_string()))
    }

    /// Deserializes a hotkey profile from JSON and validates it before returning.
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
