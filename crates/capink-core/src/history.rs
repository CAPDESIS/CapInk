use crate::model::{ShapeItem, StepBadgeItem, Stroke, TextItem};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum HistoryOp {
    AddStroke(Stroke),
    RemoveStroke {
        index: usize,
        stroke: Stroke,
    },
    AddShape(ShapeItem),
    RemoveShape {
        index: usize,
        shape: ShapeItem,
    },
    AddText(TextItem),
    RemoveText {
        index: usize,
        text: TextItem,
    },
    ReplaceText {
        index: usize,
        previous: TextItem,
        next: TextItem,
    },
    AddStep(StepBadgeItem),
    RemoveStep {
        index: usize,
        step: StepBadgeItem,
    },
    ClearBoard {
        strokes: Vec<Stroke>,
        shapes: Vec<ShapeItem>,
        texts: Vec<TextItem>,
        steps: Vec<StepBadgeItem>,
    },
}

#[derive(Debug, Clone)]
pub struct HistoryStack {
    undo_stack: VecDeque<HistoryOp>,
    redo_stack: VecDeque<HistoryOp>,
    max_depth: usize,
}

impl Default for HistoryStack {
    fn default() -> Self {
        Self::new(256)
    }
}

impl HistoryStack {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_depth: max_depth.max(16),
        }
    }

    pub fn set_max_depth(&mut self, max_depth: usize) {
        self.max_depth = max_depth.max(16);
        if self.undo_stack.len() > self.max_depth {
            let excess = self.undo_stack.len() - self.max_depth;
            self.undo_stack.drain(0..excess);
        }
        if self.redo_stack.len() > self.max_depth {
            let excess = self.redo_stack.len() - self.max_depth;
            self.redo_stack.drain(0..excess);
        }
    }

    pub fn push(&mut self, op: HistoryOp) {
        self.redo_stack.clear();
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(op);
    }

    pub fn pop_undo(&mut self) -> Option<HistoryOp> {
        self.undo_stack.pop_back()
    }

    pub fn push_redo(&mut self, op: HistoryOp) {
        while self.redo_stack.len() >= self.max_depth {
            self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(op);
    }

    pub fn pop_redo(&mut self) -> Option<HistoryOp> {
        self.redo_stack.pop_back()
    }

    pub fn push_undo_direct(&mut self, op: HistoryOp) {
        while self.undo_stack.len() >= self.max_depth {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(op);
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Aabb2D, ColorRgba, PointSample, StrokeStyleKind, ToolKind};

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
            bounds: Aabb2D::EMPTY,
            chunks: Vec::new(),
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
}
