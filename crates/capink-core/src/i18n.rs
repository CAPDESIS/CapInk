/// Supported resolved UI locales in CapInk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    /// English locale (`en-US`).
    En,
    /// Spanish locale (`es-ES`).
    Es,
}

impl Locale {
    /// Returns the short two-letter ISO language code (`"en"` or `"es"`).
    #[inline]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    /// Returns the canonical BCP-47 locale tag (`"en-US"` or `"es-ES"`).
    #[inline]
    pub const fn bcp47_tag(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::Es => "es-ES",
        }
    }
}

/// User-configured language preference (`system` auto-detects OS locale).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguageSetting {
    #[default]
    /// Follow the operating system locale.
    System,
    /// Force English (`en-US`).
    En,
    /// Force Spanish (`es-ES`).
    Es,
}

impl LanguageSetting {
    /// Parses a language preference string lossily, defaulting unknown inputs to [`Self::System`].
    pub fn from_str_lossy(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower == "es" || lower.starts_with("es-") || lower.starts_with("es_") {
            Self::Es
        } else if lower == "en" || lower.starts_with("en-") || lower.starts_with("en_") {
            Self::En
        } else {
            Self::System
        }
    }

    /// Returns the persisted canonical tag (`"system"`, `"en-US"`, or `"es-ES"`).
    #[inline]
    pub const fn canonical_tag(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en-US",
            Self::Es => "es-ES",
        }
    }

    /// Resolves this setting to a concrete [`Locale`], using `system_locale` for [`Self::System`].
    #[inline]
    pub const fn resolve(self, system_locale: Locale) -> Locale {
        match self {
            Self::System => system_locale,
            Self::En => Locale::En,
            Self::Es => Locale::Es,
        }
    }
}

/// Complete catalog of user-facing UI keys across toolbar, tray, menus, windows, and advisories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiKey {
    /// Localized string for "CapInk Overlay".
    WindowOverlayTitle,
    /// Localized string for "CapInk Toolbar".
    WindowToolbarTitle,
    /// Localized string for "CapInk Tooltip".
    WindowTooltipTitle,
    /// Localized string for "CapInk - Screen Annotation".
    TrayAppTooltip,
    /// Localized string for "Move Toolbar (Drag)".
    ToolbarGripTooltip,
    /// Localized string for "Expand Toolbar".
    ToolbarExpandTooltip,
    /// Localized string for "Collapse Toolbar".
    ToolbarCollapseTooltip,
    /// Localized string for "Pen - Draw".
    ToolPen,
    /// Localized string for "Highlighter".
    ToolHighlighter,
    /// Localized string for "Eraser".
    ToolEraser,
    /// Localized string for "Area Eraser".
    ToolEraserArea,
    /// Localized string for "Arrow".
    ToolArrow,
    /// Localized string for "Rectangle".
    ToolRectangle,
    /// Localized string for "Ellipse".
    ToolEllipse,
    /// Localized string for "Line".
    ToolLine,
    /// Localized string for "Text Block".
    ToolTextBlock,
    /// Localized string for "Step Badge".
    ToolStepBadge,
    /// Localized string for "Laser Pointer".
    ToolLaserPointer,
    /// Localized string for "Spotlight".
    ToolSpotlight,
    /// Localized string for "Privacy Redact / Mosaic".
    ToolRedact,
    /// Localized string for "Magnifier Loupe".
    ToolLoupe,
    /// Localized string for "Break Timer".
    ToolTimer,
    /// Localized string for "Rainbow Ink".
    ToolRainbowInk,
    /// Localized string for "Board Mode (White / Black / Clear)".
    ToolBoardMode,
    /// Localized string for "Cycle Canvas Grid".
    ToolCycleGrid,
    /// Localized string for "Freeze + Zoom".
    ToolFreezeZoom,
    /// Localized string for "Cycle Color".
    ToolCycleColor,
    /// Localized string for "Undo".
    ToolUndo,
    /// Localized string for "Redo".
    ToolRedo,
    /// Localized string for "Clear Board".
    ToolClearBoard,
    /// Localized string for "Previous Page".
    ToolPrevPage,
    /// Localized string for "Next Page".
    ToolNextPage,
    /// Localized string for "Hide from Capture".
    ToolHideFromCapture,
    /// Localized string for "Click-Through".
    ToolClickThrough,
    /// Localized string for "Hide to Tray (Shift+Click to Quit)".
    ToolHideOrQuit,
    /// Localized string for "Decrease Stroke Width".
    ToolDecreaseWidth,
    /// Localized string for "Increase Stroke Width".
    ToolIncreaseWidth,
    /// Localized string for "Cycle Stroke Width".
    ToolCycleWidth,
    /// Localized string for "Compact Mode".
    MenuCompactMode,
    /// Localized string for "Hide from Capture (OBS/Zoom)".
    MenuHideFromCaptureObs,
    /// Localized string for "Scale".
    MenuScale,
    /// Localized string for "Position".
    MenuPosition,
    /// Localized string for "Top Left".
    PosTopLeft,
    /// Localized string for "Top Center".
    PosTopCenter,
    /// Localized string for "Top Right".
    PosTopRight,
    /// Localized string for "Bottom Left".
    PosBottomLeft,
    /// Localized string for "Bottom Center".
    PosBottomCenter,
    /// Localized string for "Bottom Right".
    PosBottomRight,
    /// Localized string for "Theme".
    MenuTheme,
    /// Localized string for "System (Auto)".
    ThemeSystem,
    /// Localized string for "Dark (Obsidian)".
    ThemeDark,
    /// Localized string for "Light (Daylight)".
    ThemeLight,
    /// Localized string for "High Contrast (AAA)".
    ThemeHighContrast,
    /// Localized string for "Language".
    MenuLanguage,
    /// Localized string for "System (Auto)".
    LangSystem,
    /// Localized string for "English".
    LangEnglish,
    /// Localized string for "Español".
    LangSpanish,
    /// Localized string for "Monitor Target".
    MenuMonitorTarget,
    /// Localized string for "All Monitors (Virtual Desktop)".
    MonitorAll,
    /// Localized string for "Active Monitor (Follow Cursor)".
    MonitorActive,
    /// Localized string for "Monitor 1 (Primary)".
    MonitorSpecificPrimary,
    /// Localized string for "Monitor".
    MonitorSpecificNth,
    /// Localized string for "Performance Profile".
    MenuPerformanceProfile,
    /// Localized string for "Auto (Hardware-Adaptive)".
    ProfileAuto,
    /// Localized string for "Eco (Low Power)".
    ProfileEco,
    /// Localized string for "Balanced".
    ProfileBalanced,
    /// Localized string for "Performance".
    ProfilePerformance,
    /// Localized string for "Ultra (Max Cores + dGPU)".
    ProfileUltra,
    /// Localized string for "(Recommended)".
    ProfileRecommendedTag,
    /// Localized string for "Refresh Rate / FPS".
    MenuRefreshRate,
    /// Localized string for "Auto (Match Monitor Hz)".
    RefreshAuto,
    /// Localized string for "60 Hz (Power Saver)".
    Refresh60,
    /// Localized string for "120 Hz".
    Refresh120,
    /// Localized string for "144 Hz".
    Refresh144,
    /// Localized string for "240 Hz".
    Refresh240,
    /// Localized string for "360 Hz".
    Refresh360,
    /// Localized string for "Uncapped (Up to 1000 Hz)".
    RefreshUncapped,
    /// Localized string for "Reduce Motion".
    MenuReducedMotion,
    /// Localized string for "Orientation".
    MenuOrientation,
    /// Localized string for "Horizontal".
    OrientationHorizontal,
    /// Localized string for "Vertical".
    OrientationVertical,
    /// Localized string for "Auto-Hide While Drawing".
    MenuAutoHideDrawing,
    /// Localized string for "Cursor Brush Ring".
    MenuCursorRing,
    /// Localized string for "Click Ripples".
    MenuClickRipples,
    /// Localized string for "Action OSD Pill".
    MenuPresenterHud,
    /// Localized string for "Spotlight Lens".
    MenuSpotlight,
    /// Localized string for "Magnifier Loupe".
    MenuLoupe,
    /// Localized string for "Break Timer".
    MenuTimer,
    /// Localized string for "Break Timer (+1 min)".
    MenuTimerPlusMinute,
    /// Localized string for "Reset Break Timer".
    MenuTimerReset,
    /// Localized string for "Rainbow Ink".
    MenuRainbowInk,
    /// Localized string for "Start with OS".
    MenuAutostart,
    /// Localized string for "Reset Toolbar Defaults".
    MenuResetToolbarDefaults,
    /// Localized string for "Shape Fill (Background)".
    ToolToggleFill,
    /// Localized string for "Shape Border Style".
    ToolStrokeStyle,
    /// Localized string for "Settings & Shortcuts".
    ToolSettings,
    /// Localized string for "Save PNG Snapshot".
    ToolSavePng,
    /// Localized string for "Snapshot saved".
    OverlaySnapshotSaved,
    /// Localized string for "Toggle Overlay".
    MenuToggleOverlay,
    /// Localized string for "Toggle Click-Through".
    MenuToggleClickThrough,
    /// Localized string for "Freeze + Zoom".
    MenuFreezeZoom,
    /// Localized string for "Board Mode".
    MenuBoardMode,
    /// Localized string for "Shape Fill (Background)".
    MenuShapeFill,
    /// Localized string for "Shape Border Style".
    MenuStrokeStyle,
    /// Localized string for "Solid".
    StrokeStyleSolid,
    /// Localized string for "Dashed".
    StrokeStyleDashed,
    /// Localized string for "Dotted".
    StrokeStyleDotted,
    /// Localized string for "Settings & Shortcuts...".
    MenuSettingsShortcuts,
    /// Localized string for "Transparent Overlay".
    BoardTransparentOverlay,
    /// Localized string for "Whiteboard".
    BoardWhiteboard,
    /// Localized string for "Blackboard".
    BoardBlackboard,
    /// Localized string for "Screenshot to Clipboard".
    MenuScreenshotClipboard,
    /// Localized string for "Export PDF".
    MenuExportPdf,
    /// Localized string for "Clear Board".
    MenuClearBoard,
    /// Localized string for "Export Diagnostics (diag.zip)...".
    MenuExportDiagnostics,
    /// Localized string for "Quit CapInk".
    MenuQuitCapInk,
    /// Localized string for "Pen".
    GdiPen,
    /// Localized string for "Hi".
    GdiHighlighter,
    /// Localized string for "Ers".
    GdiEraser,
    /// Localized string for "Arr".
    GdiArrow,
    /// Localized string for "Rect".
    GdiRect,
    /// Localized string for "Elp".
    GdiEllipse,
    /// Localized string for "Lin".
    GdiLine,
    /// Localized string for "Txt".
    GdiText,
    /// Localized UI key `GdiStep`.
    GdiStep,
    /// Localized string for "Las".
    GdiLaser,
    /// Localized string for "Spt".
    GdiSpotlight,
    /// Localized string for "Red".
    GdiRedact,
    /// Localized string for "Lup".
    GdiLoupe,
    /// Localized string for "Tmr".
    GdiTimer,
    /// Localized string for "Brd".
    GdiBoardClear,
    /// Localized string for "Wht".
    GdiBoardWhite,
    /// Localized string for "Blk".
    GdiBoardBlack,
    /// Localized string for "Grd".
    GdiGrid,
    /// Localized string for "Frz".
    GdiFreeze,
    /// Localized UI key `GdiColor`.
    GdiColor,
    /// Localized string for "Undo".
    GdiUndo,
    /// Localized string for "Redo".
    GdiRedo,
    /// Localized string for "Clr".
    GdiClear,
    /// Localized string for "<Pg".
    GdiPrevPage,
    /// Localized string for "Pg>".
    GdiNextPage,
    /// Localized string for "Eye".
    GdiCapture,
    /// Localized string for "Clk".
    GdiClickThrough,
    /// Localized UI key `GdiClose`.
    GdiClose,
    /// Localized UI key `GdiGrip`.
    GdiGrip,
    /// Localized UI key `GdiExpand`.
    GdiExpand,
    /// Localized UI key `GdiCollapse`.
    GdiCollapse,
    /// Localized string for "-".
    GdiDecreaseWidth,
    /// Localized string for "+".
    GdiIncreaseWidth,
    /// Localized string for "W".
    GdiWidthCycle,
    /// Localized string for "Stroke Width".
    MenuStrokeWidth,
    /// Localized string for "XS (2 px)".
    MenuStrokeWidthXs,
    /// Localized string for "S (4 px)".
    MenuStrokeWidthS,
    /// Localized string for "M (8 px)".
    MenuStrokeWidthM,
    /// Localized string for "L (14 px)".
    MenuStrokeWidthL,
    /// Localized string for "XL (24 px)".
    MenuStrokeWidthXl,
    /// Localized string for "Width +".
    HudWidthIncreased,
    /// Localized string for "Width -".
    HudWidthDecreased,
    /// Localized string for "Width Preset".
    HudWidthCycled,
    /// Localized string for "Click".
    KeyCastClick,
    /// Localized string for "Right Click".
    KeyCastRightClick,
    /// Localized string for "Middle Click".
    KeyCastMiddleClick,
    /// Localized string for "Wheel ↑".
    KeyCastWheelUp,
    /// Localized string for "Wheel ↓".
    KeyCastWheelDown,
    /// Localized string for "Slate".
    BoardColorSlate,
    /// Localized string for "Navy".
    BoardColorNavy,
    /// Localized string for "Forest".
    BoardColorForest,
    /// Localized string for "Studio".
    BoardColorStudio,
    /// Localized string for "Paper".
    BoardColorPaper,
    /// Localized UI key `KeyCastScopeNote`.
    KeyCastScopeNote,
    /// Localized string for "Export failed".
    HudExportFailed,
    /// Localized string for "Diagnostics exported".
    HudDiagnosticsExported,
    /// Localized string for "Screenshot copied to clipboard".
    HudClipboardCopied,
    /// Localized string for "Settings not saved".
    HudSettingsSaveFailed,
    /// Localized string for "Autostart not updated".
    HudAutostartFailed,
    /// Localized string for "OSS · Manual Updates".
    AccountBadgeOssManual,
    /// Localized string for "Pro · Continuous Auto-Updates".
    AccountBadgeProAuto,
    /// Localized string for "Pro · Offline Grace".
    AccountBadgeProGrace,
    /// Localized string for "License · Re-verification Needed".
    AccountBadgeInvalid,
    /// Localized UI key `AdvisoryOnBattery`.
    AdvisoryOnBattery,
    /// Localized UI key `AdvisoryLowRam`.
    AdvisoryLowRam,
    /// Localized UI key `AdvisorySoftwareGpuOnly`.
    AdvisorySoftwareGpuOnly,
    /// Localized UI key `AdvisoryIntegratedGpuForUltra`.
    AdvisoryIntegratedGpuForUltra,
    /// Localized UI key `AdvisoryLowCoreCount`.
    AdvisoryLowCoreCount,
    /// Localized string for "Fill".
    GdiFill,
    /// Localized string for "Dash".
    GdiStrokeStyle,
    /// Localized UI key `GdiSettings`.
    GdiSettings,
    /// Localized string for "CapInk - Settings & Shortcuts".
    SettingsTitle,
    /// Localized string for "General, Canvas & Shapes".
    SettingsSectionGeneral,
    /// Localized string for "Keyboard Shortcuts (Global Hotkeys)".
    SettingsSectionShortcuts,
    /// Localized string for "Fill shapes with background color".
    SettingsShapeFillLabel,
    /// Localized string for "Shape border:".
    SettingsStrokeStyleLabel,
    /// Localized string for "Keyboard layout:".
    SettingsLayoutLabel,
    /// Localized string for "US ANSI (Default)".
    SettingsLayoutUs,
    /// Localized string for "LATAM Spanish (AltGr-Safe)".
    SettingsLayoutLatam,
    /// Localized string for "Enable global shortcuts".
    SettingsGlobalHotkeys,
    /// Localized UI key `SettingsCapturePrompt`.
    SettingsCapturePrompt,
    /// Localized string for "Change Shortcut...".
    SettingsCaptureBtn,
    /// Localized string for "Reset Selected".
    SettingsResetActionBtn,
    /// Localized string for "Reset All Shortcuts".
    SettingsResetAllShortcutsBtn,
    /// Localized string for "Reset Toolbar Icons".
    SettingsResetToolbarBtn,
    /// Localized string for "Apply & Save".
    SettingsApplySaveBtn,
    /// Localized string for "Close".
    SettingsCloseBtn,
    /// Question asked before quitting while some annotation is in no exported file.
    QuitUnexportedPrompt,
    /// Settings button that activates the license token in the clipboard.
    SettingsActivateLicenseBtn,
    /// Status when the pasted license token could not be activated.
    SettingsActivateFailed,
    /// Localized string for "Settings and shortcuts saved.".
    SettingsSavedOk,
    /// Localized UI key `SettingsErrApplyNotifyFailed`.
    SettingsErrApplyNotifyFailed,
    /// Localized string for "Shortcut already used by another action:".
    SettingsErrDuplicate,
    /// Localized UI key `SettingsErrAltGr`.
    SettingsErrAltGr,
    /// Localized UI key `SettingsErrInvalidKey`.
    SettingsErrInvalidKey,
    /// Localized string for "New Board Page".
    ActionNewPage,
    /// Localized string for "Fading Ink".
    ActionToggleFadingInk,
    /// Localized string for "User Manual (PDF)".
    MenuOpenUserManual,
    /// Localized string for "Text Style".
    MenuTextStyle,
    /// Localized string for "Text Font".
    MenuTextFont,
    /// Localized string for "Text Size".
    MenuTextSize,
    /// Localized string for "Bold Text (Ctrl+B)".
    MenuTextBold,
    /// Localized string for "Italic Text (Ctrl+I)".
    MenuTextItalic,
    /// Localized string for "Text Backdrop Card".
    MenuTextBackdrop,
    /// Localized string for "Text font:".
    SettingsTextFontLabel,
    /// Localized string for "Text size:".
    SettingsTextSizeLabel,
    /// Localized string for "Show contrast card behind text".
    SettingsTextBackdropLabel,
    /// Localized string for "Bold text".
    SettingsTextBoldLabel,
    /// Localized string for "Italic text".
    SettingsTextItalicLabel,
    /// Localized string for "Cycle Text Font".
    ActionCycleTextFont,
    /// Localized string for "Toggle Text Backdrop".
    ActionToggleTextBackdrop,
    /// Localized string for "Text Font Changed".
    HudTextFontUpdated,
    /// Localized string for "Text Backdrop: On".
    HudTextBackdropOn,
    /// Localized string for "Text Backdrop: Off".
    HudTextBackdropOff,
    /// Localized string for "Text Bold: On".
    HudTextBoldOn,
    /// Localized string for "Text Bold: Off".
    HudTextBoldOff,
    /// Localized string for "Text Italic: On".
    HudTextItalicOn,
    /// Localized string for "Text Italic: Off".
    HudTextItalicOff,
    /// Localized string for "Cursor Highlight Halo".
    MenuCursorHalo,
    /// Localized string for "Show Persistent Halo".
    MenuCursorHaloToggle,
    /// Localized string for "Color: Amber Spotlight".
    MenuHaloColorAmber,
    /// Localized string for "Color: Cobalt Blue".
    MenuHaloColorBlue,
    /// Localized string for "Color: Magenta".
    MenuHaloColorPink,
    /// Localized string for "Color: Emerald".
    MenuHaloColorGreen,
    /// Localized string for "Size: S (20 px)".
    MenuHaloSizeSmall,
    /// Localized string for "Size: M (28 px)".
    MenuHaloSizeMedium,
    /// Localized string for "Size: L (40 px)".
    MenuHaloSizeLarge,
    /// Localized string for "Floating Camera (FaceScreen)".
    MenuCameraBubble,
    /// Localized string for "Show Floating Camera".
    MenuCameraToggle,
    /// Localized string for "Shape: Circle".
    MenuCameraShapeCircle,
    /// Localized string for "Shape: Rounded Square".
    MenuCameraShapeSquare,
    /// Localized string for "Shape: Widescreen 16:9".
    MenuCameraShapeWide,
    /// Localized string for "Mirror Horizontally".
    MenuCameraMirror,
    /// Localized string for "Accent Ring Border".
    MenuCameraBorder,
    /// Localized string for "Camera Size: S (160 px)".
    MenuCameraSizeSmall,
    /// Localized string for "Camera Size: M (220 px)".
    MenuCameraSizeMedium,
    /// Localized string for "Camera Size: L (300 px)".
    MenuCameraSizeLarge,
    /// Localized string for "Camera Size: XL (380 px)".
    MenuCameraSizeXl,
    /// Localized string for "Reset Corner Position".
    MenuCameraCorner,
    /// Localized string for "No Webcam Detected (Avatar)".
    MenuCameraNoDevice,
    /// Localized string for "KeyCast HUD (KeyScreen)".
    MenuKeyCastHud,
    /// Localized string for "Show KeyCast HUD".
    MenuKeyCastToggle,
    /// Localized string for "Show Mouse Click Pills".
    MenuKeyCastMouseClicks,
    /// Localized string for "Visual Format".
    MenuKeyCastFormat,
    /// Localized string for "Position".
    MenuKeyCastPosition,
    /// Localized string for "Size".
    MenuKeyCastSize,
    /// Localized string for "Display Duration".
    MenuKeyCastDuration,
    /// Localized string for "Show Action Labels".
    MenuKeyCastActionLabel,
    /// Localized UI key `MenuKeyCastCompactSymbols`.
    MenuKeyCastCompactSymbols,
    /// Localized string for "Keycap 3D".
    KeyCastStyleKeycap3D,
    /// Localized string for "Glass Pill".
    KeyCastStyleGlassPill,
    /// Localized string for "Light Card".
    KeyCastStyleLightCard,
    /// Localized string for "Chat Bubble".
    KeyCastStyleChatBubble,
    /// Localized string for "Minimal Tape".
    KeyCastStyleMinimalTape,
    /// Localized string for "High Contrast".
    KeyCastStyleHighContrast,
    /// Localized string for "Small (85%)".
    KeyCastSizeSmall,
    /// Localized string for "Medium (100%)".
    KeyCastSizeMedium,
    /// Localized string for "Large (125%)".
    KeyCastSizeLarge,
    /// Localized string for "Extra Large (145%)".
    KeyCastSizeXl,
    /// Localized string for "Position: Bottom Center".
    KeyCastPosBottomCenter,
    /// Localized string for "Position: Bottom Left".
    KeyCastPosBottomLeft,
    /// Localized string for "Position: Bottom Right".
    KeyCastPosBottomRight,
    /// Localized string for "Position: Top Center".
    KeyCastPosTopCenter,
    /// Localized string for "Position: Top Left".
    KeyCastPosTopLeft,
    /// Localized string for "Position: Top Right".
    KeyCastPosTopRight,
    /// Localized string for "KeyCast Studio (KeyScreen)".
    SettingsSectionKeyCast,
    /// Localized string for "Format:".
    SettingsKeyCastStyleLabel,
    /// Localized string for "Position:".
    SettingsKeyCastPosLabel,
    /// Localized string for "Size:".
    SettingsKeyCastSizeLabel,
    /// Localized string for "Duration:".
    SettingsKeyCastDurationLabel,
    /// Localized string for "Show action labels".
    SettingsKeyCastLabelsChk,
    /// Localized string for "Symbols \u{2303} \u{21E7} \u{2325}".
    SettingsKeyCastSymbolsChk,
    /// Localized string for "Mouse clicks & wheel".
    SettingsKeyCastMouseChk,
    /// Localized string for "Persistent cursor halo".
    SettingsCursorHaloLabel,
    /// Localized string for "KeyCast keycap HUD (KeyScreen)".
    SettingsKeyCastLabel,
    /// Localized string for "Mirror camera".
    SettingsCameraMirrorLabel,
    /// Localized string for "Cursor Highlight Halo".
    ActionToggleCursorHighlight,
    /// Localized string for "Floating Camera Bubble".
    ActionToggleCameraBubble,
    /// Localized string for "KeyCast HUD".
    ActionToggleKeyCastHud,
    /// Localized string for "Cursor Halo: On".
    HudCursorHaloOn,
    /// Localized string for "Cursor Halo: Off".
    HudCursorHaloOff,
    /// Localized string for "Floating Camera: On".
    HudCameraOn,
    /// Localized string for "Floating Camera: Off".
    HudCameraOff,
    /// Localized string for "KeyCast HUD: On".
    HudKeyCastOn,
    /// Localized string for "KeyCast HUD: Off".
    HudKeyCastOff,
    // Toolbar + Presentify + FaceScreen + KeyScreen additions
    /// Localized string for "Floating Camera (FaceScreen)".
    ToolFloatingCamera,
    /// Localized string for "Cursor Highlight Halo".
    ToolCursorHalo,
    /// Localized UI key `GdiCamera`.
    GdiCamera,
    /// Localized string for "Rbw".
    GdiRainbow,
    /// Localized string for "Hlo".
    GdiCursorHalo,
    /// Localized string for "Custom Color Board".
    BoardCustomColor,
    /// Localized string for "Canvas Grid".
    MenuGridStyle,
    /// Localized string for "Blank".
    GridBlank,
    /// Localized string for "Dotted".
    GridDots,
    /// Localized string for "Ruled".
    GridRuled,
    /// Localized string for "Grid".
    GridSquare,
    /// Localized string for "Auto-Erase / Vaporize (Presentify)".
    MenuFadingInk,
    /// Localized string for "Auto-Erase Strokes & Shapes".
    MenuFadingToggle,
    /// Localized string for "Vaporize Duration".
    MenuFadingDuration,
    /// Localized string for "Auto-Save Sessions on Clear/Hide".
    MenuAutoSaveSessions,
    /// Localized string for "Spotlight Follows Cursor".
    MenuSpotlightFollow,
    /// Localized string for "Spotlight Dimming".
    MenuSpotlightDim,
    /// Localized string for "Shape: Circle".
    MenuHaloShapeCircle,
    /// Localized string for "Shape: Squircle".
    MenuHaloShapeSquircle,
    /// Localized string for "Border: Solid".
    MenuHaloStyleSolid,
    /// Localized string for "Border: Dashed".
    MenuHaloStyleDashed,
    /// Localized string for "Shape: Squircle".
    MenuCameraShapeSquircle,
    /// Localized string for "Shape: Portrait Oval".
    MenuCameraShapeOval,
    /// Localized string for "Shape: Portrait 3:4".
    MenuCameraShapePortrait,
    /// Localized string for "Cycle Screen Corner".
    MenuCameraCycleCorner,
    /// Localized string for "Camera Zoom (1.0x-3.0x)".
    MenuCameraZoom,
    /// Localized string for "Color Look / Filter".
    MenuCameraFilter,
    /// Localized string for "Natural (Off)".
    CameraFilterNone,
    /// Localized string for "Warm".
    CameraFilterWarm,
    /// Localized string for "Cool".
    CameraFilterCool,
    /// Localized string for "Studio Contrast".
    CameraFilterStudio,
    /// Localized string for "Black & White".
    CameraFilterBw,
    /// Localized string for "Virtual Ring Light".
    MenuCameraRingLight,
    /// Localized string for "Off".
    CameraRingOff,
    /// Localized string for "Daylight White".
    CameraRingDaylight,
    /// Localized string for "Warm Studio".
    CameraRingWarm,
    /// Localized string for "Soft Ice Glow".
    CameraRingSoft,
    /// Localized string for "Soft Drop Shadow".
    MenuCameraShadow,
    /// Localized string for "Show Name Tag".
    MenuCameraLabel,
    /// Localized string for "Hide from Screen Capture (OBS)".
    MenuCameraExcludeCapture,
    /// Localized string for "Camera Opacity".
    MenuCameraOpacity,
    /// Localized string for "Opacity".
    MenuKeyCastOpacity,
    /// Localized string for "Visible Rows".
    MenuKeyCastMaxVisible,
    /// Localized string for "Floating Camera Studio (FaceScreen)".
    SettingsSectionCamera,
    /// Localized string for "Auto-erase annotations".
    SettingsAutoEraseChk,
    /// Localized string for "Vaporize after:".
    SettingsAutoEraseDurLabel,
    /// Localized string for "Rainbow ink".
    SettingsRainbowChk,
    /// Localized string for "Auto-save PNG".
    SettingsAutoSaveChk,
    /// Localized string for "Canvas grid:".
    SettingsGridStyleLabel,
    /// Localized string for "Halo shape:".
    SettingsHaloShapeLabel,
    /// Localized string for "Dashed".
    SettingsHaloDashedChk,
    /// Localized string for "Halo color:".
    SettingsHaloColorLabel,
    /// Localized string for "Shape:".
    SettingsCameraShapeLabel,
    /// Localized string for "Zoom:".
    SettingsCameraZoomLabel,
    /// Localized string for "Filter:".
    SettingsCameraFilterLabel,
    /// Localized string for "Ring Light:".
    SettingsCameraRingLabel,
    /// Localized string for "Border".
    SettingsCameraBorderChk,
    /// Localized string for "Shadow".
    SettingsCameraShadowChk,
    /// Localized string for "Name tag:".
    SettingsCameraLabelChk,
    /// Localized string for "Webcam:".
    SettingsCameraDeviceLabel,
    /// Localized string for "Opacity:".
    SettingsCameraOpacityLabel,
    /// Localized string for "Size:".
    SettingsCameraSizeLabel,
    /// Localized string for "S (160 px)".
    SettingsCameraSizeSmall,
    /// Localized string for "M (220 px)".
    SettingsCameraSizeMedium,
    /// Localized string for "L (300 px)".
    SettingsCameraSizeLarge,
    /// Localized string for "XL (380 px)".
    SettingsCameraSizeXl,
    /// Localized string for "Opacity:".
    SettingsKeyCastOpacityLabel,
    /// Localized string for "Rows:".
    SettingsKeyCastMaxLabel,
    /// Localized string for "Auto-Erase: On".
    HudFadingInkOn,
    /// Localized string for "Auto-Erase: Off".
    HudFadingInkOff,
    /// Localized string for "CapInk ready · Ctrl+Shift+D toggle".
    HudReadyStartup,
    /// Localized UI key `HudHotkeyConflict`.
    HudHotkeyConflict,
    /// Localized string for "Drawing & Canvas".
    MenuGroupDrawingCanvas,
    /// Localized string for "Presenter Studio".
    MenuGroupPresenterStudio,
    /// Localized string for "Export & Save".
    MenuGroupExportSave,
    /// Localized string for "Appearance & System".
    MenuGroupAppearanceSystem,
    /// Localized string for "Frame Shape".
    MenuCameraFrameShape,
    /// Localized string for "Bubble Size".
    MenuCameraSize,
    /// Localized string for "Camera Device".
    MenuCameraDevice,
}

impl UiKey {
    /// Slice containing every defined [`UiKey`] variant in catalog order.
    pub const ALL: &'static [UiKey] = &[
        Self::WindowOverlayTitle,
        Self::WindowToolbarTitle,
        Self::WindowTooltipTitle,
        Self::TrayAppTooltip,
        Self::ToolbarGripTooltip,
        Self::ToolbarExpandTooltip,
        Self::ToolbarCollapseTooltip,
        Self::ToolPen,
        Self::ToolHighlighter,
        Self::ToolEraser,
        Self::ToolEraserArea,
        Self::ToolArrow,
        Self::ToolRectangle,
        Self::ToolEllipse,
        Self::ToolLine,
        Self::ToolTextBlock,
        Self::ToolStepBadge,
        Self::ToolLaserPointer,
        Self::ToolSpotlight,
        Self::ToolRedact,
        Self::ToolLoupe,
        Self::ToolTimer,
        Self::ToolRainbowInk,
        Self::ToolBoardMode,
        Self::ToolCycleGrid,
        Self::ToolFreezeZoom,
        Self::ToolCycleColor,
        Self::ToolUndo,
        Self::ToolRedo,
        Self::ToolClearBoard,
        Self::ToolPrevPage,
        Self::ToolNextPage,
        Self::ToolHideFromCapture,
        Self::ToolClickThrough,
        Self::ToolHideOrQuit,
        Self::MenuCompactMode,
        Self::MenuHideFromCaptureObs,
        Self::MenuScale,
        Self::MenuPosition,
        Self::PosTopLeft,
        Self::PosTopCenter,
        Self::PosTopRight,
        Self::PosBottomLeft,
        Self::PosBottomCenter,
        Self::PosBottomRight,
        Self::MenuTheme,
        Self::ThemeSystem,
        Self::ThemeDark,
        Self::ThemeLight,
        Self::ThemeHighContrast,
        Self::MenuLanguage,
        Self::LangSystem,
        Self::LangEnglish,
        Self::LangSpanish,
        Self::MenuMonitorTarget,
        Self::MonitorAll,
        Self::MonitorActive,
        Self::MonitorSpecificPrimary,
        Self::MonitorSpecificNth,
        Self::MenuPerformanceProfile,
        Self::ProfileAuto,
        Self::ProfileEco,
        Self::ProfileBalanced,
        Self::ProfilePerformance,
        Self::ProfileUltra,
        Self::ProfileRecommendedTag,
        Self::MenuRefreshRate,
        Self::RefreshAuto,
        Self::Refresh60,
        Self::Refresh120,
        Self::Refresh144,
        Self::Refresh240,
        Self::Refresh360,
        Self::RefreshUncapped,
        Self::MenuReducedMotion,
        Self::MenuOrientation,
        Self::OrientationHorizontal,
        Self::OrientationVertical,
        Self::MenuAutoHideDrawing,
        Self::MenuCursorRing,
        Self::MenuClickRipples,
        Self::MenuPresenterHud,
        Self::MenuSpotlight,
        Self::MenuLoupe,
        Self::MenuTimer,
        Self::MenuTimerPlusMinute,
        Self::MenuTimerReset,
        Self::MenuRainbowInk,
        Self::MenuAutostart,
        Self::MenuResetToolbarDefaults,
        Self::ToolToggleFill,
        Self::ToolStrokeStyle,
        Self::ToolSettings,
        Self::ToolSavePng,
        Self::OverlaySnapshotSaved,
        Self::MenuToggleOverlay,
        Self::MenuToggleClickThrough,
        Self::MenuFreezeZoom,
        Self::MenuBoardMode,
        Self::MenuShapeFill,
        Self::MenuStrokeStyle,
        Self::StrokeStyleSolid,
        Self::StrokeStyleDashed,
        Self::StrokeStyleDotted,
        Self::MenuSettingsShortcuts,
        Self::BoardTransparentOverlay,
        Self::BoardWhiteboard,
        Self::BoardBlackboard,
        Self::MenuScreenshotClipboard,
        Self::MenuExportPdf,
        Self::MenuClearBoard,
        Self::MenuExportDiagnostics,
        Self::MenuQuitCapInk,
        Self::GdiPen,
        Self::GdiHighlighter,
        Self::GdiEraser,
        Self::GdiArrow,
        Self::GdiRect,
        Self::GdiEllipse,
        Self::GdiLine,
        Self::GdiText,
        Self::GdiStep,
        Self::GdiLaser,
        Self::GdiSpotlight,
        Self::GdiRedact,
        Self::GdiLoupe,
        Self::GdiTimer,
        Self::GdiBoardClear,
        Self::GdiBoardWhite,
        Self::GdiBoardBlack,
        Self::GdiGrid,
        Self::GdiFreeze,
        Self::GdiColor,
        Self::GdiUndo,
        Self::GdiRedo,
        Self::GdiClear,
        Self::GdiPrevPage,
        Self::GdiNextPage,
        Self::GdiCapture,
        Self::GdiClickThrough,
        Self::GdiClose,
        Self::GdiGrip,
        Self::GdiExpand,
        Self::GdiCollapse,
        Self::ToolDecreaseWidth,
        Self::ToolIncreaseWidth,
        Self::ToolCycleWidth,
        Self::GdiDecreaseWidth,
        Self::GdiIncreaseWidth,
        Self::GdiWidthCycle,
        Self::MenuStrokeWidth,
        Self::MenuStrokeWidthXs,
        Self::MenuStrokeWidthS,
        Self::MenuStrokeWidthM,
        Self::MenuStrokeWidthL,
        Self::MenuStrokeWidthXl,
        Self::HudWidthIncreased,
        Self::HudWidthDecreased,
        Self::HudWidthCycled,
        Self::KeyCastClick,
        Self::KeyCastRightClick,
        Self::KeyCastMiddleClick,
        Self::KeyCastWheelUp,
        Self::KeyCastWheelDown,
        Self::BoardColorSlate,
        Self::BoardColorNavy,
        Self::BoardColorForest,
        Self::BoardColorStudio,
        Self::BoardColorPaper,
        Self::KeyCastScopeNote,
        Self::HudExportFailed,
        Self::HudDiagnosticsExported,
        Self::HudClipboardCopied,
        Self::HudSettingsSaveFailed,
        Self::HudAutostartFailed,
        Self::AccountBadgeOssManual,
        Self::AccountBadgeProAuto,
        Self::AccountBadgeProGrace,
        Self::AccountBadgeInvalid,
        Self::AdvisoryOnBattery,
        Self::AdvisoryLowRam,
        Self::AdvisorySoftwareGpuOnly,
        Self::AdvisoryIntegratedGpuForUltra,
        Self::AdvisoryLowCoreCount,
        Self::GdiFill,
        Self::GdiStrokeStyle,
        Self::GdiSettings,
        Self::SettingsTitle,
        Self::SettingsSectionGeneral,
        Self::SettingsSectionShortcuts,
        Self::SettingsShapeFillLabel,
        Self::SettingsStrokeStyleLabel,
        Self::SettingsLayoutLabel,
        Self::SettingsLayoutUs,
        Self::SettingsLayoutLatam,
        Self::SettingsGlobalHotkeys,
        Self::SettingsCapturePrompt,
        Self::SettingsCaptureBtn,
        Self::SettingsResetActionBtn,
        Self::SettingsResetAllShortcutsBtn,
        Self::SettingsResetToolbarBtn,
        Self::SettingsApplySaveBtn,
        Self::SettingsCloseBtn,
        Self::QuitUnexportedPrompt,
        Self::SettingsActivateLicenseBtn,
        Self::SettingsActivateFailed,
        Self::SettingsSavedOk,
        Self::SettingsErrApplyNotifyFailed,
        Self::SettingsErrDuplicate,
        Self::SettingsErrAltGr,
        Self::SettingsErrInvalidKey,
        Self::ActionNewPage,
        Self::ActionToggleFadingInk,
        Self::MenuOpenUserManual,
        Self::MenuTextStyle,
        Self::MenuTextFont,
        Self::MenuTextSize,
        Self::MenuTextBold,
        Self::MenuTextItalic,
        Self::MenuTextBackdrop,
        Self::SettingsTextFontLabel,
        Self::SettingsTextSizeLabel,
        Self::SettingsTextBackdropLabel,
        Self::SettingsTextBoldLabel,
        Self::SettingsTextItalicLabel,
        Self::ActionCycleTextFont,
        Self::ActionToggleTextBackdrop,
        Self::HudTextFontUpdated,
        Self::HudTextBackdropOn,
        Self::HudTextBackdropOff,
        Self::HudTextBoldOn,
        Self::HudTextBoldOff,
        Self::HudTextItalicOn,
        Self::HudTextItalicOff,
        Self::MenuCursorHalo,
        Self::MenuCursorHaloToggle,
        Self::MenuHaloColorAmber,
        Self::MenuHaloColorBlue,
        Self::MenuHaloColorPink,
        Self::MenuHaloColorGreen,
        Self::MenuHaloSizeSmall,
        Self::MenuHaloSizeMedium,
        Self::MenuHaloSizeLarge,
        Self::MenuCameraBubble,
        Self::MenuCameraToggle,
        Self::MenuCameraShapeCircle,
        Self::MenuCameraShapeSquare,
        Self::MenuCameraShapeWide,
        Self::MenuCameraMirror,
        Self::MenuCameraBorder,
        Self::MenuCameraSizeSmall,
        Self::MenuCameraSizeMedium,
        Self::MenuCameraSizeLarge,
        Self::MenuCameraSizeXl,
        Self::MenuCameraCorner,
        Self::MenuCameraNoDevice,
        Self::MenuKeyCastHud,
        Self::MenuKeyCastToggle,
        Self::MenuKeyCastMouseClicks,
        Self::MenuKeyCastFormat,
        Self::MenuKeyCastPosition,
        Self::MenuKeyCastSize,
        Self::MenuKeyCastDuration,
        Self::MenuKeyCastActionLabel,
        Self::MenuKeyCastCompactSymbols,
        Self::KeyCastStyleKeycap3D,
        Self::KeyCastStyleGlassPill,
        Self::KeyCastStyleLightCard,
        Self::KeyCastStyleChatBubble,
        Self::KeyCastStyleMinimalTape,
        Self::KeyCastStyleHighContrast,
        Self::KeyCastSizeSmall,
        Self::KeyCastSizeMedium,
        Self::KeyCastSizeLarge,
        Self::KeyCastSizeXl,
        Self::KeyCastPosBottomCenter,
        Self::KeyCastPosBottomLeft,
        Self::KeyCastPosBottomRight,
        Self::KeyCastPosTopCenter,
        Self::KeyCastPosTopLeft,
        Self::KeyCastPosTopRight,
        Self::SettingsSectionKeyCast,
        Self::SettingsKeyCastStyleLabel,
        Self::SettingsKeyCastPosLabel,
        Self::SettingsKeyCastSizeLabel,
        Self::SettingsKeyCastDurationLabel,
        Self::SettingsKeyCastLabelsChk,
        Self::SettingsKeyCastSymbolsChk,
        Self::SettingsKeyCastMouseChk,
        Self::SettingsCursorHaloLabel,
        Self::SettingsKeyCastLabel,
        Self::SettingsCameraMirrorLabel,
        Self::ActionToggleCursorHighlight,
        Self::ActionToggleCameraBubble,
        Self::ActionToggleKeyCastHud,
        Self::HudCursorHaloOn,
        Self::HudCursorHaloOff,
        Self::HudCameraOn,
        Self::HudCameraOff,
        Self::HudKeyCastOn,
        Self::HudKeyCastOff,
        Self::ToolFloatingCamera,
        Self::ToolCursorHalo,
        Self::GdiCamera,
        Self::GdiRainbow,
        Self::GdiCursorHalo,
        Self::BoardCustomColor,
        Self::MenuGridStyle,
        Self::GridBlank,
        Self::GridDots,
        Self::GridRuled,
        Self::GridSquare,
        Self::MenuFadingInk,
        Self::MenuFadingToggle,
        Self::MenuFadingDuration,
        Self::MenuAutoSaveSessions,
        Self::MenuSpotlightFollow,
        Self::MenuSpotlightDim,
        Self::MenuHaloShapeCircle,
        Self::MenuHaloShapeSquircle,
        Self::MenuHaloStyleSolid,
        Self::MenuHaloStyleDashed,
        Self::MenuCameraShapeSquircle,
        Self::MenuCameraShapeOval,
        Self::MenuCameraShapePortrait,
        Self::MenuCameraCycleCorner,
        Self::MenuCameraZoom,
        Self::MenuCameraFilter,
        Self::CameraFilterNone,
        Self::CameraFilterWarm,
        Self::CameraFilterCool,
        Self::CameraFilterStudio,
        Self::CameraFilterBw,
        Self::MenuCameraRingLight,
        Self::CameraRingOff,
        Self::CameraRingDaylight,
        Self::CameraRingWarm,
        Self::CameraRingSoft,
        Self::MenuCameraShadow,
        Self::MenuCameraLabel,
        Self::MenuCameraExcludeCapture,
        Self::MenuCameraOpacity,
        Self::MenuKeyCastOpacity,
        Self::MenuKeyCastMaxVisible,
        Self::SettingsSectionCamera,
        Self::SettingsAutoEraseChk,
        Self::SettingsAutoEraseDurLabel,
        Self::SettingsRainbowChk,
        Self::SettingsAutoSaveChk,
        Self::SettingsGridStyleLabel,
        Self::SettingsHaloShapeLabel,
        Self::SettingsHaloDashedChk,
        Self::SettingsHaloColorLabel,
        Self::SettingsCameraShapeLabel,
        Self::SettingsCameraZoomLabel,
        Self::SettingsCameraFilterLabel,
        Self::SettingsCameraRingLabel,
        Self::SettingsCameraBorderChk,
        Self::SettingsCameraShadowChk,
        Self::SettingsCameraLabelChk,
        Self::SettingsCameraDeviceLabel,
        Self::SettingsCameraOpacityLabel,
        Self::SettingsCameraSizeLabel,
        Self::SettingsCameraSizeSmall,
        Self::SettingsCameraSizeMedium,
        Self::SettingsCameraSizeLarge,
        Self::SettingsCameraSizeXl,
        Self::SettingsKeyCastOpacityLabel,
        Self::SettingsKeyCastMaxLabel,
        Self::HudFadingInkOn,
        Self::HudFadingInkOff,
        Self::HudReadyStartup,
        Self::HudHotkeyConflict,
        Self::MenuGroupDrawingCanvas,
        Self::MenuGroupPresenterStudio,
        Self::MenuGroupExportSave,
        Self::MenuGroupAppearanceSystem,
        Self::MenuCameraFrameShape,
        Self::MenuCameraSize,
        Self::MenuCameraDevice,
    ];
}

/// Returns the localized UI string for `key` under `locale` (zero allocations).
pub const fn tr(locale: Locale, key: UiKey) -> &'static str {
    match (locale, key) {
        // Window titles & tray app tip
        (Locale::En, UiKey::WindowOverlayTitle) => "CapInk Overlay",
        (Locale::Es, UiKey::WindowOverlayTitle) => "Lienzo CapInk",
        (Locale::En, UiKey::WindowToolbarTitle) => "CapInk Toolbar",
        (Locale::Es, UiKey::WindowToolbarTitle) => "Barra de CapInk",
        (Locale::En, UiKey::WindowTooltipTitle) => "CapInk Tooltip",
        (Locale::Es, UiKey::WindowTooltipTitle) => "Sugerencia CapInk",
        (Locale::En, UiKey::TrayAppTooltip) => "CapInk - Screen Annotation",
        (Locale::Es, UiKey::TrayAppTooltip) => "CapInk - Anotación en Pantalla",

        // Toolbar tooltips
        (Locale::En, UiKey::ToolbarGripTooltip) => "Move Toolbar (Drag)",
        (Locale::Es, UiKey::ToolbarGripTooltip) => "Mover Barra (Arrastrar)",
        (Locale::En, UiKey::ToolbarExpandTooltip) => "Expand Toolbar",
        (Locale::Es, UiKey::ToolbarExpandTooltip) => "Expandir Barra",
        (Locale::En, UiKey::ToolbarCollapseTooltip) => "Collapse Toolbar",
        (Locale::Es, UiKey::ToolbarCollapseTooltip) => "Contraer Barra",
        (Locale::En, UiKey::ToolPen) => "Pen - Draw",
        (Locale::Es, UiKey::ToolPen) => "Pluma - Dibujar",
        (Locale::En, UiKey::ToolHighlighter) => "Highlighter",
        (Locale::Es, UiKey::ToolHighlighter) => "Resaltador",
        (Locale::En, UiKey::ToolEraser) => "Eraser",
        (Locale::Es, UiKey::ToolEraser) => "Borrador",
        (Locale::En, UiKey::ToolEraserArea) => "Area Eraser",
        (Locale::Es, UiKey::ToolEraserArea) => "Borrador de área",
        (Locale::En, UiKey::ToolArrow) => "Arrow",
        (Locale::Es, UiKey::ToolArrow) => "Flecha",
        (Locale::En, UiKey::ToolRectangle) => "Rectangle",
        (Locale::Es, UiKey::ToolRectangle) => "Rectángulo",
        (Locale::En, UiKey::ToolEllipse) => "Ellipse",
        (Locale::Es, UiKey::ToolEllipse) => "Elipse",
        (Locale::En, UiKey::ToolLine) => "Line",
        (Locale::Es, UiKey::ToolLine) => "Línea",
        (Locale::En, UiKey::ToolTextBlock) => "Text Block",
        (Locale::Es, UiKey::ToolTextBlock) => "Bloque de Texto",
        (Locale::En, UiKey::ToolStepBadge) => "Step Badge",
        (Locale::Es, UiKey::ToolStepBadge) => "Insignia de Paso",
        (Locale::En, UiKey::ToolLaserPointer) => "Laser Pointer",
        (Locale::Es, UiKey::ToolLaserPointer) => "Puntero Láser",
        (Locale::En, UiKey::ToolSpotlight) => "Spotlight",
        (Locale::Es, UiKey::ToolSpotlight) => "Foco",
        (Locale::En, UiKey::ToolRedact) => "Privacy Redact / Mosaic",
        (Locale::Es, UiKey::ToolRedact) => "Censura / Mosaico",
        (Locale::En, UiKey::ToolLoupe) => "Magnifier Loupe",
        (Locale::Es, UiKey::ToolLoupe) => "Lupa de Aumento",
        (Locale::En, UiKey::ToolTimer) => "Break Timer",
        (Locale::Es, UiKey::ToolTimer) => "Temporizador",
        (Locale::En, UiKey::ToolRainbowInk) => "Rainbow Ink",
        (Locale::Es, UiKey::ToolRainbowInk) => "Tinta Arcoíris",
        (Locale::En, UiKey::ToolBoardMode) => "Board Mode (White / Black / Clear)",
        (Locale::Es, UiKey::ToolBoardMode) => "Modo Pizarra (Blanca / Negra / Transparente)",
        (Locale::En, UiKey::ToolCycleGrid) => "Cycle Canvas Grid",
        (Locale::Es, UiKey::ToolCycleGrid) => "Cambiar Cuadrícula",
        (Locale::En, UiKey::ToolFreezeZoom) => "Freeze + Zoom",
        (Locale::Es, UiKey::ToolFreezeZoom) => "Congelar + Zoom",
        (Locale::En, UiKey::ToolCycleColor) => "Cycle Color",
        (Locale::Es, UiKey::ToolCycleColor) => "Cambiar Color",
        (Locale::En, UiKey::ToolUndo) => "Undo",
        (Locale::Es, UiKey::ToolUndo) => "Deshacer",
        (Locale::En, UiKey::ToolRedo) => "Redo",
        (Locale::Es, UiKey::ToolRedo) => "Rehacer",
        (Locale::En, UiKey::ToolClearBoard) => "Clear Board",
        (Locale::Es, UiKey::ToolClearBoard) => "Limpiar Pizarra",
        (Locale::En, UiKey::ToolPrevPage) => "Previous Page",
        (Locale::Es, UiKey::ToolPrevPage) => "Página Anterior",
        (Locale::En, UiKey::ToolNextPage) => "Next Page",
        (Locale::Es, UiKey::ToolNextPage) => "Página Siguiente",
        (Locale::En, UiKey::ToolHideFromCapture) => "Hide from Capture",
        (Locale::Es, UiKey::ToolHideFromCapture) => "Ocultar de Captura",
        (Locale::En, UiKey::ToolClickThrough) => "Click-Through",
        (Locale::Es, UiKey::ToolClickThrough) => "Modo Passthrough",
        (Locale::En, UiKey::ToolHideOrQuit) => "Hide to Tray (Shift+Click to Quit)",
        (Locale::Es, UiKey::ToolHideOrQuit) => "Ocultar en Bandeja (Shift+Clic para Salir)",
        (Locale::En, UiKey::ToolDecreaseWidth) => "Decrease Stroke Width",
        (Locale::Es, UiKey::ToolDecreaseWidth) => "Reducir Grosor de Trazo",
        (Locale::En, UiKey::ToolIncreaseWidth) => "Increase Stroke Width",
        (Locale::Es, UiKey::ToolIncreaseWidth) => "Aumentar Grosor de Trazo",
        (Locale::En, UiKey::ToolCycleWidth) => "Cycle Stroke Width",
        (Locale::Es, UiKey::ToolCycleWidth) => "Cambiar Grosor de Trazo",
        (Locale::En, UiKey::GdiDecreaseWidth) => "-",
        (Locale::Es, UiKey::GdiDecreaseWidth) => "-",
        (Locale::En, UiKey::GdiIncreaseWidth) => "+",
        (Locale::Es, UiKey::GdiIncreaseWidth) => "+",
        (Locale::En, UiKey::GdiWidthCycle) => "W",
        (Locale::Es, UiKey::GdiWidthCycle) => "G",
        (Locale::En, UiKey::MenuStrokeWidth) => "Stroke Width",
        (Locale::Es, UiKey::MenuStrokeWidth) => "Grosor de Trazo",
        (Locale::En, UiKey::MenuStrokeWidthXs) => "XS (2 px)",
        (Locale::Es, UiKey::MenuStrokeWidthXs) => "XS (2 px)",
        (Locale::En, UiKey::MenuStrokeWidthS) => "S (4 px)",
        (Locale::Es, UiKey::MenuStrokeWidthS) => "S (4 px)",
        (Locale::En, UiKey::MenuStrokeWidthM) => "M (8 px)",
        (Locale::Es, UiKey::MenuStrokeWidthM) => "M (8 px)",
        (Locale::En, UiKey::MenuStrokeWidthL) => "L (14 px)",
        (Locale::Es, UiKey::MenuStrokeWidthL) => "L (14 px)",
        (Locale::En, UiKey::MenuStrokeWidthXl) => "XL (24 px)",
        (Locale::Es, UiKey::MenuStrokeWidthXl) => "XL (24 px)",
        (Locale::En, UiKey::HudWidthIncreased) => "Width +",
        (Locale::Es, UiKey::HudWidthIncreased) => "Grosor +",
        (Locale::En, UiKey::HudWidthDecreased) => "Width -",
        (Locale::Es, UiKey::HudWidthDecreased) => "Grosor -",
        (Locale::En, UiKey::HudWidthCycled) => "Width Preset",
        (Locale::Es, UiKey::HudWidthCycled) => "Preajuste Grosor",
        (Locale::En, UiKey::KeyCastClick) => "Click",
        (Locale::Es, UiKey::KeyCastClick) => "Clic",
        (Locale::En, UiKey::KeyCastRightClick) => "Right Click",
        (Locale::Es, UiKey::KeyCastRightClick) => "Clic derecho",
        (Locale::En, UiKey::KeyCastMiddleClick) => "Middle Click",
        (Locale::Es, UiKey::KeyCastMiddleClick) => "Clic central",
        (Locale::En, UiKey::KeyCastWheelUp) => "Wheel ↑",
        (Locale::Es, UiKey::KeyCastWheelUp) => "Rueda ↑",
        (Locale::En, UiKey::KeyCastWheelDown) => "Wheel ↓",
        (Locale::Es, UiKey::KeyCastWheelDown) => "Rueda ↓",
        (Locale::En, UiKey::BoardColorSlate) => "Slate",
        (Locale::Es, UiKey::BoardColorSlate) => "Pizarra",
        (Locale::En, UiKey::BoardColorNavy) => "Navy",
        (Locale::Es, UiKey::BoardColorNavy) => "Azul marino",
        (Locale::En, UiKey::BoardColorForest) => "Forest",
        (Locale::Es, UiKey::BoardColorForest) => "Bosque",
        (Locale::En, UiKey::BoardColorStudio) => "Studio",
        (Locale::Es, UiKey::BoardColorStudio) => "Estudio",
        (Locale::En, UiKey::BoardColorPaper) => "Paper",
        (Locale::Es, UiKey::BoardColorPaper) => "Papel",
        (Locale::En, UiKey::KeyCastScopeNote) => {
            "Privacy-safe scope (no global keylogger hooks): displays CapInk hotkeys, active-canvas keys, clicks & Stream Deck."
        }
        (Locale::Es, UiKey::KeyCastScopeNote) => {
            "Alcance seguro (sin hooks): muestra atajos globales CapInk, teclas en texto/lienzo activo, clics y Stream Deck."
        }
        (Locale::En, UiKey::HudExportFailed) => "Export failed",
        (Locale::Es, UiKey::HudExportFailed) => "Falló la exportación",
        (Locale::En, UiKey::HudDiagnosticsExported) => "Diagnostics exported",
        (Locale::Es, UiKey::HudDiagnosticsExported) => "Diagnósticos exportados",
        (Locale::En, UiKey::HudClipboardCopied) => "Screenshot copied to clipboard",
        (Locale::Es, UiKey::HudClipboardCopied) => "Captura copiada al portapapeles",
        (Locale::En, UiKey::HudSettingsSaveFailed) => "Settings not saved",
        (Locale::Es, UiKey::HudSettingsSaveFailed) => "No se guardaron los ajustes",
        (Locale::En, UiKey::HudAutostartFailed) => "Autostart not updated",
        (Locale::Es, UiKey::HudAutostartFailed) => "No se actualizó el inicio automático",
        (Locale::En, UiKey::AccountBadgeOssManual) => "OSS · Manual Updates",
        (Locale::Es, UiKey::AccountBadgeOssManual) => "OSS · Actualización Manual",
        (Locale::En, UiKey::AccountBadgeProAuto) => "Pro · Continuous Auto-Updates",
        (Locale::Es, UiKey::AccountBadgeProAuto) => "Pro · Auto-Actualización Continua",
        (Locale::En, UiKey::AccountBadgeProGrace) => "Pro · Offline Grace",
        (Locale::Es, UiKey::AccountBadgeProGrace) => "Pro · Periodo de Gracia",
        (Locale::En, UiKey::AccountBadgeInvalid) => "License · Re-verification Needed",
        (Locale::Es, UiKey::AccountBadgeInvalid) => "Licencia · Requiere Revalidación",

        // Context & tray menus
        (Locale::En, UiKey::MenuCompactMode) => "Compact Mode",
        (Locale::Es, UiKey::MenuCompactMode) => "Modo Compacto",
        (Locale::En, UiKey::MenuHideFromCaptureObs) => "Hide from Capture (OBS/Zoom)",
        (Locale::Es, UiKey::MenuHideFromCaptureObs) => "Ocultar de Captura (OBS/Zoom)",
        (Locale::En, UiKey::MenuScale) => "Scale",
        (Locale::Es, UiKey::MenuScale) => "Escala",
        (Locale::En, UiKey::MenuPosition) => "Position",
        (Locale::Es, UiKey::MenuPosition) => "Posición",
        (Locale::En, UiKey::PosTopLeft) => "Top Left",
        (Locale::Es, UiKey::PosTopLeft) => "Arriba Izquierda",
        (Locale::En, UiKey::PosTopCenter) => "Top Center",
        (Locale::Es, UiKey::PosTopCenter) => "Arriba Centro",
        (Locale::En, UiKey::PosTopRight) => "Top Right",
        (Locale::Es, UiKey::PosTopRight) => "Arriba Derecha",
        (Locale::En, UiKey::PosBottomLeft) => "Bottom Left",
        (Locale::Es, UiKey::PosBottomLeft) => "Abajo Izquierda",
        (Locale::En, UiKey::PosBottomCenter) => "Bottom Center",
        (Locale::Es, UiKey::PosBottomCenter) => "Abajo Centro",
        (Locale::En, UiKey::PosBottomRight) => "Bottom Right",
        (Locale::Es, UiKey::PosBottomRight) => "Abajo Derecha",
        (Locale::En, UiKey::MenuTheme) => "Theme",
        (Locale::Es, UiKey::MenuTheme) => "Tema",
        (Locale::En, UiKey::ThemeSystem) => "System (Auto)",
        (Locale::Es, UiKey::ThemeSystem) => "Sistema (Auto)",
        (Locale::En, UiKey::ThemeDark) => "Dark (Obsidian)",
        (Locale::Es, UiKey::ThemeDark) => "Oscuro (Obsidiana)",
        (Locale::En, UiKey::ThemeLight) => "Light (Daylight)",
        (Locale::Es, UiKey::ThemeLight) => "Claro (Día)",
        (Locale::En, UiKey::ThemeHighContrast) => "High Contrast (AAA)",
        (Locale::Es, UiKey::ThemeHighContrast) => "Alto Contraste (AAA)",
        (Locale::En, UiKey::MenuLanguage) => "Language",
        (Locale::Es, UiKey::MenuLanguage) => "Idioma",
        (Locale::En, UiKey::LangSystem) => "System (Auto)",
        (Locale::Es, UiKey::LangSystem) => "Sistema (Auto)",
        (Locale::En, UiKey::LangEnglish) => "English",
        (Locale::Es, UiKey::LangEnglish) => "English (Inglés)",
        (Locale::En, UiKey::LangSpanish) => "Español",
        (Locale::Es, UiKey::LangSpanish) => "Español",
        (Locale::En, UiKey::MenuMonitorTarget) => "Monitor Target",
        (Locale::Es, UiKey::MenuMonitorTarget) => "Monitor Destino",
        (Locale::En, UiKey::MonitorAll) => "All Monitors (Virtual Desktop)",
        (Locale::Es, UiKey::MonitorAll) => "Todos los Monitores (Escritorio Virtual)",
        (Locale::En, UiKey::MonitorActive) => "Active Monitor (Follow Cursor)",
        (Locale::Es, UiKey::MonitorActive) => "Monitor Activo (Seguir Cursor)",
        (Locale::En, UiKey::MonitorSpecificPrimary) => "Monitor 1 (Primary)",
        (Locale::Es, UiKey::MonitorSpecificPrimary) => "Monitor 1 (Principal)",
        (Locale::En, UiKey::MonitorSpecificNth) => "Monitor",
        (Locale::Es, UiKey::MonitorSpecificNth) => "Monitor",
        (Locale::En, UiKey::MenuPerformanceProfile) => "Performance Profile",
        (Locale::Es, UiKey::MenuPerformanceProfile) => "Perfil de Rendimiento",
        (Locale::En, UiKey::ProfileAuto) => "Auto (Hardware-Adaptive)",
        (Locale::Es, UiKey::ProfileAuto) => "Auto (Adaptado al Hardware)",
        (Locale::En, UiKey::ProfileEco) => "Eco (Low Power)",
        (Locale::Es, UiKey::ProfileEco) => "Eco (Bajo Consumo)",
        (Locale::En, UiKey::ProfileBalanced) => "Balanced",
        (Locale::Es, UiKey::ProfileBalanced) => "Balanceado",
        (Locale::En, UiKey::ProfilePerformance) => "Performance",
        (Locale::Es, UiKey::ProfilePerformance) => "Rendimiento",
        (Locale::En, UiKey::ProfileUltra) => "Ultra (Max Cores + dGPU)",
        (Locale::Es, UiKey::ProfileUltra) => "Ultra (Máx. Núcleos + dGPU)",
        (Locale::En, UiKey::ProfileRecommendedTag) => "(Recommended)",
        (Locale::Es, UiKey::ProfileRecommendedTag) => "(Recomendado)",
        (Locale::En, UiKey::MenuRefreshRate) => "Refresh Rate / FPS",
        (Locale::Es, UiKey::MenuRefreshRate) => "Tasa de refresco / FPS",
        (Locale::En, UiKey::RefreshAuto) => "Auto (Match Monitor Hz)",
        (Locale::Es, UiKey::RefreshAuto) => "Auto (Hz del monitor)",
        (Locale::En, UiKey::Refresh60) => "60 Hz (Power Saver)",
        (Locale::Es, UiKey::Refresh60) => "60 Hz (Ahorro)",
        (Locale::En, UiKey::Refresh120) => "120 Hz",
        (Locale::Es, UiKey::Refresh120) => "120 Hz",
        (Locale::En, UiKey::Refresh144) => "144 Hz",
        (Locale::Es, UiKey::Refresh144) => "144 Hz",
        (Locale::En, UiKey::Refresh240) => "240 Hz",
        (Locale::Es, UiKey::Refresh240) => "240 Hz",
        (Locale::En, UiKey::Refresh360) => "360 Hz",
        (Locale::Es, UiKey::Refresh360) => "360 Hz",
        (Locale::En, UiKey::RefreshUncapped) => "Uncapped (Up to 1000 Hz)",
        (Locale::Es, UiKey::RefreshUncapped) => "Sin límite (Hasta 1000 Hz)",
        (Locale::En, UiKey::MenuReducedMotion) => "Reduce Motion",
        (Locale::Es, UiKey::MenuReducedMotion) => "Reducir Movimiento",
        (Locale::En, UiKey::MenuOrientation) => "Orientation",
        (Locale::Es, UiKey::MenuOrientation) => "Orientación",
        (Locale::En, UiKey::OrientationHorizontal) => "Horizontal",
        (Locale::Es, UiKey::OrientationHorizontal) => "Horizontal",
        (Locale::En, UiKey::OrientationVertical) => "Vertical",
        (Locale::Es, UiKey::OrientationVertical) => "Vertical",
        (Locale::En, UiKey::MenuAutoHideDrawing) => "Auto-Hide While Drawing",
        (Locale::Es, UiKey::MenuAutoHideDrawing) => "Auto-ocultar al Dibujar",
        (Locale::En, UiKey::MenuCursorRing) => "Cursor Brush Ring",
        (Locale::Es, UiKey::MenuCursorRing) => "Aro del Cursor",
        (Locale::En, UiKey::MenuClickRipples) => "Click Ripples",
        (Locale::Es, UiKey::MenuClickRipples) => "Ondas de Clic",
        (Locale::En, UiKey::MenuPresenterHud) => "Action OSD Pill",
        (Locale::Es, UiKey::MenuPresenterHud) => "OSD de Acciones",
        (Locale::En, UiKey::MenuSpotlight) => "Spotlight Lens",
        (Locale::Es, UiKey::MenuSpotlight) => "Foco / Reflector",
        (Locale::En, UiKey::MenuLoupe) => "Magnifier Loupe",
        (Locale::Es, UiKey::MenuLoupe) => "Lupa de Aumento",
        (Locale::En, UiKey::MenuTimer) => "Break Timer",
        (Locale::Es, UiKey::MenuTimer) => "Temporizador",
        (Locale::En, UiKey::MenuTimerPlusMinute) => "Break Timer (+1 min)",
        (Locale::Es, UiKey::MenuTimerPlusMinute) => "Temporizador (+1 min)",
        (Locale::En, UiKey::MenuTimerReset) => "Reset Break Timer",
        (Locale::Es, UiKey::MenuTimerReset) => "Reiniciar Temporizador",
        (Locale::En, UiKey::MenuRainbowInk) => "Rainbow Ink",
        (Locale::Es, UiKey::MenuRainbowInk) => "Tinta Arcoíris",
        (Locale::En, UiKey::MenuAutostart) => "Start with OS",
        (Locale::Es, UiKey::MenuAutostart) => "Iniciar con el Sistema",
        (Locale::En, UiKey::MenuResetToolbarDefaults) => "Reset Toolbar Defaults",
        (Locale::Es, UiKey::MenuResetToolbarDefaults) => "Restablecer Barra",
        (Locale::En, UiKey::ToolToggleFill) => "Shape Fill (Background)",
        (Locale::Es, UiKey::ToolToggleFill) => "Relleno en Figuras (Fondo)",
        (Locale::En, UiKey::ToolStrokeStyle) => "Shape Border Style",
        (Locale::Es, UiKey::ToolStrokeStyle) => "Estilo de Borde",
        (Locale::En, UiKey::ToolSettings) => "Settings & Shortcuts",
        (Locale::Es, UiKey::ToolSettings) => "Configuración y Atajos",
        (Locale::En, UiKey::ToolSavePng) => "Save PNG Snapshot",
        (Locale::Es, UiKey::ToolSavePng) => "Guardar PNG",
        (Locale::En, UiKey::OverlaySnapshotSaved) => "Snapshot saved",
        (Locale::Es, UiKey::OverlaySnapshotSaved) => "Captura guardada",
        (Locale::En, UiKey::MenuToggleOverlay) => "Toggle Overlay",
        (Locale::Es, UiKey::MenuToggleOverlay) => "Alternar Lienzo",
        (Locale::En, UiKey::MenuToggleClickThrough) => "Toggle Click-Through",
        (Locale::Es, UiKey::MenuToggleClickThrough) => "Alternar Passthrough",
        (Locale::En, UiKey::MenuFreezeZoom) => "Freeze + Zoom",
        (Locale::Es, UiKey::MenuFreezeZoom) => "Congelar + Zoom",
        (Locale::En, UiKey::MenuBoardMode) => "Board Mode",
        (Locale::Es, UiKey::MenuBoardMode) => "Modo Pizarra",
        (Locale::En, UiKey::MenuShapeFill) => "Shape Fill (Background)",
        (Locale::Es, UiKey::MenuShapeFill) => "Relleno en Figuras (Fondo)",
        (Locale::En, UiKey::MenuStrokeStyle) => "Shape Border Style",
        (Locale::Es, UiKey::MenuStrokeStyle) => "Estilo de Borde",
        (Locale::En, UiKey::StrokeStyleSolid) => "Solid",
        (Locale::Es, UiKey::StrokeStyleSolid) => "Sólido",
        (Locale::En, UiKey::StrokeStyleDashed) => "Dashed",
        (Locale::Es, UiKey::StrokeStyleDashed) => "Discontinuo",
        (Locale::En, UiKey::StrokeStyleDotted) => "Dotted",
        (Locale::Es, UiKey::StrokeStyleDotted) => "Punteado",
        (Locale::En, UiKey::MenuSettingsShortcuts) => "Settings & Shortcuts...",
        (Locale::Es, UiKey::MenuSettingsShortcuts) => "Configuración y Atajos...",
        (Locale::En, UiKey::BoardTransparentOverlay) => "Transparent Overlay",
        (Locale::Es, UiKey::BoardTransparentOverlay) => "Lienzo Transparente",
        (Locale::En, UiKey::BoardWhiteboard) => "Whiteboard",
        (Locale::Es, UiKey::BoardWhiteboard) => "Pizarra Blanca",
        (Locale::En, UiKey::BoardBlackboard) => "Blackboard",
        (Locale::Es, UiKey::BoardBlackboard) => "Pizarrón Negro",
        (Locale::En, UiKey::MenuScreenshotClipboard) => "Screenshot to Clipboard",
        (Locale::Es, UiKey::MenuScreenshotClipboard) => "Captura al Portapapeles",
        (Locale::En, UiKey::MenuExportPdf) => "Export PDF",
        (Locale::Es, UiKey::MenuExportPdf) => "Exportar PDF",
        (Locale::En, UiKey::MenuClearBoard) => "Clear Board",
        (Locale::Es, UiKey::MenuClearBoard) => "Limpiar Pizarra",
        (Locale::En, UiKey::MenuExportDiagnostics) => "Export Diagnostics (diag.zip)...",
        (Locale::Es, UiKey::MenuExportDiagnostics) => "Exportar Diagnósticos (diag.zip)...",
        (Locale::En, UiKey::MenuQuitCapInk) => "Quit CapInk",
        (Locale::Es, UiKey::MenuQuitCapInk) => "Salir de CapInk",

        // GDI fallback short labels
        (Locale::En, UiKey::GdiPen) => "Pen",
        (Locale::Es, UiKey::GdiPen) => "Plm",
        (Locale::En, UiKey::GdiHighlighter) => "Hi",
        (Locale::Es, UiKey::GdiHighlighter) => "Res",
        (Locale::En, UiKey::GdiEraser) => "Ers",
        (Locale::Es, UiKey::GdiEraser) => "Bor",
        (Locale::En, UiKey::GdiArrow) => "Arr",
        (Locale::Es, UiKey::GdiArrow) => "Flc",
        (Locale::En, UiKey::GdiRect) => "Rect",
        (Locale::Es, UiKey::GdiRect) => "Rect",
        (Locale::En, UiKey::GdiEllipse) => "Elp",
        (Locale::Es, UiKey::GdiEllipse) => "Elp",
        (Locale::En, UiKey::GdiLine) => "Lin",
        (Locale::Es, UiKey::GdiLine) => "Lín",
        (Locale::En, UiKey::GdiText) => "Txt",
        (Locale::Es, UiKey::GdiText) => "Txt",
        (Locale::En | Locale::Es, UiKey::GdiStep) => "123",
        (Locale::En, UiKey::GdiLaser) => "Las",
        (Locale::Es, UiKey::GdiLaser) => "Lás",
        (Locale::En, UiKey::GdiSpotlight) => "Spt",
        (Locale::Es, UiKey::GdiSpotlight) => "Foc",
        (Locale::En, UiKey::GdiRedact) => "Red",
        (Locale::Es, UiKey::GdiRedact) => "Cen",
        (Locale::En, UiKey::GdiLoupe) => "Lup",
        (Locale::Es, UiKey::GdiLoupe) => "Lup",
        (Locale::En, UiKey::GdiTimer) => "Tmr",
        (Locale::Es, UiKey::GdiTimer) => "Tmp",
        (Locale::En, UiKey::GdiBoardClear) => "Brd",
        (Locale::Es, UiKey::GdiBoardClear) => "Piz",
        (Locale::En, UiKey::GdiBoardWhite) => "Wht",
        (Locale::Es, UiKey::GdiBoardWhite) => "Bla",
        (Locale::En, UiKey::GdiBoardBlack) => "Blk",
        (Locale::Es, UiKey::GdiBoardBlack) => "Neg",
        (Locale::En, UiKey::GdiGrid) => "Grd",
        (Locale::Es, UiKey::GdiGrid) => "Cua",
        (Locale::En, UiKey::GdiFreeze) => "Frz",
        (Locale::Es, UiKey::GdiFreeze) => "Cng",
        (Locale::En | Locale::Es, UiKey::GdiColor) => "Col",
        (Locale::En, UiKey::GdiUndo) => "Undo",
        (Locale::Es, UiKey::GdiUndo) => "Desh",
        (Locale::En, UiKey::GdiRedo) => "Redo",
        (Locale::Es, UiKey::GdiRedo) => "Reh",
        (Locale::En, UiKey::GdiClear) => "Clr",
        (Locale::Es, UiKey::GdiClear) => "Lmp",
        (Locale::En, UiKey::GdiPrevPage) => "<Pg",
        (Locale::Es, UiKey::GdiPrevPage) => "<Pá",
        (Locale::En, UiKey::GdiNextPage) => "Pg>",
        (Locale::Es, UiKey::GdiNextPage) => "Pá>",
        (Locale::En, UiKey::GdiCapture) => "Eye",
        (Locale::Es, UiKey::GdiCapture) => "Ojo",
        (Locale::En, UiKey::GdiClickThrough) => "Clk",
        (Locale::Es, UiKey::GdiClickThrough) => "Pas",
        (Locale::En | Locale::Es, UiKey::GdiClose) => "X",
        (Locale::En | Locale::Es, UiKey::GdiGrip) => "::",
        (Locale::En | Locale::Es, UiKey::GdiExpand) => ">",
        (Locale::En | Locale::Es, UiKey::GdiCollapse) => "<",

        // Hardware profile advisories (non-blocking)
        (Locale::En, UiKey::AdvisoryOnBattery) => {
            "Running on battery power: adaptive battery safeguard may throttle quality or increase power draw under this manual profile."
        }
        (Locale::Es, UiKey::AdvisoryOnBattery) => {
            "En modo batería: el perfil manual elegido puede aumentar el consumo eléctrico; la protección adaptativa de energía sigue activa."
        }
        (Locale::En, UiKey::AdvisoryLowRam) => {
            "System RAM is below 8 GiB: large multi-monitor or 4K canvases may trigger adaptive quality reduction."
        }
        (Locale::Es, UiKey::AdvisoryLowRam) => {
            "La RAM del sistema es menor a 8 GiB: lienzos grandes o 4K pueden activar reducción adaptativa de calidad."
        }
        (Locale::En, UiKey::AdvisorySoftwareGpuOnly) => {
            "No hardware GPU detected (software fallback active): manual Performance/Ultra profile relies on multi-core CPU tiles."
        }
        (Locale::Es, UiKey::AdvisorySoftwareGpuOnly) => {
            "No se detectó GPU por hardware (respaldo por software activo): el perfil manual Alto/Ultra dependerá de los núcleos CPU."
        }
        (Locale::En, UiKey::AdvisoryIntegratedGpuForUltra) => {
            "Integrated graphics detected: Ultra profile works normally, though dedicated VRAM or more CPU cores are recommended for 4K+ multi-monitor workloads."
        }
        (Locale::Es, UiKey::AdvisoryIntegratedGpuForUltra) => {
            "Se detectó gráfica integrada: el perfil Ultra funciona normal, aunque se recomienda GPU dedicada o más núcleos para cargas 4K+ multimonitor."
        }
        (Locale::En, UiKey::AdvisoryLowCoreCount) => {
            "Limited CPU core count detected: Ultra worker scaling is bounded to available logical cores."
        }
        (Locale::Es, UiKey::AdvisoryLowCoreCount) => {
            "Pocas unidades de cómputo CPU detectadas: el escalado Ultra se ajustará al máximo de núcleos disponibles."
        }
        (Locale::En, UiKey::GdiFill) => "Fill",
        (Locale::Es, UiKey::GdiFill) => "Rell",
        (Locale::En, UiKey::GdiStrokeStyle) => "Dash",
        (Locale::Es, UiKey::GdiStrokeStyle) => "Est",
        (Locale::En | Locale::Es, UiKey::GdiSettings) => "Cfg",
        (Locale::En, UiKey::SettingsTitle) => "CapInk - Settings & Shortcuts",
        (Locale::Es, UiKey::SettingsTitle) => "CapInk - Configuración y Atajos",
        (Locale::En, UiKey::SettingsSectionGeneral) => "General, Canvas & Shapes",
        (Locale::Es, UiKey::SettingsSectionGeneral) => "General, Lienzo y Figuras",
        (Locale::En, UiKey::SettingsSectionShortcuts) => "Keyboard Shortcuts (Global Hotkeys)",
        (Locale::Es, UiKey::SettingsSectionShortcuts) => "Atajos de Teclado (Hotkeys Globales)",
        (Locale::En, UiKey::SettingsShapeFillLabel) => "Fill shapes with background color",
        (Locale::Es, UiKey::SettingsShapeFillLabel) => "Rellenar figuras con color de fondo",
        (Locale::En, UiKey::SettingsStrokeStyleLabel) => "Shape border:",
        (Locale::Es, UiKey::SettingsStrokeStyleLabel) => "Borde de figuras:",
        (Locale::En, UiKey::SettingsLayoutLabel) => "Keyboard layout:",
        (Locale::Es, UiKey::SettingsLayoutLabel) => "Distribución:",
        (Locale::En, UiKey::SettingsLayoutUs) => "US ANSI (Default)",
        (Locale::Es, UiKey::SettingsLayoutUs) => "US ANSI (Estándar)",
        (Locale::En, UiKey::SettingsLayoutLatam) => "LATAM Spanish (AltGr-Safe)",
        (Locale::Es, UiKey::SettingsLayoutLatam) => "Español LATAM (Seguro para AltGr)",
        (Locale::En, UiKey::SettingsGlobalHotkeys) => "Enable global shortcuts",
        (Locale::Es, UiKey::SettingsGlobalHotkeys) => "Activar atajos globales",
        (Locale::En, UiKey::SettingsCapturePrompt) => {
            "Press new shortcut (e.g. Ctrl+Shift+R) or Esc to cancel..."
        }
        (Locale::Es, UiKey::SettingsCapturePrompt) => {
            "Presiona el nuevo atajo (ej. Ctrl+Shift+R) o Esc para cancelar..."
        }
        (Locale::En, UiKey::SettingsCaptureBtn) => "Change Shortcut...",
        (Locale::Es, UiKey::SettingsCaptureBtn) => "Cambiar Atajo...",
        (Locale::En, UiKey::SettingsResetActionBtn) => "Reset Selected",
        (Locale::Es, UiKey::SettingsResetActionBtn) => "Restablecer Atajo",
        (Locale::En, UiKey::SettingsResetAllShortcutsBtn) => "Reset All Shortcuts",
        (Locale::Es, UiKey::SettingsResetAllShortcutsBtn) => "Restablecer Todos",
        (Locale::En, UiKey::SettingsResetToolbarBtn) => "Reset Toolbar Icons",
        (Locale::Es, UiKey::SettingsResetToolbarBtn) => "Restablecer Barra",
        (Locale::En, UiKey::SettingsApplySaveBtn) => "Apply & Save",
        (Locale::Es, UiKey::SettingsApplySaveBtn) => "Aplicar y Guardar",
        (Locale::En, UiKey::SettingsCloseBtn) => "Close",
        (Locale::Es, UiKey::SettingsCloseBtn) => "Cerrar",
        (Locale::En, UiKey::QuitUnexportedPrompt) => {
            "Some annotations have not been exported and will be lost. Quit anyway?"
        }
        (Locale::Es, UiKey::QuitUnexportedPrompt) => {
            "Hay anotaciones sin exportar y se perderán. ¿Salir de todos modos?"
        }
        (Locale::En, UiKey::SettingsActivateLicenseBtn) => "Paste license and activate",
        (Locale::Es, UiKey::SettingsActivateLicenseBtn) => "Pegar licencia y activar",
        (Locale::En, UiKey::SettingsActivateFailed) => {
            "Could not activate the license in the clipboard."
        }
        (Locale::Es, UiKey::SettingsActivateFailed) => {
            "No se pudo activar la licencia del portapapeles."
        }
        (Locale::En, UiKey::SettingsSavedOk) => "Settings and shortcuts saved.",
        (Locale::Es, UiKey::SettingsSavedOk) => "Configuración y atajos guardados.",
        (Locale::En, UiKey::SettingsErrApplyNotifyFailed) => {
            "Saved, but applying failed. Press Apply & Save again."
        }
        (Locale::Es, UiKey::SettingsErrApplyNotifyFailed) => {
            "Guardado, pero falló la aplicación. Pulsa Aplicar y Guardar de nuevo."
        }
        (Locale::En, UiKey::SettingsErrDuplicate) => "Shortcut already used by another action:",
        (Locale::Es, UiKey::SettingsErrDuplicate) => "Ese atajo ya está asignado a otra acción:",
        (Locale::En, UiKey::SettingsErrAltGr) => {
            "Blocked on LATAM layout (Ctrl+Alt collides with AltGr). Add Shift."
        }
        (Locale::Es, UiKey::SettingsErrAltGr) => {
            "Bloqueado en teclado LATAM (Ctrl+Alt choca con AltGr). Agrega Shift."
        }
        (Locale::En, UiKey::SettingsErrInvalidKey) => {
            "Include Ctrl/Alt/Win + a valid key (not just a modifier)."
        }
        (Locale::Es, UiKey::SettingsErrInvalidKey) => {
            "Incluye Ctrl/Alt/Win + una tecla válida (no solo modificadores)."
        }
        (Locale::En, UiKey::ActionNewPage) => "New Board Page",
        (Locale::Es, UiKey::ActionNewPage) => "Nueva Página",
        (Locale::En, UiKey::ActionToggleFadingInk) => "Fading Ink",
        (Locale::Es, UiKey::ActionToggleFadingInk) => "Tinta Desvanecible",
        (Locale::En, UiKey::MenuOpenUserManual) => "User Manual (PDF)",
        (Locale::Es, UiKey::MenuOpenUserManual) => "Manual de Usuario (PDF)",
        (Locale::En, UiKey::MenuTextStyle) => "Text Style",
        (Locale::Es, UiKey::MenuTextStyle) => "Estilo de Texto",
        (Locale::En, UiKey::MenuTextFont) => "Text Font",
        (Locale::Es, UiKey::MenuTextFont) => "Fuente de Texto",
        (Locale::En, UiKey::MenuTextSize) => "Text Size",
        (Locale::Es, UiKey::MenuTextSize) => "Tamaño de Texto",
        (Locale::En, UiKey::MenuTextBold) => "Bold Text (Ctrl+B)",
        (Locale::Es, UiKey::MenuTextBold) => "Texto en Negrita (Ctrl+B)",
        (Locale::En, UiKey::MenuTextItalic) => "Italic Text (Ctrl+I)",
        (Locale::Es, UiKey::MenuTextItalic) => "Texto en Cursiva (Ctrl+I)",
        (Locale::En, UiKey::MenuTextBackdrop) => "Text Backdrop Card",
        (Locale::Es, UiKey::MenuTextBackdrop) => "Fondo de Contraste en Texto",
        (Locale::En, UiKey::SettingsTextFontLabel) => "Text font:",
        (Locale::Es, UiKey::SettingsTextFontLabel) => "Fuente de texto:",
        (Locale::En, UiKey::SettingsTextSizeLabel) => "Text size:",
        (Locale::Es, UiKey::SettingsTextSizeLabel) => "Tamaño texto:",
        (Locale::En, UiKey::SettingsTextBackdropLabel) => "Show contrast card behind text",
        (Locale::Es, UiKey::SettingsTextBackdropLabel) => {
            "Mostrar tarjeta de fondo detrás del texto"
        }
        (Locale::En, UiKey::SettingsTextBoldLabel) => "Bold text",
        (Locale::Es, UiKey::SettingsTextBoldLabel) => "Negrita",
        (Locale::En, UiKey::SettingsTextItalicLabel) => "Italic text",
        (Locale::Es, UiKey::SettingsTextItalicLabel) => "Cursiva",
        (Locale::En, UiKey::ActionCycleTextFont) => "Cycle Text Font",
        (Locale::Es, UiKey::ActionCycleTextFont) => "Cambiar Fuente de Texto",
        (Locale::En, UiKey::ActionToggleTextBackdrop) => "Toggle Text Backdrop",
        (Locale::Es, UiKey::ActionToggleTextBackdrop) => "Alternar Fondo de Texto",
        (Locale::En, UiKey::HudTextFontUpdated) => "Text Font Changed",
        (Locale::Es, UiKey::HudTextFontUpdated) => "Fuente Actualizada",
        (Locale::En, UiKey::HudTextBackdropOn) => "Text Backdrop: On",
        (Locale::Es, UiKey::HudTextBackdropOn) => "Fondo de Texto: Activo",
        (Locale::En, UiKey::HudTextBackdropOff) => "Text Backdrop: Off",
        (Locale::Es, UiKey::HudTextBackdropOff) => "Fondo de Texto: Oculto",
        (Locale::En, UiKey::HudTextBoldOn) => "Text Bold: On",
        (Locale::Es, UiKey::HudTextBoldOn) => "Negrita: Activa",
        (Locale::En, UiKey::HudTextBoldOff) => "Text Bold: Off",
        (Locale::Es, UiKey::HudTextBoldOff) => "Negrita: Inactiva",
        (Locale::En, UiKey::HudTextItalicOn) => "Text Italic: On",
        (Locale::Es, UiKey::HudTextItalicOn) => "Cursiva: Activa",
        (Locale::En, UiKey::HudTextItalicOff) => "Text Italic: Off",
        (Locale::Es, UiKey::HudTextItalicOff) => "Cursiva: Inactiva",
        (Locale::En, UiKey::MenuCursorHalo) => "Cursor Highlight Halo",
        (Locale::Es, UiKey::MenuCursorHalo) => "Halo Resaltador de Cursor",
        (Locale::En, UiKey::MenuCursorHaloToggle) => "Show Persistent Halo",
        (Locale::Es, UiKey::MenuCursorHaloToggle) => "Mostrar Halo Persistente",
        (Locale::En, UiKey::MenuHaloColorAmber) => "Color: Amber Spotlight",
        (Locale::Es, UiKey::MenuHaloColorAmber) => "Color: Ámbar Foco",
        (Locale::En, UiKey::MenuHaloColorBlue) => "Color: Cobalt Blue",
        (Locale::Es, UiKey::MenuHaloColorBlue) => "Color: Azul Cobalto",
        (Locale::En, UiKey::MenuHaloColorPink) => "Color: Magenta",
        (Locale::Es, UiKey::MenuHaloColorPink) => "Color: Magenta",
        (Locale::En, UiKey::MenuHaloColorGreen) => "Color: Emerald",
        (Locale::Es, UiKey::MenuHaloColorGreen) => "Color: Esmeralda",
        (Locale::En, UiKey::MenuHaloSizeSmall) => "Size: S (20 px)",
        (Locale::Es, UiKey::MenuHaloSizeSmall) => "Tamaño: S (20 px)",
        (Locale::En, UiKey::MenuHaloSizeMedium) => "Size: M (28 px)",
        (Locale::Es, UiKey::MenuHaloSizeMedium) => "Tamaño: M (28 px)",
        (Locale::En, UiKey::MenuHaloSizeLarge) => "Size: L (40 px)",
        (Locale::Es, UiKey::MenuHaloSizeLarge) => "Tamaño: L (40 px)",
        (Locale::En, UiKey::MenuCameraBubble) => "Floating Camera (FaceScreen)",
        (Locale::Es, UiKey::MenuCameraBubble) => "Cámara Flotante (FaceScreen)",
        (Locale::En, UiKey::MenuCameraToggle) => "Show Floating Camera",
        (Locale::Es, UiKey::MenuCameraToggle) => "Mostrar Cámara Flotante",
        (Locale::En, UiKey::MenuCameraShapeCircle) => "Shape: Circle",
        (Locale::Es, UiKey::MenuCameraShapeCircle) => "Forma: Círculo",
        (Locale::En, UiKey::MenuCameraShapeSquare) => "Shape: Rounded Square",
        (Locale::Es, UiKey::MenuCameraShapeSquare) => "Forma: Cuadrado Redondeado",
        (Locale::En, UiKey::MenuCameraShapeWide) => "Shape: Widescreen 16:9",
        (Locale::Es, UiKey::MenuCameraShapeWide) => "Forma: Panorámica 16:9",
        (Locale::En, UiKey::MenuCameraMirror) => "Mirror Horizontally",
        (Locale::Es, UiKey::MenuCameraMirror) => "Espejo Horizontal",
        (Locale::En, UiKey::MenuCameraBorder) => "Accent Ring Border",
        (Locale::Es, UiKey::MenuCameraBorder) => "Borde de Acento",
        (Locale::En, UiKey::MenuCameraSizeSmall) => "Camera Size: S (160 px)",
        (Locale::Es, UiKey::MenuCameraSizeSmall) => "Tamaño Cámara: S (160 px)",
        (Locale::En, UiKey::MenuCameraSizeMedium) => "Camera Size: M (220 px)",
        (Locale::Es, UiKey::MenuCameraSizeMedium) => "Tamaño Cámara: M (220 px)",
        (Locale::En, UiKey::MenuCameraSizeLarge) => "Camera Size: L (300 px)",
        (Locale::Es, UiKey::MenuCameraSizeLarge) => "Tamaño Cámara: L (300 px)",
        (Locale::En, UiKey::MenuCameraSizeXl) => "Camera Size: XL (380 px)",
        (Locale::Es, UiKey::MenuCameraSizeXl) => "Tamaño Cámara: XL (380 px)",
        (Locale::En, UiKey::MenuCameraCorner) => "Reset Corner Position",
        (Locale::Es, UiKey::MenuCameraCorner) => "Restablecer Esquina",
        (Locale::En, UiKey::MenuCameraNoDevice) => "No Webcam Detected (Avatar)",
        (Locale::Es, UiKey::MenuCameraNoDevice) => "Sin Cámara Física (Avatar)",
        (Locale::En, UiKey::MenuKeyCastHud) => "KeyCast HUD (KeyScreen)",
        (Locale::Es, UiKey::MenuKeyCastHud) => "Visualizador de Teclas (KeyScreen)",
        (Locale::En, UiKey::MenuKeyCastToggle) => "Show KeyCast HUD",
        (Locale::Es, UiKey::MenuKeyCastToggle) => "Mostrar Teclas en Pantalla",
        (Locale::En, UiKey::MenuKeyCastMouseClicks) => "Show Mouse Click Pills",
        (Locale::Es, UiKey::MenuKeyCastMouseClicks) => "Mostrar Clics de Ratón",
        (Locale::En, UiKey::MenuKeyCastFormat) => "Visual Format",
        (Locale::Es, UiKey::MenuKeyCastFormat) => "Formato Visual",
        (Locale::En, UiKey::MenuKeyCastPosition) => "Position",
        (Locale::Es, UiKey::MenuKeyCastPosition) => "Posición",
        (Locale::En, UiKey::MenuKeyCastSize) => "Size",
        (Locale::Es, UiKey::MenuKeyCastSize) => "Tamaño",
        (Locale::En, UiKey::MenuKeyCastDuration) => "Display Duration",
        (Locale::Es, UiKey::MenuKeyCastDuration) => "Duración",
        (Locale::En, UiKey::MenuKeyCastActionLabel) => "Show Action Labels",
        (Locale::Es, UiKey::MenuKeyCastActionLabel) => "Mostrar Nombre de Acción",
        (Locale::En, UiKey::MenuKeyCastCompactSymbols) => {
            "Compact Modifier Symbols (\u{2303} \u{21E7} \u{2325})"
        }
        (Locale::Es, UiKey::MenuKeyCastCompactSymbols) => {
            "Símbolos Compactos (\u{2303} \u{21E7} \u{2325})"
        }
        (Locale::En, UiKey::KeyCastStyleKeycap3D) => "Keycap 3D",
        (Locale::Es, UiKey::KeyCastStyleKeycap3D) => "Teclas 3D",
        (Locale::En, UiKey::KeyCastStyleGlassPill) => "Glass Pill",
        (Locale::Es, UiKey::KeyCastStyleGlassPill) => "Cápsula Cristal",
        (Locale::En, UiKey::KeyCastStyleLightCard) => "Light Card",
        (Locale::Es, UiKey::KeyCastStyleLightCard) => "Tarjeta Clara",
        (Locale::En, UiKey::KeyCastStyleChatBubble) => "Chat Bubble",
        (Locale::Es, UiKey::KeyCastStyleChatBubble) => "Burbuja Chat",
        (Locale::En, UiKey::KeyCastStyleMinimalTape) => "Minimal Tape",
        (Locale::Es, UiKey::KeyCastStyleMinimalTape) => "Cinta Minimal",
        (Locale::En, UiKey::KeyCastStyleHighContrast) => "High Contrast",
        (Locale::Es, UiKey::KeyCastStyleHighContrast) => "Alto Contraste",
        (Locale::En, UiKey::KeyCastSizeSmall) => "Small (85%)",
        (Locale::Es, UiKey::KeyCastSizeSmall) => "Pequeño (85%)",
        (Locale::En, UiKey::KeyCastSizeMedium) => "Medium (100%)",
        (Locale::Es, UiKey::KeyCastSizeMedium) => "Mediano (100%)",
        (Locale::En, UiKey::KeyCastSizeLarge) => "Large (125%)",
        (Locale::Es, UiKey::KeyCastSizeLarge) => "Grande (125%)",
        (Locale::En, UiKey::KeyCastSizeXl) => "Extra Large (145%)",
        (Locale::Es, UiKey::KeyCastSizeXl) => "Extra Grande (145%)",
        (Locale::En, UiKey::KeyCastPosBottomCenter) => "Position: Bottom Center",
        (Locale::Es, UiKey::KeyCastPosBottomCenter) => "Posición: Abajo Centro",
        (Locale::En, UiKey::KeyCastPosBottomLeft) => "Position: Bottom Left",
        (Locale::Es, UiKey::KeyCastPosBottomLeft) => "Posición: Abajo Izquierda",
        (Locale::En, UiKey::KeyCastPosBottomRight) => "Position: Bottom Right",
        (Locale::Es, UiKey::KeyCastPosBottomRight) => "Posición: Abajo Derecha",
        (Locale::En, UiKey::KeyCastPosTopCenter) => "Position: Top Center",
        (Locale::Es, UiKey::KeyCastPosTopCenter) => "Posición: Arriba Centro",
        (Locale::En, UiKey::KeyCastPosTopLeft) => "Position: Top Left",
        (Locale::Es, UiKey::KeyCastPosTopLeft) => "Posición: Arriba Izquierda",
        (Locale::En, UiKey::KeyCastPosTopRight) => "Position: Top Right",
        (Locale::Es, UiKey::KeyCastPosTopRight) => "Posición: Arriba Derecha",
        (Locale::En, UiKey::SettingsSectionKeyCast) => "KeyCast Studio (KeyScreen)",
        (Locale::Es, UiKey::SettingsSectionKeyCast) => "KeyCast Studio (KeyScreen)",
        (Locale::En, UiKey::SettingsKeyCastStyleLabel) => "Format:",
        (Locale::Es, UiKey::SettingsKeyCastStyleLabel) => "Formato:",
        (Locale::En, UiKey::SettingsKeyCastPosLabel) => "Position:",
        (Locale::Es, UiKey::SettingsKeyCastPosLabel) => "Posición:",
        (Locale::En, UiKey::SettingsKeyCastSizeLabel) => "Size:",
        (Locale::Es, UiKey::SettingsKeyCastSizeLabel) => "Tamaño:",
        (Locale::En, UiKey::SettingsKeyCastDurationLabel) => "Duration:",
        (Locale::Es, UiKey::SettingsKeyCastDurationLabel) => "Duración:",
        (Locale::En, UiKey::SettingsKeyCastLabelsChk) => "Show action labels",
        (Locale::Es, UiKey::SettingsKeyCastLabelsChk) => "Mostrar etiquetas",
        (Locale::En, UiKey::SettingsKeyCastSymbolsChk) => "Symbols \u{2303} \u{21E7} \u{2325}",
        (Locale::Es, UiKey::SettingsKeyCastSymbolsChk) => "Símbolos \u{2303} \u{21E7} \u{2325}",
        (Locale::En, UiKey::SettingsKeyCastMouseChk) => "Mouse clicks & wheel",
        (Locale::Es, UiKey::SettingsKeyCastMouseChk) => "Clics y rueda",
        (Locale::En, UiKey::SettingsCursorHaloLabel) => "Persistent cursor halo",
        (Locale::Es, UiKey::SettingsCursorHaloLabel) => "Halo de cursor",
        (Locale::En, UiKey::SettingsKeyCastLabel) => "KeyCast keycap HUD (KeyScreen)",
        (Locale::Es, UiKey::SettingsKeyCastLabel) => "Teclas y atajos en vivo (KeyScreen)",
        (Locale::En, UiKey::SettingsCameraMirrorLabel) => "Mirror camera",
        (Locale::Es, UiKey::SettingsCameraMirrorLabel) => "Espejo cámara",
        (Locale::En, UiKey::ActionToggleCursorHighlight) => "Cursor Highlight Halo",
        (Locale::Es, UiKey::ActionToggleCursorHighlight) => "Halo de Cursor",
        (Locale::En, UiKey::ActionToggleCameraBubble) => "Floating Camera Bubble",
        (Locale::Es, UiKey::ActionToggleCameraBubble) => "Cámara Flotante",
        (Locale::En, UiKey::ActionToggleKeyCastHud) => "KeyCast HUD",
        (Locale::Es, UiKey::ActionToggleKeyCastHud) => "Visualizador KeyCast",
        (Locale::En, UiKey::HudCursorHaloOn) => "Cursor Halo: On",
        (Locale::Es, UiKey::HudCursorHaloOn) => "Halo Cursor: Activo",
        (Locale::En, UiKey::HudCursorHaloOff) => "Cursor Halo: Off",
        (Locale::Es, UiKey::HudCursorHaloOff) => "Halo Cursor: Oculto",
        (Locale::En, UiKey::HudCameraOn) => "Floating Camera: On",
        (Locale::Es, UiKey::HudCameraOn) => "Cámara Flotante: Activa",
        (Locale::En, UiKey::HudCameraOff) => "Floating Camera: Off",
        (Locale::Es, UiKey::HudCameraOff) => "Cámara Flotante: Oculta",
        (Locale::En, UiKey::HudKeyCastOn) => "KeyCast HUD: On",
        (Locale::Es, UiKey::HudKeyCastOn) => "KeyCast HUD: Activo",
        (Locale::En, UiKey::HudKeyCastOff) => "KeyCast HUD: Off",
        (Locale::Es, UiKey::HudKeyCastOff) => "KeyCast HUD: Oculto",
        (Locale::En, UiKey::ToolFloatingCamera) => "Floating Camera (FaceScreen)",
        (Locale::Es, UiKey::ToolFloatingCamera) => "Cámara Flotante (FaceScreen)",
        (Locale::En, UiKey::ToolCursorHalo) => "Cursor Highlight Halo",
        (Locale::Es, UiKey::ToolCursorHalo) => "Halo Resaltador de Cursor",
        (Locale::En | Locale::Es, UiKey::GdiCamera) => "Cam",
        (Locale::En, UiKey::GdiRainbow) => "Rbw",
        (Locale::Es, UiKey::GdiRainbow) => "Arc",
        (Locale::En, UiKey::GdiCursorHalo) => "Hlo",
        (Locale::Es, UiKey::GdiCursorHalo) => "Hal",
        (Locale::En, UiKey::BoardCustomColor) => "Custom Color Board",
        (Locale::Es, UiKey::BoardCustomColor) => "Pizarra Color Propio",
        (Locale::En, UiKey::MenuGridStyle) => "Canvas Grid",
        (Locale::Es, UiKey::MenuGridStyle) => "Cuadrícula de Lienzo",
        (Locale::En, UiKey::GridBlank) => "Blank",
        (Locale::Es, UiKey::GridBlank) => "Lisa (Sin Cuadrícula)",
        (Locale::En, UiKey::GridDots) => "Dotted",
        (Locale::Es, UiKey::GridDots) => "Puntos",
        (Locale::En, UiKey::GridRuled) => "Ruled",
        (Locale::Es, UiKey::GridRuled) => "Renglones",
        (Locale::En, UiKey::GridSquare) => "Grid",
        (Locale::Es, UiKey::GridSquare) => "Cuadrícula",
        (Locale::En, UiKey::MenuFadingInk) => "Auto-Erase / Vaporize (Presentify)",
        (Locale::Es, UiKey::MenuFadingInk) => "Auto-Borrado / Desvanecer (Presentify)",
        (Locale::En, UiKey::MenuFadingToggle) => "Auto-Erase Strokes & Shapes",
        (Locale::Es, UiKey::MenuFadingToggle) => "Auto-Borrar Trazos y Figuras",
        (Locale::En, UiKey::MenuFadingDuration) => "Vaporize Duration",
        (Locale::Es, UiKey::MenuFadingDuration) => "Tiempo de Desvanecido",
        (Locale::En, UiKey::MenuAutoSaveSessions) => "Auto-Save Sessions on Clear/Hide",
        (Locale::Es, UiKey::MenuAutoSaveSessions) => "Auto-Guardar Sesión al Limpiar/Ocultar",
        (Locale::En, UiKey::MenuSpotlightFollow) => "Spotlight Follows Cursor",
        (Locale::Es, UiKey::MenuSpotlightFollow) => "Foco Sigue al Cursor",
        (Locale::En, UiKey::MenuSpotlightDim) => "Spotlight Dimming",
        (Locale::Es, UiKey::MenuSpotlightDim) => "Oscurecimiento de Foco",
        (Locale::En, UiKey::MenuHaloShapeCircle) => "Shape: Circle",
        (Locale::Es, UiKey::MenuHaloShapeCircle) => "Forma: Círculo",
        (Locale::En, UiKey::MenuHaloShapeSquircle) => "Shape: Squircle",
        (Locale::Es, UiKey::MenuHaloShapeSquircle) => "Forma: Cuadrado Suave",
        (Locale::En, UiKey::MenuHaloStyleSolid) => "Border: Solid",
        (Locale::Es, UiKey::MenuHaloStyleSolid) => "Borde: Sólido",
        (Locale::En, UiKey::MenuHaloStyleDashed) => "Border: Dashed",
        (Locale::Es, UiKey::MenuHaloStyleDashed) => "Borde: Punteado",
        (Locale::En, UiKey::MenuCameraShapeSquircle) => "Shape: Squircle",
        (Locale::Es, UiKey::MenuCameraShapeSquircle) => "Forma: Cuadrado Suave",
        (Locale::En, UiKey::MenuCameraShapeOval) => "Shape: Portrait Oval",
        (Locale::Es, UiKey::MenuCameraShapeOval) => "Forma: Óvalo Vertical",
        (Locale::En, UiKey::MenuCameraShapePortrait) => "Shape: Portrait 3:4",
        (Locale::Es, UiKey::MenuCameraShapePortrait) => "Forma: Retrato 3:4",
        (Locale::En, UiKey::MenuCameraCycleCorner) => "Cycle Screen Corner",
        (Locale::Es, UiKey::MenuCameraCycleCorner) => "Rotar Esquina",
        (Locale::En, UiKey::MenuCameraZoom) => "Camera Zoom (1.0x-3.0x)",
        (Locale::Es, UiKey::MenuCameraZoom) => "Zoom de Cámara (1.0x-3.0x)",
        (Locale::En, UiKey::MenuCameraFilter) => "Color Look / Filter",
        (Locale::Es, UiKey::MenuCameraFilter) => "Filtro de Imagen",
        (Locale::En, UiKey::CameraFilterNone) => "Natural (Off)",
        (Locale::Es, UiKey::CameraFilterNone) => "Natural (Sin Filtro)",
        (Locale::En, UiKey::CameraFilterWarm) => "Warm",
        (Locale::Es, UiKey::CameraFilterWarm) => "Cálido",
        (Locale::En, UiKey::CameraFilterCool) => "Cool",
        (Locale::Es, UiKey::CameraFilterCool) => "Frío",
        (Locale::En, UiKey::CameraFilterStudio) => "Studio Contrast",
        (Locale::Es, UiKey::CameraFilterStudio) => "Contraste Estudio",
        (Locale::En, UiKey::CameraFilterBw) => "Black & White",
        (Locale::Es, UiKey::CameraFilterBw) => "Blanco y Negro",
        (Locale::En, UiKey::MenuCameraRingLight) => "Virtual Ring Light",
        (Locale::Es, UiKey::MenuCameraRingLight) => "Aro de Luz Virtual",
        (Locale::En, UiKey::CameraRingOff) => "Off",
        (Locale::Es, UiKey::CameraRingOff) => "Apagado",
        (Locale::En, UiKey::CameraRingDaylight) => "Daylight White",
        (Locale::Es, UiKey::CameraRingDaylight) => "Luz Día Blanca",
        (Locale::En, UiKey::CameraRingWarm) => "Warm Studio",
        (Locale::Es, UiKey::CameraRingWarm) => "Cálida Estudio",
        (Locale::En, UiKey::CameraRingSoft) => "Soft Ice Glow",
        (Locale::Es, UiKey::CameraRingSoft) => "Brillo Suave",
        (Locale::En, UiKey::MenuCameraShadow) => "Soft Drop Shadow",
        (Locale::Es, UiKey::MenuCameraShadow) => "Sombra Suave",
        (Locale::En, UiKey::MenuCameraLabel) => "Show Name Tag",
        (Locale::Es, UiKey::MenuCameraLabel) => "Mostrar Etiqueta",
        (Locale::En, UiKey::MenuCameraExcludeCapture) => "Hide from Screen Capture (OBS)",
        (Locale::Es, UiKey::MenuCameraExcludeCapture) => "Ocultar de Captura (OBS)",
        (Locale::En, UiKey::MenuCameraOpacity) => "Camera Opacity",
        (Locale::Es, UiKey::MenuCameraOpacity) => "Opacidad de Cámara",
        (Locale::En, UiKey::MenuKeyCastOpacity) => "Opacity",
        (Locale::Es, UiKey::MenuKeyCastOpacity) => "Opacidad",
        (Locale::En, UiKey::MenuKeyCastMaxVisible) => "Visible Rows",
        (Locale::Es, UiKey::MenuKeyCastMaxVisible) => "Filas Visibles",
        (Locale::En, UiKey::SettingsSectionCamera) => "Floating Camera Studio (FaceScreen)",
        (Locale::Es, UiKey::SettingsSectionCamera) => "Cámara Flotante (FaceScreen)",
        (Locale::En, UiKey::SettingsAutoEraseChk) => "Auto-erase annotations",
        (Locale::Es, UiKey::SettingsAutoEraseChk) => "Auto-borrar trazos y figuras",
        (Locale::En, UiKey::SettingsAutoEraseDurLabel) => "Vaporize after:",
        (Locale::Es, UiKey::SettingsAutoEraseDurLabel) => "Desvanecer en:",
        (Locale::En, UiKey::SettingsRainbowChk) => "Rainbow ink",
        (Locale::Es, UiKey::SettingsRainbowChk) => "Tinta arcoíris",
        (Locale::En, UiKey::SettingsAutoSaveChk) => "Auto-save PNG",
        (Locale::Es, UiKey::SettingsAutoSaveChk) => "Auto-guardar",
        (Locale::En, UiKey::SettingsGridStyleLabel) => "Canvas grid:",
        (Locale::Es, UiKey::SettingsGridStyleLabel) => "Cuadrícula:",
        (Locale::En, UiKey::SettingsHaloShapeLabel) => "Halo shape:",
        (Locale::Es, UiKey::SettingsHaloShapeLabel) => "Forma halo:",
        (Locale::En, UiKey::SettingsHaloDashedChk) => "Dashed",
        (Locale::Es, UiKey::SettingsHaloDashedChk) => "Punteado",
        (Locale::En, UiKey::SettingsHaloColorLabel) => "Halo color:",
        (Locale::Es, UiKey::SettingsHaloColorLabel) => "Color halo:",
        (Locale::En, UiKey::SettingsCameraShapeLabel) => "Shape:",
        (Locale::Es, UiKey::SettingsCameraShapeLabel) => "Forma:",
        (Locale::En, UiKey::SettingsCameraZoomLabel) => "Zoom:",
        (Locale::Es, UiKey::SettingsCameraZoomLabel) => "Zoom:",
        (Locale::En, UiKey::SettingsCameraFilterLabel) => "Filter:",
        (Locale::Es, UiKey::SettingsCameraFilterLabel) => "Filtro:",
        (Locale::En, UiKey::HudReadyStartup) => "CapInk ready · Ctrl+Shift+D toggle",
        (Locale::Es, UiKey::HudReadyStartup) => "CapInk listo · Ctrl+Shift+D alternar",
        (Locale::En, UiKey::HudHotkeyConflict) => {
            "Hotkey already in use by another app. Check Settings"
        }
        (Locale::Es, UiKey::HudHotkeyConflict) => "Atajo ya en uso por otra app. Revisa Ajustes",
        (Locale::En, UiKey::MenuGroupDrawingCanvas) => "Drawing & Canvas",
        (Locale::Es, UiKey::MenuGroupDrawingCanvas) => "Dibujo y Lienzo",
        (Locale::En, UiKey::MenuGroupPresenterStudio) => "Presenter Studio",
        (Locale::Es, UiKey::MenuGroupPresenterStudio) => "Estudio de Presentación",
        (Locale::En, UiKey::MenuGroupExportSave) => "Export & Save",
        (Locale::Es, UiKey::MenuGroupExportSave) => "Exportar y Guardar",
        (Locale::En, UiKey::MenuGroupAppearanceSystem) => "Appearance & System",
        (Locale::Es, UiKey::MenuGroupAppearanceSystem) => "Apariencia y Sistema",
        (Locale::En, UiKey::MenuCameraFrameShape) => "Frame Shape",
        (Locale::Es, UiKey::MenuCameraFrameShape) => "Forma del Marco",
        (Locale::En, UiKey::MenuCameraSize) => "Bubble Size",
        (Locale::Es, UiKey::MenuCameraSize) => "Tamaño de Burbuja",
        (Locale::En, UiKey::MenuCameraDevice) => "Camera Device",
        (Locale::Es, UiKey::MenuCameraDevice) => "Dispositivo de Cámara",
        (Locale::En, UiKey::SettingsCameraRingLabel) => "Ring Light:",
        (Locale::Es, UiKey::SettingsCameraRingLabel) => "Aro Luz:",
        (Locale::En, UiKey::SettingsCameraBorderChk) => "Border",
        (Locale::Es, UiKey::SettingsCameraBorderChk) => "Borde",
        (Locale::En, UiKey::SettingsCameraShadowChk) => "Shadow",
        (Locale::Es, UiKey::SettingsCameraShadowChk) => "Sombra",
        (Locale::En, UiKey::SettingsCameraLabelChk) => "Name tag:",
        (Locale::Es, UiKey::SettingsCameraLabelChk) => "Etiqueta:",
        (Locale::En, UiKey::SettingsCameraDeviceLabel) => "Webcam:",
        (Locale::Es, UiKey::SettingsCameraDeviceLabel) => "Cámara:",
        (Locale::En, UiKey::SettingsCameraOpacityLabel) => "Opacity:",
        (Locale::Es, UiKey::SettingsCameraOpacityLabel) => "Opacidad:",
        (Locale::En, UiKey::SettingsCameraSizeLabel) => "Size:",
        (Locale::Es, UiKey::SettingsCameraSizeLabel) => "Tamaño:",
        (Locale::En, UiKey::SettingsCameraSizeSmall) => "S (160 px)",
        (Locale::Es, UiKey::SettingsCameraSizeSmall) => "S (160 px)",
        (Locale::En, UiKey::SettingsCameraSizeMedium) => "M (220 px)",
        (Locale::Es, UiKey::SettingsCameraSizeMedium) => "M (220 px)",
        (Locale::En, UiKey::SettingsCameraSizeLarge) => "L (300 px)",
        (Locale::Es, UiKey::SettingsCameraSizeLarge) => "L (300 px)",
        (Locale::En, UiKey::SettingsCameraSizeXl) => "XL (380 px)",
        (Locale::Es, UiKey::SettingsCameraSizeXl) => "XL (380 px)",
        (Locale::En, UiKey::SettingsKeyCastOpacityLabel) => "Opacity:",
        (Locale::Es, UiKey::SettingsKeyCastOpacityLabel) => "Opacidad:",
        (Locale::En, UiKey::SettingsKeyCastMaxLabel) => "Rows:",
        (Locale::Es, UiKey::SettingsKeyCastMaxLabel) => "Filas:",
        (Locale::En, UiKey::HudFadingInkOn) => "Auto-Erase: On",
        (Locale::Es, UiKey::HudFadingInkOn) => "Auto-Borrado: Activo",
        (Locale::En, UiKey::HudFadingInkOff) => "Auto-Erase: Off",
        (Locale::Es, UiKey::HudFadingInkOff) => "Auto-Borrado: Inactivo",
    }
}

/// Returns a concise localized label for any `KeyCastStyle`.
pub const fn keycast_style_label(
    locale: Locale,
    style: crate::config::KeyCastStyle,
) -> &'static str {
    use crate::config::KeyCastStyle;
    match style {
        KeyCastStyle::Keycap3D => tr(locale, UiKey::KeyCastStyleKeycap3D),
        KeyCastStyle::GlassPill => tr(locale, UiKey::KeyCastStyleGlassPill),
        KeyCastStyle::LightCard => tr(locale, UiKey::KeyCastStyleLightCard),
        KeyCastStyle::ChatBubble => tr(locale, UiKey::KeyCastStyleChatBubble),
        KeyCastStyle::MinimalTape => tr(locale, UiKey::KeyCastStyleMinimalTape),
        KeyCastStyle::HighContrast => tr(locale, UiKey::KeyCastStyleHighContrast),
    }
}

/// Returns a concise localized label for any hotkey `Action`.
pub const fn action_label(locale: Locale, action: crate::hotkeys::Action) -> &'static str {
    use crate::hotkeys::Action;
    use crate::model::ToolKind;
    match action {
        Action::ToggleOverlay => tr(locale, UiKey::MenuToggleOverlay),
        Action::ToggleClickThrough => tr(locale, UiKey::MenuToggleClickThrough),
        Action::ToggleToolbarCaptureVisibility => tr(locale, UiKey::ToolHideFromCapture),
        Action::ToggleFreezeZoom => tr(locale, UiKey::ToolFreezeZoom),
        Action::ClearBoard => tr(locale, UiKey::ToolClearBoard),
        Action::Undo => tr(locale, UiKey::ToolUndo),
        Action::Redo => tr(locale, UiKey::ToolRedo),
        Action::SelectTool(ToolKind::Pen) => tr(locale, UiKey::ToolPen),
        Action::SelectTool(ToolKind::Highlighter) => tr(locale, UiKey::ToolHighlighter),
        Action::SelectTool(ToolKind::EraserStroke) => tr(locale, UiKey::ToolEraser),
        Action::SelectTool(ToolKind::EraserArea) => tr(locale, UiKey::ToolEraserArea),
        Action::SelectTool(ToolKind::Arrow) => tr(locale, UiKey::ToolArrow),
        Action::SelectTool(ToolKind::Rect) => tr(locale, UiKey::ToolRectangle),
        Action::SelectTool(ToolKind::Ellipse) => tr(locale, UiKey::ToolEllipse),
        Action::SelectTool(ToolKind::Line) => tr(locale, UiKey::ToolLine),
        Action::SelectTool(ToolKind::TextBlock) => tr(locale, UiKey::ToolTextBlock),
        Action::SelectTool(ToolKind::StepBadge) => tr(locale, UiKey::ToolStepBadge),
        Action::SelectTool(ToolKind::Laser) => tr(locale, UiKey::ToolLaserPointer),
        Action::SelectTool(ToolKind::Spotlight) => tr(locale, UiKey::ToolSpotlight),
        Action::SelectTool(ToolKind::Redact) => tr(locale, UiKey::ToolRedact),
        Action::CycleColor => tr(locale, UiKey::ToolCycleColor),
        Action::ToggleWhiteboard => tr(locale, UiKey::BoardWhiteboard),
        Action::ToggleBlackboard => tr(locale, UiKey::BoardBlackboard),
        Action::ToggleFadingInk => tr(locale, UiKey::ActionToggleFadingInk),
        Action::ToggleShapeFilled => tr(locale, UiKey::ToolToggleFill),
        Action::CycleStrokeStyle => tr(locale, UiKey::ToolStrokeStyle),
        Action::CycleTextFont => tr(locale, UiKey::ActionCycleTextFont),
        Action::ToggleTextBackdrop => tr(locale, UiKey::ActionToggleTextBackdrop),
        Action::ToggleTimer => tr(locale, UiKey::ToolTimer),
        Action::AdjustTimerSecs(_) => tr(locale, UiKey::MenuTimerPlusMinute),
        Action::ResetTimer => tr(locale, UiKey::MenuTimerReset),
        Action::ToggleLoupe => tr(locale, UiKey::ToolLoupe),
        Action::ToggleRainbowInk => tr(locale, UiKey::ToolRainbowInk),
        Action::ToggleCursorHighlight => tr(locale, UiKey::ActionToggleCursorHighlight),
        Action::ToggleCameraBubble => tr(locale, UiKey::ActionToggleCameraBubble),
        Action::ToggleKeyCastHud => tr(locale, UiKey::ActionToggleKeyCastHud),
        Action::ScreenshotClipboard => tr(locale, UiKey::MenuScreenshotClipboard),
        Action::SaveSnapshotPng => tr(locale, UiKey::ToolSavePng),
        Action::ExportPdf => tr(locale, UiKey::MenuExportPdf),
        Action::NewPage => tr(locale, UiKey::ActionNewPage),
        Action::PrevPage => tr(locale, UiKey::ToolPrevPage),
        Action::NextPage => tr(locale, UiKey::ToolNextPage),
        Action::DecreaseWidth => tr(locale, UiKey::ToolDecreaseWidth),
        Action::IncreaseWidth => tr(locale, UiKey::ToolIncreaseWidth),
    }
}

/// Formats a monitor menu entry label cleanly for `1`-based monitor index.
pub fn format_monitor_label(locale: Locale, one_based_idx: usize, primary: bool) -> String {
    if primary {
        tr(locale, UiKey::MonitorSpecificPrimary).to_owned()
    } else {
        format!("{} {one_based_idx}", tr(locale, UiKey::MonitorSpecificNth))
    }
}

/// Formats the `Auto` refresh rate menu entry showing the active monitor's detected Hz.
pub fn format_refresh_auto_label(locale: Locale, monitor_hz: u16) -> String {
    let base = tr(locale, UiKey::RefreshAuto);
    format!("{base} ({monitor_hz} Hz)")
}

/// Preset camera bubble sizes (DIP) shared by Settings, tray and camera menus.
pub const CAMERA_BUBBLE_SIZE_PRESETS_DIP: [f32; 4] = [160.0, 220.0, 300.0, 380.0];

/// Minimum sanitized camera bubble size (DIP), matching `CameraBubbleConfig::sanitize`.
pub const CAMERA_BUBBLE_SIZE_MIN_DIP: f32 = 120.0;

/// Maximum sanitized camera bubble size (DIP), matching `CameraBubbleConfig::sanitize`.
pub const CAMERA_BUBBLE_SIZE_MAX_DIP: f32 = 440.0;

/// Default camera bubble size (DIP) used when a non-finite size is provided.
pub const CAMERA_BUBBLE_SIZE_DEFAULT_DIP: f32 = 220.0;

/// Returns the localized window title for the floating camera bubble.
pub const fn camera_window_title(locale: Locale) -> &'static str {
    tr(locale, UiKey::MenuCameraBubble)
}

/// Menu label keys for the camera bubble presets (S/M/L/XL), in ascending order.
pub const CAMERA_BUBBLE_SIZE_MENU_KEYS: [UiKey; 4] = [
    UiKey::MenuCameraSizeSmall,
    UiKey::MenuCameraSizeMedium,
    UiKey::MenuCameraSizeLarge,
    UiKey::MenuCameraSizeXl,
];

/// Short combo label keys for the camera bubble presets in the Settings window.
pub const CAMERA_BUBBLE_SIZE_OPTION_KEYS: [UiKey; 4] = [
    UiKey::SettingsCameraSizeSmall,
    UiKey::SettingsCameraSizeMedium,
    UiKey::SettingsCameraSizeLarge,
    UiKey::SettingsCameraSizeXl,
];

/// Board color preset label keys in Settings/tray order (Slate, Navy, Forest, Studio, Paper).
pub const BOARD_COLOR_PRESET_KEYS: [UiKey; 5] = [
    UiKey::BoardColorSlate,
    UiKey::BoardColorNavy,
    UiKey::BoardColorForest,
    UiKey::BoardColorStudio,
    UiKey::BoardColorPaper,
];

/// Returns localized tray/camera menu labels for the camera bubble size presets.
pub fn camera_bubble_size_menu_labels(locale: Locale) -> [&'static str; 4] {
    CAMERA_BUBBLE_SIZE_MENU_KEYS.map(|key| tr(locale, key))
}

/// Returns localized short labels for the Settings camera bubble size combo.
pub fn camera_bubble_size_option_labels(locale: Locale) -> [&'static str; 4] {
    CAMERA_BUBBLE_SIZE_OPTION_KEYS.map(|key| tr(locale, key))
}

/// Returns localized board color preset labels in Settings combo order.
pub fn board_color_preset_labels(locale: Locale) -> [&'static str; 5] {
    BOARD_COLOR_PRESET_KEYS.map(|key| tr(locale, key))
}

/// Returns the preset DIP value for `index`, or `None` when out of range.
pub fn camera_bubble_size_dip(index: usize) -> Option<f32> {
    CAMERA_BUBBLE_SIZE_PRESETS_DIP.get(index).copied()
}

/// Clamps a camera bubble size to the sanitized range, falling back to the default for non-finite values.
pub fn clamp_camera_bubble_size_dip(size_dip: f32) -> f32 {
    if size_dip.is_finite() {
        size_dip.clamp(CAMERA_BUBBLE_SIZE_MIN_DIP, CAMERA_BUBBLE_SIZE_MAX_DIP)
    } else {
        CAMERA_BUBBLE_SIZE_DEFAULT_DIP
    }
}

/// Returns the closest camera bubble size preset index for `size_dip`.
/// Non-finite values resolve to the default Medium preset (index 1).
pub fn camera_bubble_size_preset_index(size_dip: f32) -> usize {
    if !size_dip.is_finite() {
        return 1;
    }
    let clamped = clamp_camera_bubble_size_dip(size_dip);
    CAMERA_BUBBLE_SIZE_PRESETS_DIP
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - clamped).abs().total_cmp(&(*b - clamped).abs()))
        .map_or(1, |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ui_key_has_non_empty_en_and_es_translations() {
        for &key in UiKey::ALL {
            let en = tr(Locale::En, key);
            let es = tr(Locale::Es, key);
            assert!(!en.trim().is_empty(), "Empty EN translation for {key:?}");
            assert!(!es.trim().is_empty(), "Empty ES translation for {key:?}");
        }
    }

    #[test]
    fn every_configurable_action_has_non_empty_en_and_es_labels() {
        for &action in crate::hotkeys::Action::ALL_CONFIGURABLE {
            let en = action_label(Locale::En, action);
            let es = action_label(Locale::Es, action);
            assert!(
                !en.trim().is_empty(),
                "Empty EN action label for {action:?}"
            );
            assert!(
                !es.trim().is_empty(),
                "Empty ES action label for {action:?}"
            );
        }
    }

    #[test]
    fn language_setting_parsing_and_resolution_covers_system_en_and_es() {
        assert_eq!(
            LanguageSetting::from_str_lossy("system"),
            LanguageSetting::System
        );
        assert_eq!(
            LanguageSetting::from_str_lossy("  ES-mx "),
            LanguageSetting::Es
        );
        assert_eq!(
            LanguageSetting::from_str_lossy("es_419"),
            LanguageSetting::Es
        );
        assert_eq!(
            LanguageSetting::from_str_lossy("en-GB"),
            LanguageSetting::En
        );
        assert_eq!(
            LanguageSetting::from_str_lossy("fr-FR"),
            LanguageSetting::System
        );

        assert_eq!(LanguageSetting::System.resolve(Locale::Es), Locale::Es);
        assert_eq!(LanguageSetting::System.resolve(Locale::En), Locale::En);
        assert_eq!(LanguageSetting::En.resolve(Locale::Es), Locale::En);
        assert_eq!(LanguageSetting::Es.resolve(Locale::En), Locale::Es);
        assert_eq!(Locale::En.bcp47_tag(), "en-US");
        assert_eq!(Locale::Es.bcp47_tag(), "es-ES");
    }

    #[test]
    fn monitor_label_formatter_localizes_primary_and_secondary() {
        assert_eq!(
            format_monitor_label(Locale::En, 1, true),
            "Monitor 1 (Primary)"
        );
        assert_eq!(
            format_monitor_label(Locale::Es, 1, true),
            "Monitor 1 (Principal)"
        );
        assert_eq!(format_monitor_label(Locale::Es, 2, false), "Monitor 2");
    }

    #[test]
    fn ui_key_all_lists_every_camera_size_and_board_color_key_once() {
        let mut seen = std::collections::BTreeSet::new();
        for &key in UiKey::ALL {
            assert!(
                seen.insert(format!("{key:?}")),
                "Duplicate UiKey in ALL: {key:?}"
            );
        }
        for key in CAMERA_BUBBLE_SIZE_MENU_KEYS
            .into_iter()
            .chain(CAMERA_BUBBLE_SIZE_OPTION_KEYS)
            .chain([
                UiKey::SettingsCameraSizeLabel,
                UiKey::BoardColorSlate,
                UiKey::BoardColorNavy,
                UiKey::BoardColorForest,
                UiKey::BoardColorStudio,
                UiKey::BoardColorPaper,
            ])
        {
            assert!(
                seen.contains(&format!("{key:?}")),
                "UiKey missing from UiKey::ALL: {key:?}"
            );
        }
    }

    #[test]
    fn board_color_presets_are_localized_in_settings_and_tray_order() {
        assert_eq!(
            BOARD_COLOR_PRESET_KEYS,
            [
                UiKey::BoardColorSlate,
                UiKey::BoardColorNavy,
                UiKey::BoardColorForest,
                UiKey::BoardColorStudio,
                UiKey::BoardColorPaper,
            ]
        );
        assert_eq!(
            board_color_preset_labels(Locale::En),
            ["Slate", "Navy", "Forest", "Studio", "Paper"]
        );
        assert_eq!(
            board_color_preset_labels(Locale::Es),
            ["Pizarra", "Azul marino", "Bosque", "Estudio", "Papel"]
        );
        for key in BOARD_COLOR_PRESET_KEYS {
            assert_ne!(
                tr(Locale::En, key),
                tr(Locale::Es, key),
                "Board color {key:?} must be localized in Spanish"
            );
        }
    }

    #[test]
    fn camera_bubble_presets_expose_four_localized_options_in_en_and_es() {
        assert_eq!(CAMERA_BUBBLE_SIZE_PRESETS_DIP, [160.0, 220.0, 300.0, 380.0]);
        assert_eq!(
            camera_bubble_size_menu_labels(Locale::En),
            [
                "Camera Size: S (160 px)",
                "Camera Size: M (220 px)",
                "Camera Size: L (300 px)",
                "Camera Size: XL (380 px)",
            ]
        );
        assert_eq!(
            camera_bubble_size_menu_labels(Locale::Es),
            [
                "Tamaño Cámara: S (160 px)",
                "Tamaño Cámara: M (220 px)",
                "Tamaño Cámara: L (300 px)",
                "Tamaño Cámara: XL (380 px)",
            ]
        );
        assert_eq!(
            camera_bubble_size_option_labels(Locale::En),
            ["S (160 px)", "M (220 px)", "L (300 px)", "XL (380 px)"]
        );
        assert_eq!(
            camera_bubble_size_option_labels(Locale::Es),
            ["S (160 px)", "M (220 px)", "L (300 px)", "XL (380 px)"]
        );
        assert_ne!(
            tr(Locale::En, UiKey::SettingsCameraSizeLabel),
            "",
            "Camera size label must be non-empty"
        );
        assert_eq!(tr(Locale::Es, UiKey::SettingsCameraSizeLabel), "Tamaño:");
        for (idx, size) in CAMERA_BUBBLE_SIZE_PRESETS_DIP.into_iter().enumerate() {
            assert_eq!(camera_bubble_size_dip(idx), Some(size));
        }
        assert_eq!(camera_bubble_size_dip(4), None);
    }

    #[test]
    fn camera_window_title_follows_active_locale() {
        assert_eq!(
            camera_window_title(Locale::En),
            "Floating Camera (FaceScreen)"
        );
        assert_eq!(
            camera_window_title(Locale::Es),
            "Cámara Flotante (FaceScreen)"
        );
        for locale in [Locale::En, Locale::Es] {
            assert_eq!(
                camera_window_title(locale),
                tr(locale, UiKey::MenuCameraBubble)
            );
        }
    }

    #[test]
    fn camera_bubble_size_index_and_clamp_handle_presets_boundaries_and_non_finite() {
        let cfg = crate::config::CameraBubbleConfig::default();
        assert_eq!(
            camera_bubble_size_preset_index(cfg.size_dip),
            1,
            "Default camera bubble size must select Medium"
        );
        for (idx, size) in CAMERA_BUBBLE_SIZE_PRESETS_DIP.into_iter().enumerate() {
            assert_eq!(camera_bubble_size_preset_index(size), idx);
            let mut sanitized = cfg.clone();
            sanitized.size_dip = size;
            sanitized.sanitize();
            assert_eq!(
                sanitized.size_dip, size,
                "Preset {idx} must survive CameraBubbleConfig::sanitize unchanged"
            );
        }
        // Nearest-preset thresholds across the sanitized range 120..=440 DIP.
        assert_eq!(camera_bubble_size_preset_index(120.0), 0);
        assert_eq!(camera_bubble_size_preset_index(190.0), 0);
        assert_eq!(camera_bubble_size_preset_index(191.0), 1);
        assert_eq!(camera_bubble_size_preset_index(260.0), 1);
        assert_eq!(camera_bubble_size_preset_index(261.0), 2);
        assert_eq!(camera_bubble_size_preset_index(340.0), 2);
        assert_eq!(camera_bubble_size_preset_index(341.0), 3);
        assert_eq!(camera_bubble_size_preset_index(440.0), 3);
        assert_eq!(camera_bubble_size_preset_index(f32::NAN), 1);
        assert_eq!(camera_bubble_size_preset_index(f32::INFINITY), 1);
        assert_eq!(camera_bubble_size_preset_index(f32::NEG_INFINITY), 1);

        assert_eq!(
            clamp_camera_bubble_size_dip(CAMERA_BUBBLE_SIZE_MIN_DIP - 50.0),
            CAMERA_BUBBLE_SIZE_MIN_DIP
        );
        assert_eq!(
            clamp_camera_bubble_size_dip(CAMERA_BUBBLE_SIZE_MAX_DIP + 50.0),
            CAMERA_BUBBLE_SIZE_MAX_DIP
        );
        assert_eq!(
            clamp_camera_bubble_size_dip(f32::NAN),
            CAMERA_BUBBLE_SIZE_DEFAULT_DIP
        );
        for size in CAMERA_BUBBLE_SIZE_PRESETS_DIP {
            assert_eq!(clamp_camera_bubble_size_dip(size), size);
            assert!((CAMERA_BUBBLE_SIZE_MIN_DIP..=CAMERA_BUBBLE_SIZE_MAX_DIP).contains(&size));
        }
    }
}
