//! Privacy Redact on screen: the mosaic hides what was drawn before it and nothing drawn after,
//! and the PDF drops the text the CPU renderer shows under it.

use capink_core::model::{
    BoardMode, ColorRgba, MonitorId, MonitorRect, PointSample, ShapeItem, ShapeKind, ToolKind,
};
use capink_core::{
    CapInkEngine, EngineConfig, PenButton, PointerPhase, PointerSource, export_board_to_pdf,
};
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

const INK: ColorRgba = ColorRgba::new(255, 0, 0, 255);
/// Fixed glyph color of fenced code.
const CODE_INK: [u8; 4] = [230, 237, 243, 255];

fn text_board(dpi: f32, size: f32, markdown: &str) -> CapInkEngine {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, dpi).unwrap();
    let mut eng = CapInkEngine::new(mon, EngineConfig::default());
    eng.active_color = INK;
    eng.add_text_block((0.1, 0.1), size, markdown.to_owned());
    eng
}

/// Pixel box `[left, top, right, bottom]` of the glyphs the CPU renderer draws.
fn glyph_box(mut eng: CapInkEngine) -> [usize; 4] {
    let width = eng.doc.monitor.physical_width() as usize;
    let mut renderer = SoftwareTiledRenderer::new(1, 1);
    eng.mark_all_dirty();
    renderer.render_incremental(&mut eng);
    let mut found = [usize::MAX, usize::MAX, 0, 0];
    for (i, px) in renderer.rgba_buf.as_chunks::<4>().0.iter().enumerate() {
        if *px == [INK.r, INK.g, INK.b, INK.a] || *px == CODE_INK {
            let (x, y) = (i % width, i / width);
            found = [
                found[0].min(x),
                found[1].min(y),
                found[2].max(x + 1),
                found[3].max(y + 1),
            ];
        }
    }
    found
}

#[test]
fn redact_over_the_end_of_a_line_the_cpu_renderer_draws_removes_it_from_the_pdf() {
    let many_lines: String = (1..16).map(|n| format!("line {n}\n")).collect();
    // (dpi, font size, what stays visible, what gets covered, closing markdown)
    let cases = [
        (1.0, 18.0, "db password prod: ".to_owned(), "hunter2", ""),
        (1.0, 18.0, "- db password prod: ".to_owned(), "hunter2", ""),
        (
            1.0,
            18.0,
            "### token de acceso del servidor de produccion: ".to_owned(),
            "12345678",
            "",
        ),
        (
            1.0,
            18.0,
            "```\ndb password prod: ".to_owned(),
            "hunter2",
            "\n```",
        ),
        (
            1.5,
            18.0,
            "token del servidor de produccion: ".to_owned(),
            "12345678",
            "",
        ),
        // At this size the CPU renderer packs lines tighter than the other renderers.
        (1.0, 17.4, format!("{many_lines}key: "), "hunter2", ""),
    ];
    for (dpi, size, visible, secret, close) in cases {
        let markdown = format!("{visible}{secret}{close}");
        let full = text_board(dpi, size, &markdown);
        let mut doc = full.doc.clone();
        let all = glyph_box(full);
        let (width, height) = (
            doc.monitor.physical_width() as f32,
            doc.monitor.physical_height() as f32,
        );
        assert!(
            String::from_utf8_lossy(&export_board_to_pdf(&doc, 1920.0, 1080.0)).contains(secret)
        );

        // Only the covered word, on the last line: from just past what stays to the last glyph.
        let last_line = all[3] - (7.0 * (size * dpi / 7.0).round()) as usize;
        let prefix = visible.rsplit('\n').next().unwrap_or_default();
        let start = glyph_box(text_board(dpi, size, prefix))[2];
        doc.shapes.push(ShapeItem {
            id: 1_000,
            kind: ShapeKind::Redact,
            start: ((start + 4) as f32 / width, (last_line + 1) as f32 / height),
            end: ((all[2] + 4) as f32 / width, (all[3] + 1) as f32 / height),
            created_at_us: 1,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 1920.0, 1080.0);
        assert!(
            !String::from_utf8_lossy(&pdf).contains(secret),
            "{markdown:?} at dpi {dpi}: covered text is in the file"
        );
    }
}
