//! Privacy Redact in the exported PDF: what a Redact covers must not be in the file, and what was
//! added after it stays on top. Page and monitor are 1000x500, so `(x, y)` lands on
//! `(x * 1000, 500 - y * 500)`.

use capink_core::model::{
    BoardDocument, ColorRgba, MonitorId, MonitorRect, PointSample, ShapeItem, ShapeKind,
    StepBadgeItem, Stroke, TextItem, ToolKind,
};
use capink_core::{
    CapInkEngine, EngineConfig, PenButton, PointerPhase, PointerSource, export_board_to_pdf,
};

const REDACT_FILL: &str = "0.12 0.16 0.23 rg";

fn monitor() -> MonitorRect {
    MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap()
}

fn export(doc: &BoardDocument) -> String {
    String::from_utf8_lossy(&export_board_to_pdf(doc, 1000.0, 500.0)).into_owned()
}

fn stroke(id: u64, points: &[(f32, f32)]) -> Stroke {
    Stroke {
        id,
        points: points
            .iter()
            .map(|&(x, y)| PointSample::new(x, y, 0.5, id * 1_000))
            .collect(),
        created_at_us: id * 1_000,
        ..Default::default()
    }
}

fn shape(id: u64, kind: ShapeKind, start: (f32, f32), end: (f32, f32)) -> ShapeItem {
    ShapeItem {
        id,
        kind,
        start,
        end,
        created_at_us: id * 1_000,
        ..Default::default()
    }
}

fn text(id: u64, pos: (f32, f32), markdown: &str) -> TextItem {
    TextItem {
        id,
        pos,
        markdown: markdown.to_owned(),
        created_at_us: id * 1_000,
        ..Default::default()
    }
}

/// End points of every `m` and `l` path operator.
fn path_points(pdf: &str) -> Vec<(f32, f32)> {
    let tokens: Vec<&str> = pdf.split_whitespace().collect();
    tokens
        .windows(3)
        .filter(|w| w[2] == "m" || w[2] == "l")
        .filter_map(|w| Some((w[0].parse().ok()?, w[1].parse().ok()?)))
        .collect()
}

/// Every `x y w h re` rectangle.
fn rects(pdf: &str) -> Vec<[f32; 4]> {
    let tokens: Vec<&str> = pdf.split_whitespace().collect();
    tokens
        .windows(5)
        .filter(|w| w[4] == "re")
        .filter_map(|w| {
            Some([
                w[0].parse().ok()?,
                w[1].parse().ok()?,
                w[2].parse().ok()?,
                w[3].parse().ok()?,
            ])
        })
        .collect()
}

fn drag(engine: &mut CapInkEngine, tool: ToolKind, from: (f32, f32), to: (f32, f32), at: u64) {
    engine.active_tool = tool;
    for (phase, (x, y), t) in [
        (PointerPhase::Down, from, at),
        (PointerPhase::Up, to, at + 500),
    ] {
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            phase,
            PointSample::new(x, y, 0.5, t),
        );
    }
}

#[test]
fn redact_keeps_covered_stroke_points_and_text_out_of_the_pdf() {
    let mut doc = BoardDocument::new(monitor());
    doc.strokes.push(stroke(
        1,
        &[(0.1, 0.5), (0.3, 0.5), (0.5, 0.5), (0.7, 0.5), (0.9, 0.5)],
    ));
    doc.strokes.push(stroke(2, &[(0.45, 0.55), (0.55, 0.55)]));
    doc.texts.push(text(3, (0.42, 0.44), "SECRETO"));
    doc.texts
        .push(text(4, (0.1, 0.1), "visible line\ntoken SECRETO2"));
    doc.shapes
        .push(shape(5, ShapeKind::Redact, (0.4, 0.4), (0.6, 0.6)));
    // Reaches only the second line of the text above.
    doc.shapes
        .push(shape(6, ShapeKind::Redact, (0.05, 0.17), (0.3, 0.2)));

    let pdf = export(&doc);

    assert!(!pdf.contains("SECRETO"), "covered text is in the file");
    assert!(pdf.contains("(visible line) Tj"));
    assert!(!pdf.contains("500.00 250.00"), "covered stroke point");
    assert!(!pdf.contains("450.00 225.00") && !pdf.contains("550.00 225.00"));
    let points = path_points(&pdf);
    assert!(
        !points
            .iter()
            .any(|&(x, y)| (400.0..=600.0).contains(&x) && (200.0..=300.0).contains(&y)),
        "a path point is inside the Redact: {points:?}"
    );
    // What sticks out on both sides survives.
    for kept in [
        (100.0, 250.0),
        (300.0, 250.0),
        (700.0, 250.0),
        (900.0, 250.0),
    ] {
        assert!(points.contains(&kept), "{kept:?} missing in {points:?}");
    }
    assert!(pdf.contains("400.00 200.00 200.00 100.00 re f"));
}

#[test]
fn redact_cuts_or_removes_covered_shapes_and_step_badges() {
    let mut doc = BoardDocument::new(monitor());
    doc.shapes
        .push(shape(1, ShapeKind::Line, (0.1, 0.42), (0.9, 0.42)));
    doc.shapes
        .push(shape(2, ShapeKind::Arrow, (0.1, 0.45), (0.5, 0.45)));
    doc.shapes
        .push(shape(3, ShapeKind::Arrow, (0.3, 0.58), (0.9, 0.58)));
    doc.shapes
        .push(shape(4, ShapeKind::Rect, (0.3, 0.5), (0.5, 0.7)));
    let mut filled = shape(5, ShapeKind::Rect, (0.55, 0.3), (0.65, 0.5));
    filled.filled = true;
    doc.shapes.push(filled);
    doc.shapes
        .push(shape(6, ShapeKind::Ellipse, (0.55, 0.45), (0.75, 0.65)));
    doc.shapes
        .push(shape(7, ShapeKind::Rect, (0.8, 0.1), (0.9, 0.2)));
    // Circles the Redact without touching it.
    doc.shapes
        .push(shape(8, ShapeKind::Ellipse, (0.2, 0.1), (0.8, 0.9)));
    doc.steps.push(StepBadgeItem {
        id: 9,
        number: 7,
        pos: (0.5, 0.5),
        created_at_us: 9_000,
        ..Default::default()
    });
    // Shaft and tip stay 5 pt left of the block; only one leg of the head reaches into it.
    doc.shapes
        .push(shape(10, ShapeKind::Arrow, (0.395, 0.9), (0.395, 0.5)));
    doc.shapes
        .push(shape(11, ShapeKind::Redact, (0.4, 0.4), (0.6, 0.6)));

    let pdf = export(&doc);

    assert!(!pdf.contains("(7) Tj"), "covered badge number");
    assert!(
        pdf.contains("395.00 50.00 m 395.00 250.00 l S"),
        "the shaft beside the block stays"
    );
    let points = path_points(&pdf);
    assert!(
        !points
            .iter()
            .any(|&(x, y)| (400.0..=600.0).contains(&x) && (200.0..=300.0).contains(&y)),
        "a path point is inside the Redact: {points:?}"
    );
    let inside: Vec<[f32; 4]> = rects(&pdf)
        .into_iter()
        .filter(|&[x, y, w, h]| x < 600.0 && x + w > 400.0 && y < 300.0 && y + h > 200.0)
        .collect();
    assert_eq!(
        inside,
        vec![[400.0, 200.0, 200.0, 100.0]],
        "only the Redact"
    );
    // Untouched shapes keep their own operators; the far half of the crossing arrow keeps its head.
    assert!(pdf.contains("800.00 400.00 100.00 50.00 re S"));
    assert!(pdf.contains("800.00 250.00 m") || points.contains(&(900.0, 210.0)));
    assert!(pdf.contains(" c "), "the ring around the Redact stays");
    assert_eq!(pdf.matches("900.00 210.00 l").count(), 2, "shaft and head");
    assert!(!pdf.contains("500.00 275.00"), "covered arrow tip");
}

#[test]
fn redact_hides_earlier_engine_content_and_leaves_later_content_on_top() {
    let mut engine = CapInkEngine::new(monitor(), EngineConfig::default());
    drag(&mut engine, ToolKind::Pen, (0.45, 0.5), (0.55, 0.5), 10_000);
    engine.add_text_block((0.42, 0.44), 18.0, "ANTES".to_owned());
    drag(
        &mut engine,
        ToolKind::Redact,
        (0.4, 0.4),
        (0.6, 0.6),
        20_000,
    );
    drag(
        &mut engine,
        ToolKind::Line,
        (0.3, 0.52),
        (0.7, 0.52),
        30_000,
    );
    drag(
        &mut engine,
        ToolKind::Pen,
        (0.45, 0.55),
        (0.55, 0.55),
        40_000,
    );
    engine.add_text_block((0.42, 0.44), 18.0, "DESPUES".to_owned());

    let pdf = export(&engine.doc);

    assert!(!pdf.contains("ANTES"));
    assert!(!pdf.contains("450.00 250.00"), "covered stroke");
    let redact = pdf.find(REDACT_FILL).expect("redact block");
    let later = &pdf[redact..];
    assert!(later.contains("(DESPUES) Tj"));
    assert!(later.contains("450.00 225.00"), "later stroke stays on top");
    assert!(later.contains("300.00 240.00 m 700.00 240.00 l S"));
}

#[test]
fn redact_drawn_after_reopening_a_board_covers_content_with_later_timestamps() {
    // Timestamps come from a per-boot clock: a board saved yesterday can carry larger ones.
    let mut saved = BoardDocument::new(monitor());
    saved.strokes.push(stroke(1, &[(0.45, 0.5), (0.55, 0.5)]));
    saved.strokes[0].created_at_us = 9_000_000_000;
    let mut note = text(2, (0.42, 0.44), "SECRETO");
    note.created_at_us = 9_000_000_000;
    saved.texts.push(note);

    let mut engine = CapInkEngine::new(monitor(), EngineConfig::default());
    engine
        .load_json(&serde_json::to_string(&saved).unwrap())
        .unwrap();
    drag(&mut engine, ToolKind::Redact, (0.4, 0.4), (0.6, 0.6), 5_000);

    let pdf = export(&engine.doc);
    assert!(!pdf.contains("SECRETO") && !pdf.contains("450.00 250.00"));
}

#[test]
fn redact_treats_items_without_a_creation_time_as_older() {
    let mut doc = BoardDocument::new(monitor());
    doc.shapes
        .push(shape(1, ShapeKind::Redact, (0.4, 0.4), (0.6, 0.6)));
    let mut note = text(2, (0.42, 0.44), "SECRETO");
    note.created_at_us = 0;
    doc.texts.push(note);

    assert!(!export(&doc).contains("SECRETO"));
}

#[test]
fn redact_still_covers_after_duplicate_ids_are_repaired_on_load() {
    let mut saved = BoardDocument::new(monitor());
    saved
        .shapes
        .push(shape(1, ShapeKind::Redact, (0.4, 0.4), (0.6, 0.6)));
    saved.texts.push(text(1, (0.42, 0.44), "SECRETO"));
    saved.texts.push(text(1, (0.42, 0.46), "SECRETO2"));

    let mut engine = CapInkEngine::new(monitor(), EngineConfig::default());
    engine
        .load_json(&serde_json::to_string(&saved).unwrap())
        .unwrap();

    assert!(!export(&engine.doc).contains("SECRETO"));
}

#[test]
fn redact_below_the_wrapped_part_of_a_long_line_removes_the_line() {
    // Direct2D wraps at the screen edge, so the tail shows under the first row on screen.
    let mut doc = BoardDocument::new(monitor());
    doc.texts.push(text(1, (0.5, 0.1), &"clave".repeat(16)));
    let mut redact = shape(2, ShapeKind::Redact, (0.55, 0.16), (0.6, 0.2));
    redact.color = ColorRgba::INK_BLACK;
    doc.shapes.push(redact);

    assert!(!export(&doc).contains("claveclave"));
}
