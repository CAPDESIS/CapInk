#ifndef CAPINK_H
#define CAPINK_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque thread-safe handle to a CapInkEngine instance. */
typedef struct CapInkHandle CapInkHandle;

/** Pointer source discriminants for capink_engine_pointer_event(). */
typedef enum CapInkPointerSource {
    CAPINK_SOURCE_PEN = 0,
    CAPINK_SOURCE_TOUCH = 1,
    CAPINK_SOURCE_MOUSE = 2,
} CapInkPointerSource;

/** Pointer phase discriminants for capink_engine_pointer_event(). */
typedef enum CapInkPointerPhase {
    CAPINK_PHASE_DOWN = 0,
    CAPINK_PHASE_MOVE = 1,
    CAPINK_PHASE_UP = 2,
} CapInkPointerPhase;

/**
 * Tool IDs accepted by capink_engine_set_tool(). These values are the stable ABI and are NOT the
 * declaration order of the Rust core `ToolKind` (Line precedes Arrow there); never cast between them.
 * Enum-like parameters are int32_t so out-of-range C ints are rejected (-2), not truncated to a
 * valid value.
 */
typedef enum CapInkToolId {
    CAPINK_TOOL_PEN = 0,
    CAPINK_TOOL_HIGHLIGHTER = 1,
    CAPINK_TOOL_ERASER_STROKE = 2,
    CAPINK_TOOL_ERASER_AREA = 3,
    CAPINK_TOOL_ARROW = 4,
    CAPINK_TOOL_RECT = 5,
    CAPINK_TOOL_ELLIPSE = 6,
    CAPINK_TOOL_LINE = 7,
    CAPINK_TOOL_TEXT_BLOCK = 8,
    CAPINK_TOOL_STEP_BADGE = 9,
    CAPINK_TOOL_LASER = 10,
    CAPINK_TOOL_SPOTLIGHT = 11,
    CAPINK_TOOL_REDACT = 12,
} CapInkToolId;

/** Stroke styles accepted by capink_engine_set_stroke_style(). */
typedef enum CapInkStrokeStyle {
    CAPINK_STROKE_SOLID = 0,
    CAPINK_STROKE_DASHED = 1,
    CAPINK_STROKE_DOTTED = 2,
} CapInkStrokeStyle;

/** Board modes accepted by capink_engine_set_board_mode(). */
typedef enum CapInkBoardMode {
    CAPINK_BOARD_TRANSPARENT = 0,
    CAPINK_BOARD_WHITEBOARD = 1,
    CAPINK_BOARD_BLACKBOARD = 2,
    CAPINK_BOARD_FROZEN_SCREEN = 3,
    CAPINK_BOARD_CUSTOM_COLOR = 4,
} CapInkBoardMode;

/** Grid styles accepted by capink_engine_set_grid_style(). */
typedef enum CapInkGridStyle {
    CAPINK_GRID_BLANK = 0,
    CAPINK_GRID_DOTS = 1,
    CAPINK_GRID_RULED = 2,
    CAPINK_GRID_GRID = 3,
} CapInkGridStyle;

/** Returns the static NUL-terminated crate version string. */
const char *capink_version(void);

/**
 * Creates a new CapInkHandle for logical DIP dimensions (1..=16384) and DPI scale (0.25..=8.0).
 * Returns NULL on invalid dimensions/scale. Caller must free via capink_engine_free().
 */
CapInkHandle *capink_engine_new(uint32_t width_dip, uint32_t height_dip, float dpi_scale);

/**
 * Frees a handle previously returned by capink_engine_new(). Safe to pass NULL. A second free of
 * the same pointer (or a pointer this library never returned) is ignored. The handle must not be
 * in use by another thread, and its address may be reused by a later capink_engine_new().
 */
void capink_engine_free(CapInkHandle *handle);

/**
 * Feeds a normalized [0.0..1.0] pointer event.
 * Returns 1 if applied, 0 if ignored (palm rejection / click-through),
 * -1 on null handle / panic, -2 on invalid arguments.
 */
int32_t capink_engine_pointer_event(
    CapInkHandle *handle,
    int32_t source,
    uint8_t is_eraser_tip,
    int32_t phase,
    float nx,
    float ny,
    float pressure,
    float tilt_x,
    float tilt_y,
    uint64_t timestamp_us
);

/** Clears all items on the active board page. */
void capink_engine_clear(CapInkHandle *handle);

/** Undoes the last operation on the active page. Returns true if state changed. */
bool capink_engine_undo(CapInkHandle *handle);

/** Redoes the last undone operation on the active page. Returns true if state changed. */
bool capink_engine_redo(CapInkHandle *handle);

/** Sets the active tool (0..=12). Returns 0 on success, -1 on null/panic, -2 if invalid. */
int32_t capink_engine_set_tool(CapInkHandle *handle, int32_t tool_id);

/** Sets the active RGBA color. Returns 0 on success, -1 on null/panic. */
int32_t capink_engine_set_color(
    CapInkHandle *handle,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
);

/**
 * Sets base pen width (0.5..=64.0 DIP) and highlighter width (2.0..=128.0 DIP).
 * Returns 0 on success, -1 on null/panic, -2 on invalid/non-finite widths.
 */
int32_t capink_engine_set_pen_width(
    CapInkHandle *handle,
    float base_dip,
    float highlighter_dip
);

/**
 * Adjusts width (or Spotlight radius) for the active tool by delta_steps (-64.0..=64.0).
 * Returns 0 on success, -1 on null/panic, -2 on non-finite or out-of-range delta_steps.
 */
int32_t capink_engine_adjust_width(
    CapInkHandle *handle,
    float delta_steps
);

/**
 * Sets per-tool stroke width override (0.5..=128.0 DIP) for stroke/shape/annotation tools (0..=12 except 2,3,11).
 * Returns 0 on success, -1 on null/panic, -2 on invalid/unsupported tool_id or width.
 */
int32_t capink_engine_set_tool_width(
    CapInkHandle *handle,
    uint32_t tool_id,
    float width_dip
);

/**
 * Sets stroke style (0=Solid, 1=Dashed, 2=Dotted) and shape fill flag (0=unfilled, non-zero=filled).
 * Returns 0 on success, -1 on null/panic, -2 if style is invalid.
 */
int32_t capink_engine_set_stroke_style(
    CapInkHandle *handle,
    int32_t style,
    uint8_t shape_filled
);

/**
 * Toggles whether closed shapes (Rect/Ellipse) are filled.
 * Returns 1 if now filled, 0 if unfilled, -1 on null/panic.
 */
int32_t capink_engine_toggle_shape_filled(CapInkHandle *handle);

/**
 * Cycles stroke dash style (0=Solid -> 1=Dashed -> 2=Dotted -> 0=Solid).
 * Returns new style discriminant (0..=2), or -1 on null/panic.
 */
int32_t capink_engine_cycle_stroke_style(CapInkHandle *handle);

/**
 * Sets board mode (0=Transparent, 1=Whiteboard, 2=Blackboard, 3=FrozenScreen,
 * 4=CustomColor).
 * Returns 0 on success, -1 on null/panic, -2 if mode is invalid.
 */
int32_t capink_engine_set_board_mode(CapInkHandle *handle, int32_t mode);

/**
 * Sets grid style (0=Blank, 1=Dots, 2=Ruled, 3=Grid).
 * Returns 0 on success, -1 on null/panic, -2 if grid is invalid.
 */
int32_t capink_engine_set_grid_style(CapInkHandle *handle, int32_t grid);

/** Adds a new page and switches to it. Returns the new page index, or SIZE_MAX on error. */
size_t capink_engine_add_page(CapInkHandle *handle);

/** Switches to the specified page index. Returns false if handle is NULL or index is invalid. */
bool capink_engine_switch_page(CapInkHandle *handle, size_t index);

/** Advances to the next page if available. */
bool capink_engine_next_page(CapInkHandle *handle);

/** Moves to the previous page if available. */
bool capink_engine_prev_page(CapInkHandle *handle);

/** Returns the number of pages in the deck (0 on NULL). */
size_t capink_engine_page_count(const CapInkHandle *handle);

/** Returns the active page index (SIZE_MAX on NULL). */
size_t capink_engine_active_page_index(const CapInkHandle *handle);

/**
 * Exports the active board document as a NUL-terminated JSON string.
 * Caller must free via capink_string_free().
 */
char *capink_engine_export_json(const CapInkHandle *handle);

/**
 * Loads a NUL-terminated UTF-8 BoardDocument JSON string into the active page.
 * Returns 0 on success, -1 on null/panic, -2 on invalid UTF-8 or malformed JSON.
 */
int32_t capink_engine_load_json(CapInkHandle *handle, const char *json_utf8);

/**
 * Exports the entire multi-page deck as PDF 1.4 bytes.
 * Writes byte length to *out_len; caller must free returned pointer via capink_bytes_free().
 */
uint8_t *capink_engine_export_pdf(const CapInkHandle *handle, size_t *out_len);

/**
 * Frees a byte buffer previously returned by capink_engine_export_pdf(). Safe to pass NULL.
 * The allocation length is tracked internally: `len` is ignored (kept for source compatibility),
 * and an unknown or already freed pointer is a no-op.
 */
void capink_bytes_free(uint8_t *ptr, size_t len);

/** Frees a C string previously returned by capink_engine_export_json(). Safe to pass NULL. */
void capink_string_free(char *ptr);

/**
 * Enables (!= 0) or disables (0) click-through passthrough mode.
 * Returns 0 on success, -1 on null/panic.
 */
int32_t capink_engine_set_click_through(CapInkHandle *handle, uint8_t enabled);

/**
 * Enables (!= 0) or disables (0) fading ink mode.
 * Returns 0 on success, -1 on null/panic.
 */
int32_t capink_engine_set_fading_ink(CapInkHandle *handle, uint8_t enabled);

/** Advances fading ink animations. Returns true if visual output changed. */
bool capink_engine_tick(CapInkHandle *handle, uint64_t now_us);

/**
 * Updates stylus proximity state (0=out, non-zero=in) for palm rejection.
 * Returns 0 on success, -1 on null/panic.
 */
int32_t capink_engine_set_pen_proximity(
    CapInkHandle *handle,
    uint8_t in_proximity,
    uint64_t timestamp_us
);

/**
 * Resizes the engine surface dimensions (1..=16384 DIP) and DPI scale (0.25..=8.0).
 * Returns 0 on success, -1 on null/panic, -2 on invalid arguments.
 */
int32_t capink_engine_resize(
    CapInkHandle *handle,
    uint32_t width_dip,
    uint32_t height_dip,
    float dpi_scale
);

/**
 * Sets zoom scale (> 0.0, clamped to 1.0..=8.0) and normalized zoom center (cx, cy).
 * Returns 0 on success, -1 on null/panic, -2 on non-finite floats or scale <= 0.0.
 */
int32_t capink_engine_set_zoom(CapInkHandle *handle, float scale, float cx, float cy);

/**
 * Toggles the presenter break timer visibility/running state.
 * Returns 1 if visible & running, 0 if hidden, -1 on null/panic.
 */
int32_t capink_engine_toggle_timer(CapInkHandle *handle);

/**
 * Adjusts the presenter break timer by delta_secs seconds (clamped to 10..=5999s).
 * Returns new timer duration in seconds, or -1 on null/panic.
 */
int32_t capink_engine_adjust_timer_secs(CapInkHandle *handle, int32_t delta_secs);

/**
 * Resets and starts the presenter break timer from its configured duration.
 * Returns duration in seconds, or -1 on null/panic.
 */
int32_t capink_engine_reset_timer(CapInkHandle *handle);

/**
 * Toggles the magnifier loupe lens.
 * Returns 1 if enabled, 0 if disabled, -1 on null/panic.
 */
int32_t capink_engine_toggle_loupe(CapInkHandle *handle);

/**
 * Toggles dynamic Rainbow Ink stroke cycling.
 * Returns 1 if enabled, 0 if disabled, -1 on null/panic.
 */
int32_t capink_engine_toggle_rainbow_ink(CapInkHandle *handle);

/**
 * Verifies an offline CAPINK1.* license token against a 32-byte Ed25519 public key.
 * Returns true if valid and not expired beyond the offline grace window.
 */
bool capink_verify_license(
    const char *token_utf8,
    const uint8_t *pubkey_32,
    uint64_t now_unix
);

#ifdef __cplusplus
}
#endif

#endif /* CAPINK_H */
