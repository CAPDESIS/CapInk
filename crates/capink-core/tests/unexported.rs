//! What the exit warning stands on (#38): annotations live only in memory, so closing must be able
//! to tell whether any of them is missing from every exported file.

use capink_core::model::{MonitorId, MonitorRect, PointSample, ToolKind};
use capink_core::{CapInkEngine, EngineConfig, PenButton, PointerPhase, PointerSource};

fn engine() -> CapInkEngine {
    let monitor = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
    CapInkEngine::new(monitor, EngineConfig::default())
}

fn draw(engine: &mut CapInkEngine, y: f32, at_us: u64) {
    engine.set_active_tool(ToolKind::Pen);
    for (phase, x, t) in [
        (PointerPhase::Down, 0.1, at_us),
        (PointerPhase::Move, 0.3, at_us + 8_000),
        (PointerPhase::Up, 0.5, at_us + 16_000),
    ] {
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            phase,
            PointSample::new(x, y, 0.5, t),
        );
    }
}

/// What a successful PDF export records.
fn export_all(engine: &mut CapInkEngine) {
    for doc in engine.export_deck_pages() {
        engine.mark_exported(&doc);
    }
}

#[test]
fn an_empty_board_loses_nothing_and_a_new_stroke_does() {
    let mut engine = engine();
    assert!(!engine.has_unexported_annotations());
    draw(&mut engine, 0.2, 1_000_000);
    assert!(engine.has_unexported_annotations());
}

#[test]
fn exporting_clears_the_warning_until_something_new_is_drawn() {
    let mut engine = engine();
    draw(&mut engine, 0.2, 1_000_000);
    export_all(&mut engine);
    assert!(!engine.has_unexported_annotations());
    draw(&mut engine, 0.4, 2_000_000);
    assert!(engine.has_unexported_annotations());
    // Undoing back to what the file holds leaves nothing to lose.
    assert!(engine.undo());
    assert!(!engine.has_unexported_annotations());
}

#[test]
fn removing_exported_ink_does_not_warn() {
    let mut engine = engine();
    draw(&mut engine, 0.2, 1_000_000);
    draw(&mut engine, 0.4, 2_000_000);
    export_all(&mut engine);
    assert!(engine.undo());
    assert!(!engine.has_unexported_annotations());
    engine.clear();
    assert!(!engine.has_unexported_annotations());
}

#[test]
fn a_page_that_is_not_on_screen_still_counts() {
    let mut engine = engine();
    draw(&mut engine, 0.2, 1_000_000);
    assert_eq!(engine.add_page(), 1);
    assert!(!engine.has_any_annotations(), "the new page is blank");
    assert!(engine.has_unexported_annotations());

    // A PNG of the visible page does not cover the other one.
    draw(&mut engine, 0.4, 2_000_000);
    let visible = engine.doc.clone();
    engine.mark_exported(&visible);
    assert!(engine.has_unexported_annotations());

    export_all(&mut engine);
    assert!(!engine.has_unexported_annotations());
    assert!(engine.switch_page(0));
    assert!(!engine.has_unexported_annotations());
}

#[test]
fn text_being_typed_counts_and_fading_ink_does_not() {
    let mut engine = engine();
    engine.begin_text_edit((0.5, 0.5));
    assert!(!engine.has_unexported_annotations(), "an empty text box");
    engine.text_insert_str("homework");
    assert!(engine.has_unexported_annotations());
    engine.cancel_text_edit();

    engine.fading_ink_enabled = true;
    draw(&mut engine, 0.2, 1_000_000);
    assert!(engine.has_any_annotations());
    assert!(!engine.has_unexported_annotations());
}

#[test]
fn a_text_edited_after_the_export_warns_again() {
    let mut engine = engine();
    engine.add_text_block((0.2, 0.2), 18.0, "draft".to_owned());
    export_all(&mut engine);
    assert!(engine.begin_reedit_text_at((0.21, 0.21)));
    engine.text_insert_str(" final");
    assert!(engine.commit_text_edit());
    assert!(engine.has_unexported_annotations());
}

/// Extends the only text of the page, keeping its id.
fn extend_text(engine: &mut CapInkEngine) {
    assert!(engine.begin_reedit_text_at((0.21, 0.21)));
    engine.text_insert_str(" final");
    assert!(engine.commit_text_edit());
}

/// The file is written on another thread from a copy, and is marked when the write ends.
#[test]
fn a_text_edited_while_the_file_is_written_still_warns() {
    for leave_page in [false, true] {
        let mut engine = engine();
        engine.add_text_block((0.2, 0.2), 18.0, "draft".to_owned());
        let written = engine.export_deck_pages();
        extend_text(&mut engine);
        if leave_page {
            assert_eq!(engine.add_page(), 1);
        }
        for doc in &written {
            engine.mark_exported(doc);
        }
        assert!(
            engine.has_unexported_annotations(),
            "left the page: {leave_page}"
        );
    }
}

#[test]
fn only_a_text_as_some_file_holds_it_counts_as_exported() {
    let mut engine = engine();
    engine.add_text_block((0.2, 0.2), 18.0, "draft".to_owned());
    extend_text(&mut engine);
    assert!(engine.undo());
    export_all(&mut engine);
    assert!(!engine.has_unexported_annotations());

    assert!(engine.redo(), "back to a version that no file holds");
    assert!(engine.has_unexported_annotations());
    export_all(&mut engine);
    assert!(engine.undo(), "back to a version that the first file holds");
    assert!(!engine.has_unexported_annotations());

    // Only the look changes.
    assert!(engine.begin_reedit_text_at((0.21, 0.21)));
    engine.set_text_bold(true);
    assert!(engine.commit_text_edit());
    assert!(engine.has_unexported_annotations());
}

#[test]
fn loading_a_board_forgets_what_was_exported() {
    let mut engine = engine();
    draw(&mut engine, 0.2, 1_000_000);
    let other = engine.save_json().unwrap().replace("0.1", "0.15");
    export_all(&mut engine);
    engine.load_json(&other).unwrap();
    assert!(engine.has_unexported_annotations());
}
