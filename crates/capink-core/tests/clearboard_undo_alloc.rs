//! Allocation regression for #164: undo/redo of clearing a 100-stroke board must move
//! the owned board vectors instead of cloning every stroke and point buffer.
//!
//! This is a separate integration test target with its own counting allocator so the
//! measurement is not polluted by the unit-test binary's other tests.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use capink_core::engine::{CapInkEngine, EngineConfig};
use capink_core::{MonitorId, MonitorRect, PointSample, Stroke, ToolKind};

thread_local! {
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static ALLOC_BYTES: Cell<usize> = const { Cell::new(0) };
    static MEASURING: Cell<bool> = const { Cell::new(false) };
}

struct CountingAllocator;

// SAFETY: forwards every allocator operation to `System` unchanged. The counters live in
// const-initialized thread-local `Cell`s, which do not allocate on access.
unsafe impl GlobalAlloc for CountingAllocator {
    // SAFETY: the caller of `GlobalAlloc::alloc` guarantees `layout` is valid.
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: delegates the allocation to the system allocator.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let _ = MEASURING.try_with(|measuring| {
                if measuring.get() {
                    let _ = ALLOC_COUNT.try_with(|count| count.set(count.get() + 1));
                    let _ = ALLOC_BYTES.try_with(|bytes| bytes.set(bytes.get() + layout.size()));
                }
            });
        }
        ptr
    }

    // SAFETY: the caller of `GlobalAlloc::dealloc` guarantees `ptr` came from `System`
    // with this `layout`.
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: delegates the deallocation to the system allocator.
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn measure<R>(operation: impl FnOnce() -> R) -> (R, usize, usize) {
    ALLOC_COUNT.with(|count| count.set(0));
    ALLOC_BYTES.with(|bytes| bytes.set(0));
    MEASURING.with(|measuring| measuring.set(true));
    let result = operation();
    MEASURING.with(|measuring| measuring.set(false));
    let count = ALLOC_COUNT.with(|count| count.get());
    let bytes = ALLOC_BYTES.with(|bytes| bytes.get());
    (result, count, bytes)
}

/// Builds a 100-stroke x 10-point board, clears it, then returns
/// `(undo_allocs, undo_bytes, redo_allocs, redo_bytes)` after asserting that undo and
/// redo preserve the exact board contents across two full cycles.
fn clearboard_100_undo_redo() -> (usize, usize, usize, usize) {
    let monitor = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
    let mut engine = CapInkEngine::new(monitor, EngineConfig::default());
    for id in 1..=100u64 {
        let points = (0..10)
            .map(|point| {
                PointSample::new(
                    0.02 + (id % 10) as f32 * 0.09 + point as f32 * 0.002,
                    0.05 + (id / 10) as f32 * 0.08 + point as f32 * 0.001,
                    0.5,
                    id * 100_000 + point as u64 * 1_000,
                )
            })
            .collect();
        engine.doc.strokes.push(Stroke {
            id,
            tool: ToolKind::Pen,
            points,
            created_at_us: id * 100_000,
            ..Stroke::default()
        });
    }
    assert_eq!(engine.doc.strokes.len(), 100);
    assert_eq!(
        engine
            .doc
            .strokes
            .iter()
            .map(|stroke| stroke.points.len())
            .sum::<usize>(),
        1_000
    );
    let expected_strokes = engine.doc.strokes.clone();

    engine.clear();
    assert!(engine.doc.strokes.is_empty());

    let (undone, undo_allocs, undo_bytes) = measure(|| engine.undo());
    assert!(undone);
    assert_eq!(engine.doc.strokes, expected_strokes);
    assert!(undo_allocs <= 2, "undo allocs={undo_allocs}");
    assert!(undo_bytes <= 1_024, "undo bytes={undo_bytes}");

    let (redone, redo_allocs, redo_bytes) = measure(|| engine.redo());
    assert!(redone);
    assert!(engine.doc.strokes.is_empty());
    assert!(redo_allocs <= 2, "redo allocs={redo_allocs}");
    assert!(redo_bytes <= 1_024, "redo bytes={redo_bytes}");

    // A second undo after redo must still restore the full board, not empty vectors.
    let (undone_again, second_undo_allocs, second_undo_bytes) = measure(|| engine.undo());
    assert!(undone_again);
    assert_eq!(engine.doc.strokes, expected_strokes);
    assert!(
        second_undo_allocs <= 2,
        "second undo allocs={second_undo_allocs}"
    );
    assert!(
        second_undo_bytes <= 1_024,
        "second undo bytes={second_undo_bytes}"
    );

    (undo_allocs, undo_bytes, redo_allocs, redo_bytes)
}

#[test]
fn undo_clearboard_100_allocates_at_most_two_blocks_and_one_kib_in_two_runs() {
    for run in 0..2 {
        let (undo_allocs, undo_bytes, redo_allocs, redo_bytes) = clearboard_100_undo_redo();
        println!(
            "probe-u6 undo_clearboard100 run={run} undo_allocs={undo_allocs} undo_bytes={undo_bytes} redo_allocs={redo_allocs} redo_bytes={redo_bytes}"
        );
        assert!(
            undo_allocs <= 2 && undo_bytes <= 1_024,
            "run {run}: undo_clearboard100 allocs={undo_allocs} bytes={undo_bytes}"
        );
    }
}
