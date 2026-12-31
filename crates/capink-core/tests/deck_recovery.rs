//! Behavioral regression tests for multi-page deck serialization and atomic binary crash-recovery
//! snapshots (`Refs #38`). Default `auto_save_sessions` stays `false` until the maintainer
//! changes that product policy.

use capink_core::config::AppConfig;
use capink_core::model::{
    BoardDeck, BoardDocument, MonitorId, MonitorRect, PointSample, ShapeKind, ToolKind,
};
use capink_core::recovery::{
    CrashRecovery, MAX_RECOVERY_BYTES, RECOVERY_FILE_NAME, RecoveryError, clear_recovery,
    load_recovery, recovery_path_for_config, save_recovery_atomic,
};
use capink_core::{CapInkEngine, EngineConfig, PenButton, PointerPhase, PointerSource};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn monitor() -> MonitorRect {
    MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap()
}

fn engine() -> CapInkEngine {
    CapInkEngine::new(monitor(), EngineConfig::default())
}

fn draw_stroke(engine: &mut CapInkEngine, y: f32, at_us: u64) {
    engine.set_active_tool(ToolKind::Pen);
    for (phase, x, t) in [
        (PointerPhase::Down, 0.1, at_us),
        (PointerPhase::Move, 0.35, at_us + 8_000),
        (PointerPhase::Up, 0.6, at_us + 16_000),
    ] {
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            phase,
            PointSample::new(x, y, 0.5, t),
        );
    }
}

fn scratch_dir(tag: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "capink-deck-recovery-{tag}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn auto_save_sessions_default_remains_opt_in() {
    assert!(!AppConfig::default().canvas.auto_save_sessions);
}

#[test]
fn recovery_path_sits_beside_config_file() {
    let cfg = PathBuf::from("/tmp/capink-profile/config.json");
    assert_eq!(
        recovery_path_for_config(&cfg),
        PathBuf::from(format!("/tmp/capink-profile/{RECOVERY_FILE_NAME}"))
    );
    assert_eq!(
        recovery_path_for_config(PathBuf::from("config.json").as_path()),
        PathBuf::from(RECOVERY_FILE_NAME)
    );
}

#[test]
fn save_and_load_recovery_roundtrip_all_pages_and_preserve_unexported_warning() {
    let dir = scratch_dir("roundtrip");
    let nested = dir.join("state");
    let path = nested.join(RECOVERY_FILE_NAME);

    let mut original = engine();
    draw_stroke(&mut original, 0.2, 1_000_000);
    original.add_text_block((0.2, 0.5), 20.0, "page one".to_owned());
    assert_eq!(original.add_page(), 1);
    draw_stroke(&mut original, 0.4, 2_000_000);
    original.add_text_block((0.3, 0.6), 18.0, "page two".to_owned());
    // Save while page 0 is active so active_page_index restoration is actually exercised.
    assert!(original.switch_page(0));
    // Mark exported in the original engine; a recovered copy must still warn until re-exported.
    for doc in original.export_deck_pages() {
        original.mark_exported(&doc);
    }
    assert!(!original.has_unexported_annotations());

    save_recovery_atomic(&original, &path).unwrap();
    assert!(path.is_file());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(&nested).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "new recovery dir must be owner-only");
        assert_eq!(file_mode, 0o600, "recovery file must be owner-only");
    }

    let mut restored = engine();
    assert!(load_recovery(&mut restored, &path).unwrap());
    assert_eq!(restored.page_count(), 2);
    assert_eq!(restored.active_page_index(), 0);
    assert_eq!(restored.doc.strokes.len(), 1);
    assert_eq!(restored.doc.texts.len(), 1);
    assert_eq!(restored.doc.texts[0].markdown, "page one");
    assert!(restored.has_unexported_annotations());

    assert!(restored.switch_page(1));
    assert_eq!(restored.doc.strokes.len(), 1);
    assert_eq!(restored.doc.texts.len(), 1);
    assert_eq!(restored.doc.texts[0].markdown, "page two");

    // New items allocated after restore must not collide with recovered ids.
    let existing_max = restored
        .export_deck_pages()
        .into_iter()
        .flat_map(|p| {
            p.strokes
                .into_iter()
                .map(|s| s.id)
                .chain(p.texts.into_iter().map(|t| t.id))
        })
        .max()
        .unwrap();
    draw_stroke(&mut restored, 0.75, 3_000_000);
    assert!(restored.doc.strokes.last().unwrap().id > existing_max);

    clear_recovery(&path).unwrap();
    assert!(!path.exists());
    // Clearing again when absent is a clean no-op.
    clear_recovery(&path).unwrap();
    assert!(!load_recovery(&mut restored, &path).unwrap());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_deck_json_repairs_cross_page_duplicate_ids_and_keeps_redacts_last() {
    let mut source = engine();
    draw_stroke(&mut source, 0.2, 1_000_000);
    source.set_active_tool(ToolKind::Redact);
    source.handle_pointer(
        PointerSource::Mouse,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.1, 0.1, 0.5, 1_100_000),
    );
    source.handle_pointer(
        PointerSource::Mouse,
        PenButton::Primary,
        PointerPhase::Up,
        PointSample::new(0.4, 0.3, 0.5, 1_120_000),
    );
    assert_eq!(source.add_page(), 1);
    draw_stroke(&mut source, 0.5, 2_000_000);

    let mut deck = source.export_deck("collision");
    // Force identical stroke id across page 0 and page 1.
    deck.pages[1].strokes[0].id = deck.pages[0].strokes[0].id;
    let raw = serde_json::to_string(&deck).unwrap();

    let mut restored = engine();
    restored.load_deck_json(&raw).unwrap();
    let pages = restored.export_deck_pages();
    assert_ne!(pages[0].strokes[0].id, pages[1].strokes[0].id);

    let redact = pages[0]
        .shapes
        .iter()
        .find(|s| s.kind == ShapeKind::Redact)
        .expect("redact shape preserved");
    assert!(
        redact.id > pages[0].strokes[0].id,
        "redact must stay above earlier strokes after cross-page id repair"
    );

    // Exporting page 0 alone must NOT silence the unexported warning for page 1.
    restored.mark_exported(&pages[0]);
    assert!(restored.has_unexported_annotations());
    restored.mark_exported(&pages[1]);
    assert!(!restored.has_unexported_annotations());
}

#[test]
fn load_deck_json_rejects_invalid_decks_without_mutating_live_engine() {
    let mut live = engine();
    draw_stroke(&mut live, 0.3, 1_000_000);
    live.add_text_block((0.2, 0.2), 18.0, "keep me".to_owned());
    let expected_page = live.doc.clone();

    // 1. Unsupported schema version.
    let mut bad_schema = BoardDeck::new("future", vec![BoardDocument::new(monitor())]);
    bad_schema.schema_version = BoardDeck::CURRENT_SCHEMA_VERSION + 1;
    assert!(
        live.load_deck_json(&serde_json::to_string(&bad_schema).unwrap())
            .is_err()
    );

    // 2. Empty pages list.
    let empty_deck = BoardDeck::new("empty", vec![]);
    assert!(
        live.load_deck_json(&serde_json::to_string(&empty_deck).unwrap())
            .is_err()
    );

    // 3. Out-of-range active_page_index.
    let mut bad_idx = BoardDeck::new("oob", vec![BoardDocument::new(monitor())]);
    bad_idx.active_page_index = 2;
    assert!(
        live.load_deck_json(&serde_json::to_string(&bad_idx).unwrap())
            .is_err()
    );

    // 4. Too many pages.
    let too_many = BoardDeck::new(
        "huge",
        vec![BoardDocument::new(monitor()); capink_core::engine::MAX_PAGES + 1],
    );
    assert!(
        live.load_deck_json(&serde_json::to_string(&too_many).unwrap())
            .is_err()
    );

    // 5. Valid page 0 + corrupt page 1 (opacity > 1.0).
    let mut page1 = live.doc.clone();
    page1.strokes[0].opacity = 2.5;
    let corrupt_page1 = BoardDeck::new("half-bad", vec![BoardDocument::new(monitor()), page1]);
    assert!(
        live.load_deck_json(&serde_json::to_string(&corrupt_page1).unwrap())
            .is_err()
    );

    // 6. Malformed JSON.
    assert!(live.load_deck_json("{not json").is_err());

    assert_eq!(live.page_count(), 1);
    assert_eq!(live.active_page_index(), 0);
    assert_eq!(live.doc, expected_page);
}

#[test]
fn load_deck_json_enforces_aggregate_stroke_point_cap_across_pages() {
    let mut base = engine();
    draw_stroke(&mut base, 0.25, 1_000_000);
    let mut p0 = base.doc.clone();
    let mut p1 = base.doc.clone();
    // Create 11 strokes * 100_000 points per page = 1.1M each (each page individually <= 2M,
    // combined 2.2M > MAX_LOAD_TOTAL_POINTS).
    let pt = p0.strokes[0].points[0];
    let big_stroke = {
        let mut s = p0.strokes[0].clone();
        s.points = vec![pt; capink_core::engine::MAX_LOAD_POINTS_PER_STROKE];
        s
    };
    p0.strokes = (0..11)
        .map(|i| {
            let mut s = big_stroke.clone();
            s.id = i + 1;
            s
        })
        .collect();
    p1.strokes = (0..11)
        .map(|i| {
            let mut s = big_stroke.clone();
            s.id = i + 100;
            s
        })
        .collect();
    let raw = serde_json::to_string(&BoardDeck::new("amp", vec![p0, p1])).unwrap();

    let mut target = engine();
    assert!(target.load_deck_json(&raw).is_err());
    assert_eq!(target.page_count(), 1);
    assert!(target.doc.strokes.is_empty());
}

#[test]
fn save_recovery_sweeps_stale_tmp_and_keeps_existing_file_on_corrupt_load() {
    let dir = scratch_dir("sweep");
    let path = dir.join(RECOVERY_FILE_NAME);
    let stale_tmp = dir.join(format!("{RECOVERY_FILE_NAME}.99999.0.tmp"));
    fs::write(&stale_tmp, b"partial crash").unwrap();
    // Backdate stale_tmp beyond STALE_TMP_MIN_AGE.
    let old_time = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
    let f = fs::OpenOptions::new().write(true).open(&stale_tmp).unwrap();
    f.set_modified(old_time).unwrap();
    drop(f);

    let mut eng = engine();
    draw_stroke(&mut eng, 0.2, 1_000_000);
    save_recovery_atomic(&eng, &path).unwrap();
    assert!(
        !stale_tmp.exists(),
        "stale recovery temp file must be swept on next atomic save"
    );

    // Oversized file is rejected before deserialization.
    let big_path = dir.join("oversized.json");
    let big = fs::File::create(&big_path).unwrap();
    big.set_len(MAX_RECOVERY_BYTES + 1).unwrap();
    drop(big);
    let mut restored = engine();
    assert!(matches!(
        load_recovery(&mut restored, &big_path),
        Err(RecoveryError::TooLarge { .. })
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn recovery_refuses_symlinks_for_save_load_and_clear() {
    let dir = scratch_dir("symlink");
    let real_file = dir.join("real.json");
    fs::write(&real_file, b"sentinel").unwrap();
    let link_file = dir.join(RECOVERY_FILE_NAME);
    std::os::unix::fs::symlink(&real_file, &link_file).unwrap();

    let mut eng = engine();
    draw_stroke(&mut eng, 0.2, 1_000_000);

    assert!(matches!(
        save_recovery_atomic(&eng, &link_file),
        Err(RecoveryError::Symlink(_))
    ));
    assert!(matches!(
        load_recovery(&mut eng, &link_file),
        Err(RecoveryError::Symlink(_))
    ));
    assert!(matches!(
        clear_recovery(&link_file),
        Err(RecoveryError::Symlink(_))
    ));
    assert_eq!(fs::read(&real_file).unwrap(), b"sentinel");

    let real_sub = dir.join("real-sub");
    fs::create_dir_all(&real_sub).unwrap();
    let link_sub = dir.join("link-sub");
    std::os::unix::fs::symlink(&real_sub, &link_sub).unwrap();
    let under_link = link_sub.join(RECOVERY_FILE_NAME);

    assert!(matches!(
        save_recovery_atomic(&eng, &under_link),
        Err(RecoveryError::Symlink(_))
    ));
    assert!(matches!(
        load_recovery(&mut eng, &under_link),
        Err(RecoveryError::Symlink(_))
    ));
    assert!(matches!(
        clear_recovery(&under_link),
        Err(RecoveryError::Symlink(_))
    ));

    let _ = fs::remove_dir_all(&dir);
}

fn opted_in() -> CapInkEngine {
    let mut eng = engine();
    eng.auto_save_sessions = true;
    eng
}

#[test]
fn killed_session_is_restored_on_the_next_start() {
    let dir = scratch_dir("killed");
    let config = dir.join("config.json");

    let mut eng = opted_in();
    let mut session = CrashRecovery::for_config(&config);
    draw_stroke(&mut eng, 0.2, 1_000_000);
    session.checkpoint(&eng).unwrap();
    eng.add_page();
    draw_stroke(&mut eng, 0.4, 2_000_000);
    session.checkpoint(&eng).unwrap();
    // Killed: neither `finish` nor any hide, clear or export runs.
    drop((session, eng));

    let mut next = opted_in();
    let mut session = CrashRecovery::for_config(&config);
    assert!(session.restore(&mut next).unwrap());
    let pages = next.export_deck_pages();
    assert_eq!(pages.len(), 2);
    assert!(pages.iter().all(|page| page.strokes.len() == 1));
    assert!(next.has_unexported_annotations());

    // A deliberate quit leaves nothing to bring back.
    session.finish().unwrap();
    assert!(!dir.join(RECOVERY_FILE_NAME).exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recovery_writes_nothing_and_keeps_foreign_files_without_opt_in() {
    let dir = scratch_dir("optout");
    let config = dir.join("config.json");
    let snapshot = dir.join(RECOVERY_FILE_NAME);

    let mut eng = engine();
    let mut session = CrashRecovery::for_config(&config);
    draw_stroke(&mut eng, 0.2, 1_000_000);
    session.checkpoint(&eng).unwrap();
    assert!(!snapshot.exists());

    fs::write(&snapshot, "left by an earlier session").unwrap();
    assert!(!session.restore(&mut eng).unwrap());
    session.checkpoint(&eng).unwrap();
    session.finish().unwrap();
    assert!(snapshot.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn snapshot_is_removed_when_the_board_is_emptied_or_the_user_opts_out() {
    let dir = scratch_dir("emptied");
    let config = dir.join("config.json");
    let snapshot = dir.join(RECOVERY_FILE_NAME);
    let mut eng = opted_in();
    let mut session = CrashRecovery::for_config(&config);

    draw_stroke(&mut eng, 0.2, 1_000_000);
    session.checkpoint(&eng).unwrap();
    assert!(snapshot.is_file());
    assert!(eng.undo());
    session.checkpoint(&eng).unwrap();
    assert!(!snapshot.exists());

    draw_stroke(&mut eng, 0.3, 2_000_000);
    session.checkpoint(&eng).unwrap();
    assert!(snapshot.is_file());
    eng.auto_save_sessions = false;
    session.checkpoint(&eng).unwrap();
    assert!(!snapshot.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn unreadable_snapshot_is_set_aside_instead_of_overwritten() {
    let dir = scratch_dir("unreadable");
    let config = dir.join("config.json");
    let snapshot = dir.join(RECOVERY_FILE_NAME);
    fs::write(&snapshot, "{truncated").unwrap();

    let mut eng = opted_in();
    let mut session = CrashRecovery::for_config(&config);
    assert!(session.restore(&mut eng).is_err());
    draw_stroke(&mut eng, 0.2, 1_000_000);
    session.checkpoint(&eng).unwrap();

    let aside = dir.join(format!("{RECOVERY_FILE_NAME}.unreadable"));
    assert_eq!(fs::read_to_string(aside).unwrap(), "{truncated");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recovery_snapshot_uses_versioned_binary_format_and_rejects_json_or_corruption() {
    let dir = scratch_dir("binary-format");
    let path = dir.join(RECOVERY_FILE_NAME);
    assert_eq!(RECOVERY_FILE_NAME, "recovery-session.bin");

    let mut original = engine();
    draw_stroke(&mut original, 0.25, 1_000_000);
    original.set_board_mode(capink_core::BoardMode::FrozenScreen);
    save_recovery_atomic(&original, &path).unwrap();

    let raw = fs::read(&path).unwrap();
    assert!(raw.starts_with(b"CPINKRCV"));

    // Flipping a payload byte fails without mutating the live engine.
    let mut flipped = raw.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 0x01;
    fs::write(&path, &flipped).unwrap();

    let mut live = engine();
    draw_stroke(&mut live, 0.75, 2_000_000);
    let expected = live.doc.clone();
    assert!(matches!(
        load_recovery(&mut live, &path),
        Err(RecoveryError::InvalidFormat(_))
    ));
    assert_eq!(live.doc, expected);

    // Legacy JSON payload is rejected as invalid binary format without mutating engine.
    let json = original.save_deck_json().unwrap();
    fs::write(&path, json).unwrap();
    assert!(matches!(
        load_recovery(&mut live, &path),
        Err(RecoveryError::InvalidFormat(_))
    ));
    assert_eq!(live.doc, expected);

    // Restore valid snapshot via CrashRecovery normalizes FrozenScreen -> Transparent
    // and leaves the file untouched when checkpoint runs with no changes.
    fs::write(&path, &raw).unwrap();
    let mut opted = opted_in();
    let mut session = CrashRecovery::for_config(&dir.join("config.json"));
    assert!(session.restore(&mut opted).unwrap());
    assert_eq!(opted.doc.mode, capink_core::BoardMode::Transparent);
    let meta_before = fs::metadata(&path).unwrap().modified().unwrap();
    session.checkpoint(&opted).unwrap();
    let meta_after = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(meta_before, meta_after);
    assert_eq!(fs::read(&path).unwrap(), raw);

    let _ = fs::remove_dir_all(dir);
}
