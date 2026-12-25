use crate::model::{ShapeItem, StepBadgeItem, Stroke, TextItem};
use std::collections::VecDeque;

/// Reversible vector ink mutation recorded on the undo/redo stack.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryOp {
    /// Appends a completed freehand stroke.
    AddStroke(Stroke),
    /// Removes a stroke at `index` (e.g., eraser stroke).
    RemoveStroke {
        /// Original index inside the page stroke list.
        index: usize,
        /// Removed stroke value.
        stroke: Stroke,
    },
    /// Appends a geometric shape item.
    AddShape(ShapeItem),
    /// Removes a shape item at `index`.
    RemoveShape {
        /// Original index inside the page shape list.
        index: usize,
        /// Removed shape value.
        shape: ShapeItem,
    },
    /// Appends a text block annotation.
    AddText(TextItem),
    /// Removes a text block annotation at `index`.
    RemoveText {
        /// Original index inside the page text list.
        index: usize,
        /// Removed text block value.
        text: TextItem,
    },
    /// Replaces an existing text block at `index`.
    ReplaceText {
        /// Index inside the page text list.
        index: usize,
        /// Text block value before editing.
        previous: TextItem,
        /// Text block value after editing.
        next: TextItem,
    },
    /// Appends a numbered step badge annotation.
    AddStep(StepBadgeItem),
    /// Removes a step badge annotation at `index`.
    RemoveStep {
        /// Original index inside the page step list.
        index: usize,
        /// Removed step badge value.
        step: StepBadgeItem,
    },
    /// Clears all annotations on the active page in one atomic operation.
    ClearBoard {
        /// Strokes removed by clearing.
        strokes: Vec<Stroke>,
        /// Shapes removed by clearing.
        shapes: Vec<ShapeItem>,
        /// Text blocks removed by clearing.
        texts: Vec<TextItem>,
        /// Step badges removed by clearing.
        steps: Vec<StepBadgeItem>,
    },
}

/// Upper bound on the estimated heap size of each of the undo and redo stacks.
pub const MAX_HISTORY_BYTES: usize = 64 * 1024 * 1024;

fn stroke_bytes(s: &Stroke) -> usize {
    std::mem::size_of::<Stroke>()
        + s.points.len() * std::mem::size_of::<crate::model::PointSample>()
        + s.chunks.len() * std::mem::size_of::<crate::model::SegmentChunk>()
}

fn text_bytes(t: &TextItem) -> usize {
    std::mem::size_of::<TextItem>() + t.markdown.len() + t.font_family.len()
}

/// Estimated heap footprint of one history entry (a bound, not an exact allocator figure).
pub fn estimate_op_bytes(op: &HistoryOp) -> usize {
    let base = std::mem::size_of::<HistoryOp>();
    base + match op {
        HistoryOp::AddStroke(s) | HistoryOp::RemoveStroke { stroke: s, .. } => stroke_bytes(s),
        HistoryOp::AddShape(_) | HistoryOp::RemoveShape { .. } => std::mem::size_of::<ShapeItem>(),
        HistoryOp::AddText(t) | HistoryOp::RemoveText { text: t, .. } => text_bytes(t),
        HistoryOp::ReplaceText { previous, next, .. } => text_bytes(previous) + text_bytes(next),
        HistoryOp::AddStep(_) | HistoryOp::RemoveStep { .. } => {
            std::mem::size_of::<StepBadgeItem>()
        }
        HistoryOp::ClearBoard {
            strokes,
            shapes,
            texts,
            steps,
        } => {
            strokes.iter().map(stroke_bytes).sum::<usize>()
                + shapes.len() * std::mem::size_of::<ShapeItem>()
                + texts.iter().map(text_bytes).sum::<usize>()
                + steps.len() * std::mem::size_of::<StepBadgeItem>()
        }
    }
}

/// Bounded undo/redo stack enforcing both depth and estimated heap byte limits.
#[derive(Debug, Clone)]
pub struct HistoryStack {
    undo_stack: VecDeque<HistoryOp>,
    redo_stack: VecDeque<HistoryOp>,
    undo_bytes: usize,
    redo_bytes: usize,
    max_depth: usize,
    max_bytes: usize,
}

impl Default for HistoryStack {
    fn default() -> Self {
        Self::new(256)
    }
}

impl HistoryStack {
    /// Creates a new history stack with `max_depth` (floored to 16) and [`MAX_HISTORY_BYTES`].
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            undo_bytes: 0,
            redo_bytes: 0,
            max_depth: max_depth.max(16),
            max_bytes: MAX_HISTORY_BYTES,
        }
    }

    /// Overrides the per-stack byte budget (the newest entry is always kept).
    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes;
        self.trim_undo();
        self.trim_redo();
    }

    /// Returns the estimated heap footprint of the undo stack in bytes.
    pub fn undo_bytes(&self) -> usize {
        self.undo_bytes
    }

    fn drop_undo_front(&mut self) {
        if let Some(op) = self.undo_stack.pop_front() {
            self.undo_bytes = self.undo_bytes.saturating_sub(estimate_op_bytes(&op));
        }
    }

    fn drop_redo_front(&mut self) {
        if let Some(op) = self.redo_stack.pop_front() {
            self.redo_bytes = self.redo_bytes.saturating_sub(estimate_op_bytes(&op));
        }
    }

    fn trim_undo(&mut self) {
        while self.undo_stack.len() > self.max_depth
            || (self.undo_stack.len() > 1 && self.undo_bytes > self.max_bytes)
        {
            self.drop_undo_front();
        }
    }

    fn trim_redo(&mut self) {
        while self.redo_stack.len() > self.max_depth
            || (self.redo_stack.len() > 1 && self.redo_bytes > self.max_bytes)
        {
            self.drop_redo_front();
        }
    }

    fn append_undo(&mut self, op: HistoryOp) {
        self.undo_bytes += estimate_op_bytes(&op);
        self.undo_stack.push_back(op);
        self.trim_undo();
    }

    /// Updates the maximum operation depth (floored to 16) and trims excess entries.
    pub fn set_max_depth(&mut self, max_depth: usize) {
        self.max_depth = max_depth.max(16);
        self.trim_undo();
        self.trim_redo();
    }

    /// Pushes a new operation onto the undo stack and clears the redo stack.
    pub fn push(&mut self, op: HistoryOp) {
        self.redo_stack.clear();
        self.redo_bytes = 0;
        self.append_undo(op);
    }

    /// Pops and returns the most recent undo operation, if any.
    pub fn pop_undo(&mut self) -> Option<HistoryOp> {
        let op = self.undo_stack.pop_back()?;
        self.undo_bytes = self.undo_bytes.saturating_sub(estimate_op_bytes(&op));
        Some(op)
    }

    /// Pushes an undone operation onto the redo stack, trimming to budget.
    pub fn push_redo(&mut self, op: HistoryOp) {
        self.redo_bytes += estimate_op_bytes(&op);
        self.redo_stack.push_back(op);
        self.trim_redo();
    }

    /// Pops and returns the most recent redo operation, if any.
    pub fn pop_redo(&mut self) -> Option<HistoryOp> {
        let op = self.redo_stack.pop_back()?;
        self.redo_bytes = self.redo_bytes.saturating_sub(estimate_op_bytes(&op));
        Some(op)
    }

    /// Pushes an operation onto the undo stack without clearing the redo stack.
    pub fn push_undo_direct(&mut self, op: HistoryOp) {
        self.append_undo(op);
    }

    /// Removes all entries from both the undo and redo stacks.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_bytes = 0;
        self.redo_bytes = 0;
    }

    /// Returns `true` if there is at least one operation available to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if there is at least one operation available to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ColorRgba, PointSample, StrokeStyleKind, ToolKind};

    fn dummy_stroke_op(id: u64) -> HistoryOp {
        HistoryOp::AddStroke(Stroke {
            id,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: vec![PointSample::new(0.1, 0.2, 0.5, id * 1_000)],
            fading: false,
            opacity: 1.0,
            created_at_us: id * 1_000,
            style: StrokeStyleKind::Solid,
            ..Default::default()
        })
    }

    fn stroke_id(op: HistoryOp) -> u64 {
        match op {
            HistoryOp::AddStroke(s) => s.id,
            other => panic!("unexpected HistoryOp: {other:?}"),
        }
    }

    #[test]
    fn history_stack_default_does_not_panic_on_push() {
        let mut stack = HistoryStack::default();
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());

        stack.push(dummy_stroke_op(1));
        assert!(stack.can_undo());
        assert_eq!(stroke_id(stack.pop_undo().unwrap()), 1);
        assert!(!stack.can_undo());
    }

    #[test]
    fn history_stack_depth_floor_fifo_eviction_and_redo_truncation() {
        let mut stack = HistoryStack::new(4); // clamped to 16
        for id in 1..=17 {
            stack.push(dummy_stroke_op(id));
        }

        // Verify oldest #1 was evicted and #2..=#17 remain in LIFO order
        let mut cloned = stack.clone();
        let mut popped = Vec::new();
        while let Some(op) = cloned.pop_undo() {
            popped.push(stroke_id(op));
        }
        let expected: Vec<u64> = (2..=17).rev().collect();
        assert_eq!(popped, expected);

        // Pop 2 ops onto redo stack, then push new op -> redo stack must be truncated
        let op17 = stack.pop_undo().unwrap();
        let op16 = stack.pop_undo().unwrap();
        stack.push_redo(op17);
        stack.push_redo(op16);
        assert!(stack.can_redo());

        stack.push(dummy_stroke_op(18));
        assert!(!stack.can_redo());
        assert!(stack.pop_redo().is_none());
    }

    #[test]
    fn history_stack_set_max_depth_drains_oldest_and_respects_floor() {
        let mut stack = HistoryStack::new(32);
        for id in 1..=25 {
            stack.push(dummy_stroke_op(id));
        }

        stack.set_max_depth(20);
        let mut after_20 = stack.clone();
        let mut ids_20 = Vec::new();
        while let Some(op) = after_20.pop_undo() {
            ids_20.push(stroke_id(op));
        }
        assert_eq!(ids_20, (6..=25).rev().collect::<Vec<u64>>());

        stack.set_max_depth(5); // clamped to 16
        let mut ids_16 = Vec::new();
        while let Some(op) = stack.pop_undo() {
            ids_16.push(stroke_id(op));
        }
        assert_eq!(ids_16, (10..=25).rev().collect::<Vec<u64>>());
    }

    #[test]
    fn history_stack_enforces_max_depth_on_redo_push_undo_direct_and_clear() {
        let mut stack = HistoryStack::new(16);
        for id in 1..=20 {
            stack.push_undo_direct(dummy_stroke_op(id));
            stack.push_redo(dummy_stroke_op(100 + id));
        }

        let mut undo_ids = Vec::new();
        let mut s_clone = stack.clone();
        while let Some(op) = s_clone.pop_undo() {
            undo_ids.push(stroke_id(op));
        }
        assert_eq!(undo_ids, (5..=20).rev().collect::<Vec<u64>>());

        let mut redo_ids = Vec::new();
        let mut s_clone2 = stack.clone();
        while let Some(op) = s_clone2.pop_redo() {
            redo_ids.push(stroke_id(op));
        }
        assert_eq!(redo_ids, (105..=120).rev().collect::<Vec<u64>>());

        // set_max_depth after growing to 20 -> shrink redo_stack too if max_depth was 24 -> 16
        let mut stack24 = HistoryStack::new(24);
        for id in 1..=22 {
            stack24.push_redo(dummy_stroke_op(id));
        }
        stack24.set_max_depth(16);
        let mut r2 = Vec::new();
        while let Some(op) = stack24.pop_redo() {
            r2.push(stroke_id(op));
        }
        assert_eq!(r2, (7..=22).rev().collect::<Vec<u64>>());

        stack.clear();
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());
    }

    fn big_stroke_op(id: u64, points: usize) -> HistoryOp {
        HistoryOp::AddStroke(Stroke {
            id,
            points: vec![PointSample::new(0.1, 0.2, 0.5, 0); points],
            ..Default::default()
        })
    }

    #[test]
    fn undo_history_is_bounded_by_estimated_bytes_not_only_op_count() {
        let mut stack = HistoryStack::new(4096);
        stack.set_max_bytes(1024 * 1024);
        for id in 1..=40u64 {
            stack.push(big_stroke_op(id, 10_000));
        }
        assert!(stack.undo_bytes() <= 1024 * 1024 + estimate_op_bytes(&big_stroke_op(0, 10_000)));
        let mut popped = 0;
        let mut newest = 0;
        while let Some(op) = stack.pop_undo() {
            if popped == 0 {
                newest = stroke_id(op);
            }
            popped += 1;
        }
        assert!(popped < 40, "oldest entries must have been evicted");
        assert_eq!(newest, 40, "the newest entry must always be kept");
        assert_eq!(stack.undo_bytes(), 0);
    }

    #[test]
    fn a_single_oversized_op_is_still_undoable() {
        let mut stack = HistoryStack::new(64);
        stack.set_max_bytes(1);
        stack.push(big_stroke_op(7, 1_000));
        assert_eq!(stroke_id(stack.pop_undo().unwrap()), 7);
    }
}
