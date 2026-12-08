use capink_core::{
    Aabb2D, CapInkEngine, ColorRgba, DirtyTile, EngineConfig, MonitorId, MonitorRect, PenButton,
    PointSample, PointerPhase, PointerSource, ShapeItem, ShapeKind, StepBadgeItem, StrokeStyleKind,
    TextItem, ToolKind,
};
use capink_render::SoftwareTiledRenderer;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static TEST_LOCK: Mutex<()> = Mutex::new(());
static COUNTING_ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static TRACK_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

struct CountingAllocator;

#[global_allocator]
static GLOBAL_ALLOC: CountingAllocator = CountingAllocator;

#[inline]
fn record_alloc() {
    if COUNTING_ENABLED.load(Ordering::Relaxed) && TRACK_THIS_THREAD.with(|c| c.get()) {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: Delegates all allocations directly to `std::alloc::System` while incrementing an atomic counter.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        // SAFETY: Forwards valid layout to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        // SAFETY: Forwards valid layout to the system allocator.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Forwards pointer and layout previously obtained from `System` allocator.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_alloc();
        // SAFETY: Forwards pointer, layout, and new_size to the system allocator.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn measure_allocs<F: FnOnce()>(f: F) -> usize {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    TRACK_THIS_THREAD.with(|c| c.set(true));
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    COUNTING_ENABLED.store(true, Ordering::SeqCst);
    f();
    COUNTING_ENABLED.store(false, Ordering::SeqCst);
    TRACK_THIS_THREAD.with(|c| c.set(false));
    ALLOC_COUNT.load(Ordering::SeqCst)
}

#[test]
fn zero_idle_allocations_over_1000_frames() {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
    let mut engine = CapInkEngine::new(mon, EngineConfig::default());
    let mut renderer = SoftwareTiledRenderer::new(1920, 1080);

    // Populate a pen stroke and step badge, then warm render until idle.
    engine.active_color = ColorRgba::CORAL_RED;
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.2, 0.2, 0.7, 1_000),
    );
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Up,
        PointSample::new(0.3, 0.3, 0.8, 10_000),
    );
    engine.active_tool = ToolKind::StepBadge;
    engine.handle_pointer(
        PointerSource::Mouse,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.5, 0.5, 0.5, 200_000),
    );
    assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);
    assert_eq!(renderer.render_incremental(&mut engine).repainted_tiles, 0);

    let allocs = measure_allocs(|| {
        for i in 0..1_000u64 {
            let t = 300_000 + i * 16_667;
            assert!(!engine.tick(t));
            let stats = renderer.render_incremental(&mut engine);
            assert_eq!(stats.repainted_tiles, 0);
        }
    });

    assert_eq!(
        allocs, 0,
        "expected 0 heap allocations over 1,000 idle frames, got {allocs}"
    );
}

#[test]
fn dirty_tile_drain_and_active_move_zero_allocs_once_warmed() {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
    let mut engine = CapInkEngine::new(mon, EngineConfig::default());
    let mut renderer = SoftwareTiledRenderer::new(1920, 1080);

    // Warm up the external dirty_buf across the full tile grid.
    let mut dirty_buf: Vec<DirtyTile> = Vec::with_capacity(256);
    engine.mark_all_dirty();
    engine.take_dirty_tiles_into(&mut dirty_buf);
    assert!(!dirty_buf.is_empty());

    // Warm up renderer internal dirty_buf on a full-frame render.
    engine.mark_all_dirty();
    assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);

    // 1. Verify repeated dirty-tile drains into a reused buffer perform zero allocations.
    let drain_allocs = measure_allocs(|| {
        for _ in 0..1_000 {
            engine.mark_all_dirty();
            engine.take_dirty_tiles_into(&mut dirty_buf);
            assert!(!dirty_buf.is_empty());
        }
    });
    assert_eq!(
        drain_allocs, 0,
        "expected 0 allocations draining dirty tiles into reused buffer, got {drain_allocs}"
    );

    // 2. Verify active pen-move + incremental render loop within preallocated stroke points executes 0 allocations.
    engine.active_tool = ToolKind::Pen;
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.10, 0.10, 0.6, 1_000_000),
    );
    let _ = renderer.render_incremental(&mut engine);

    let move_allocs = measure_allocs(|| {
        for i in 1..=32u64 {
            let x = 0.10 + (i as f32) * 0.01;
            let y = 0.10 + (i as f32) * 0.005;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(x, y, 0.7, 1_000_000 + i * 8_000),
            );
            let stats = renderer.render_incremental(&mut engine);
            assert!(stats.repainted_tiles > 0);
        }
    });
    assert_eq!(
        move_allocs, 0,
        "expected 0 allocations during warmed active-move loop, got {move_allocs}"
    );
}

#[test]
fn idle_render_with_text_shape_step_badge_allocates_zero_bytes() {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
    let mut engine = CapInkEngine::new(mon, EngineConfig::default());
    let mut renderer = SoftwareTiledRenderer::new(1920, 1080);

    // 1. Committed Stroke
    engine.active_color = ColorRgba::CORAL_RED;
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.10, 0.15, 0.7, 1_000),
    );
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Move,
        PointSample::new(0.20, 0.25, 0.8, 8_000),
    );
    engine.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Up,
        PointSample::new(0.30, 0.20, 0.6, 16_000),
    );

    // 2. Committed ShapeItem
    engine.doc.shapes.push(ShapeItem {
        id: 100,
        kind: ShapeKind::Arrow,
        color: ColorRgba::BLUE_ACCENT,
        width_dip: 4.0,
        start: (0.35, 0.35),
        end: (0.55, 0.45),
        filled: false,
        style: StrokeStyleKind::Solid,
        bounds: Aabb2D::from_points(0.35, 0.35, 0.55, 0.45),
        ..Default::default()
    });

    // 3. Committed TextItem (Markdown)
    let md = "# Heading\n- Bullet item\n```\nlet x = 42;\n```".to_owned();
    let text_bounds = TextItem::estimate_bounds((0.15, 0.55), 16.0, &md, 1920.0, 1080.0);
    engine.doc.texts.push(TextItem {
        id: 101,
        color: ColorRgba::CHALK_WHITE,
        pos: (0.15, 0.55),
        font_size_dip: 16.0,
        markdown: md,
        bounds: text_bounds,
        ..Default::default()
    });

    // 4. Committed StepBadgeItem
    engine.doc.steps.push(StepBadgeItem {
        id: 102,
        number: 7,
        pos: (0.75, 0.70),
        color: ColorRgba::AMBER,
        radius_dip: 18.0,
        ..Default::default()
    });

    assert_eq!(engine.doc.strokes.len(), 1);
    assert_eq!(engine.doc.shapes.len(), 1);
    assert_eq!(engine.doc.texts.len(), 1);
    assert_eq!(engine.doc.steps.len(), 1);

    // Warm render until idle.
    engine.mark_all_dirty();
    assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);
    assert_eq!(renderer.render_incremental(&mut engine).repainted_tiles, 0);

    let allocs = measure_allocs(|| {
        for i in 0..1_000u64 {
            let t = 500_000 + i * 16_667;
            assert!(!engine.tick(t));
            let stats = renderer.render_incremental(&mut engine);
            assert_eq!(stats.repainted_tiles, 0);
        }
    });

    assert_eq!(
        allocs, 0,
        "expected 0 heap allocations during idle tick + render with Stroke/ShapeItem/TextItem/StepBadgeItem, got {allocs}"
    );
}

#[test]
fn hot_parallel_software_tile_rasterization_with_spotlight_grid_and_text_is_zero_alloc_warmed() {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
    let mut engine = CapInkEngine::new(mon, EngineConfig::default());
    engine.doc.grid = capink_core::GridStyle::Grid;
    engine.doc.texts.push(TextItem {
        id: 201,
        color: ColorRgba::CHALK_WHITE,
        pos: (0.1, 0.2),
        font_size_dip: 16.0,
        markdown: "# Heading\n- Zero-alloc bullet\nPlain line".to_owned(),
        bounds: Aabb2D::from_points(0.1, 0.2, 0.5, 0.4),
        ..Default::default()
    });
    engine.spotlight_pos = Some((0.5, 0.5));

    let mut renderer = SoftwareTiledRenderer::new(1280, 720);
    // Warm up persistent worker pool & internal dirty_buf on a full-screen frame.
    engine.mark_all_dirty();
    assert!(renderer.render_incremental(&mut engine).repainted_tiles >= 4);

    // Steady-state full-screen parallel re-render via persistent pool + span/iter loops -> 0 allocs
    let hot_allocs = measure_allocs(|| {
        for _ in 0..4 {
            engine.mark_all_dirty();
            let stats = renderer.render_incremental(&mut engine);
            assert!(stats.repainted_tiles >= 4);
        }
    });
    assert_eq!(
        hot_allocs, 0,
        "expected 0 heap allocations in warmed multi-core software frame, got {hot_allocs}"
    );
}
