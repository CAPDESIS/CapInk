/// Supported resolved UI locales in CapInk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    En,
    Es,
}

impl Locale {
    #[inline]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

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
    System,
    En,
    Es,
}

impl LanguageSetting {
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

    #[inline]
    pub const fn canonical_tag(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en-US",
            Self::Es => "es-ES",
        }
    }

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
    WindowOverlayTitle,
    WindowToolbarTitle,
    WindowTooltipTitle,
    TrayAppTooltip,
    ToolbarGripTooltip,
    ToolbarExpandTooltip,
    ToolbarCollapseTooltip,
    ToolPen,
    ToolHighlighter,
    ToolEraser,
    ToolArrow,
    ToolRectangle,
    ToolEllipse,
    ToolLine,
    ToolTextBlock,
    ToolStepBadge,
    ToolLaserPointer,
    ToolSpotlight,
    ToolRedact,
    ToolLoupe,
    ToolTimer,
    ToolRainbowInk,
    ToolBoardMode,
    ToolCycleGrid,
    ToolFreezeZoom,
    ToolCycleColor,
    ToolUndo,
    ToolRedo,
    ToolClearBoard,
    ToolPrevPage,
    ToolNextPage,
    ToolHideFromCapture,
    ToolClickThrough,
    ToolHideOrQuit,
    ToolDecreaseWidth,
    ToolIncreaseWidth,
    ToolCycleWidth,
    MenuCompactMode,
    MenuHideFromCaptureObs,
    MenuScale,
    MenuPosition,
    PosTopLeft,
    PosTopCenter,
    PosTopRight,
    PosBottomLeft,
    PosBottomCenter,
    PosBottomRight,
    MenuTheme,
    ThemeSystem,
    ThemeDark,
    ThemeLight,
    ThemeHighContrast,
    MenuLanguage,
    LangSystem,
    LangEnglish,
    LangSpanish,
    MenuMonitorTarget,
    MonitorAll,
    MonitorActive,
    MonitorSpecificPrimary,
    MonitorSpecificNth,
    MenuPerformanceProfile,
    ProfileAuto,
    ProfileEco,
    ProfileBalanced,
    ProfilePerformance,
    ProfileUltra,
    ProfileRecommendedTag,
    MenuRefreshRate,
    RefreshAuto,
    Refresh60,
    Refresh120,
    Refresh144,
    Refresh240,
    Refresh360,
    RefreshUncapped,
    MenuReducedMotion,
    MenuOrientation,
    OrientationHorizontal,
    OrientationVertical,
    MenuAutoHideDrawing,
    MenuCursorRing,
    MenuClickRipples,
    MenuPresenterHud,
    MenuSpotlight,
    MenuLoupe,
    MenuTimer,
    MenuTimerPlusMinute,
    MenuTimerReset,
    MenuRainbowInk,
    MenuAutostart,
    MenuResetToolbarDefaults,
    ToolToggleFill,
    ToolStrokeStyle,
    ToolSettings,
    ToolSavePng,
    OverlaySnapshotSaved,
    MenuToggleOverlay,
    MenuToggleClickThrough,
    MenuFreezeZoom,
    MenuBoardMode,
    MenuShapeFill,
    MenuStrokeStyle,
    StrokeStyleSolid,
    StrokeStyleDashed,
    StrokeStyleDotted,
    MenuSettingsShortcuts,
    BoardTransparentOverlay,
    BoardWhiteboard,
    BoardBlackboard,
    MenuScreenshotClipboard,
    MenuExportPdf,
    MenuClearBoard,
    MenuExportDiagnostics,
    MenuQuitCapInk,
    GdiPen,
    GdiHighlighter,
    GdiEraser,
    GdiArrow,
    GdiRect,
    GdiEllipse,
    GdiLine,
    GdiText,
    GdiStep,
    GdiLaser,
    GdiSpotlight,
    GdiRedact,
    GdiLoupe,
    GdiTimer,
    GdiBoardClear,
    GdiBoardWhite,
    GdiBoardBlack,
    GdiGrid,
    GdiFreeze,
    GdiColor,
    GdiUndo,
    GdiRedo,
    GdiClear,
    GdiPrevPage,
    GdiNextPage,
    GdiCapture,
    GdiClickThrough,
    GdiClose,
    GdiGrip,
    GdiExpand,
    GdiCollapse,
    GdiDecreaseWidth,
    GdiIncreaseWidth,
    GdiWidthCycle,
    MenuStrokeWidth,
    MenuStrokeWidthXs,
    MenuStrokeWidthS,
    MenuStrokeWidthM,
    MenuStrokeWidthL,
    MenuStrokeWidthXl,
    HudWidthIncreased,
    HudWidthDecreased,
    HudWidthCycled,
    AccountBadgeOssManual,
    AccountBadgeProAuto,
    AccountBadgeProGrace,
    AccountBadgeInvalid,
    AdvisoryOnBattery,
    AdvisoryLowRam,
    AdvisorySoftwareGpuOnly,
    AdvisoryIntegratedGpuForUltra,
    AdvisoryLowCoreCount,
    GdiFill,
    GdiStrokeStyle,
    GdiSettings,
    SettingsTitle,
    SettingsSectionGeneral,
    SettingsSectionShortcuts,
    SettingsShapeFillLabel,
    SettingsStrokeStyleLabel,
    SettingsLayoutLabel,
    SettingsLayoutUs,
    SettingsLayoutLatam,
    SettingsGlobalHotkeys,
    SettingsCapturePrompt,
    SettingsCaptureBtn,
    SettingsResetActionBtn,
    SettingsResetAllShortcutsBtn,
    SettingsResetToolbarBtn,
    SettingsApplySaveBtn,
    SettingsCloseBtn,
    SettingsSavedOk,
    SettingsErrDuplicate,
    SettingsErrAltGr,
    SettingsErrInvalidKey,
    ActionNewPage,
    ActionToggleFadingInk,
    MenuOpenUserManual,
}

impl UiKey {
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
        Self::SettingsSavedOk,
        Self::SettingsErrDuplicate,
        Self::SettingsErrAltGr,
        Self::SettingsErrInvalidKey,
        Self::ActionNewPage,
        Self::ActionToggleFadingInk,
        Self::MenuOpenUserManual,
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
        (Locale::En, UiKey::SettingsSavedOk) => "Settings and shortcuts saved.",
        (Locale::Es, UiKey::SettingsSavedOk) => "Configuración y atajos guardados.",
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
        Action::SelectTool(ToolKind::EraserStroke | ToolKind::EraserArea) => {
            tr(locale, UiKey::ToolEraser)
        }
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
        Action::ToggleTimer => tr(locale, UiKey::ToolTimer),
        Action::AdjustTimerSecs(_) => tr(locale, UiKey::MenuTimerPlusMinute),
        Action::ResetTimer => tr(locale, UiKey::MenuTimerReset),
        Action::ToggleLoupe => tr(locale, UiKey::ToolLoupe),
        Action::ToggleRainbowInk => tr(locale, UiKey::ToolRainbowInk),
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
}
