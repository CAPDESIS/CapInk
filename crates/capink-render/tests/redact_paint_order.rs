//! Privacy Redact on screen: the mosaic hides what was drawn before it and nothing drawn after.

use capink_core::model::{BoardMode, MonitorId, MonitorRect, PointSample, ToolKind};
use capink_core::{CapInkEngine, EngineConfig, PenButton, PointerPhase, PointerSource};
use capink_render::SoftwareTiledRenderer;

fn engine() -> CapInkEngine {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
    let mut eng = CapInkEngine::new(mon, EngineConfig::default());
    eng.set_board_mode(BoardMode::Blackboard);
    eng
}

fn send(eng: &mut CapInkEngine, tool: ToolKind, phase: PointerPhase, at: (f32, f32), t: u64) {
    eng.active_tool = tool;
    eng.handle_pointer(
        PointerSource::Mouse,
        PenButton::Primary,
        phase,
        PointSample::new(at.0, at.1, 0.5, t),
    );
}

fn redact(eng: &mut CapInkEngine) {
    send(
        eng,
        ToolKind::Redact,
        PointerPhase::Down,
        (0.2, 0.2),
        20_000,
    );
    send(eng, ToolKind::Redact, PointerPhase::Up, (0.8, 0.8), 21_000);
}

fn secrets(eng: &mut CapInkEngine) {
    eng.tick(5_000);
    eng.add_text_block((0.3, 0.35), 24.0, "SECRETO".to_owned());
    send(
        eng,
        ToolKind::StepBadge,
        PointerPhase::Down,
        (0.5, 0.65),
        6_000,
    );
}

/// Pixels well inside the Redact block.
fn covered_pixels(mut eng: CapInkEngine) -> Vec<u8> {
    let mut renderer = SoftwareTiledRenderer::new(256, 256);
    eng.mark_all_dirty();
    renderer.render_incremental(&mut eng);
    (60..196)
        .flat_map(|y| {
            let row = y * 256 * 4;
            renderer.rgba_buf[row + 60 * 4..row + 196 * 4].to_vec()
        })
        .collect()
}

#[test]
fn redact_paints_over_earlier_text_and_step_badges() {
    let mut only_redact = engine();
    redact(&mut only_redact);
    let mut with_secrets = engine();
    secrets(&mut with_secrets);
    redact(&mut with_secrets);

    assert!(covered_pixels(with_secrets) == covered_pixels(only_redact));
}

#[test]
fn redact_preview_already_hides_earlier_text_while_dragging() {
    let drag = |eng: &mut CapInkEngine| {
        send(
            eng,
            ToolKind::Redact,
            PointerPhase::Down,
            (0.2, 0.2),
            20_000,
        );
        send(
            eng,
            ToolKind::Redact,
            PointerPhase::Move,
            (0.8, 0.8),
            21_000,
        );
    };
    let mut only_redact = engine();
    drag(&mut only_redact);
    let mut with_secrets = engine();
    secrets(&mut with_secrets);
    drag(&mut with_secrets);

    assert!(covered_pixels(with_secrets) == covered_pixels(only_redact));
}

#[test]
fn redact_stays_underneath_ink_drawn_after_it() {
    let mut only_redact = engine();
    redact(&mut only_redact);
    let base = covered_pixels(only_redact);

    let mut with_note = engine();
    redact(&mut with_note);
    send(
        &mut with_note,
        ToolKind::Pen,
        PointerPhase::Down,
        (0.3, 0.5),
        30_000,
    );
    send(
        &mut with_note,
        ToolKind::Pen,
        PointerPhase::Up,
        (0.7, 0.5),
        31_000,
    );

    assert!(covered_pixels(with_note) != base);
}
