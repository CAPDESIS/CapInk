use crate::model::{ShapeItem, StepBadgeItem, Stroke, TextItem};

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

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    undo_stack: Vec<HistoryOp>,
    redo_stack: Vec<HistoryOp>,
    max_depth: usize,
}

impl HistoryStack {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(16),
        }
    }

    pub fn set_max_depth(&mut self, max_depth: usize) {
        self.max_depth = max_depth.max(16);
        if self.undo_stack.len() > self.max_depth {
            let excess = self.undo_stack.len() - self.max_depth;
            self.undo_stack.drain(0..excess);
        }
    }

    pub fn push(&mut self, op: HistoryOp) {
        self.redo_stack.clear();
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(op);
    }

    pub fn pop_undo(&mut self) -> Option<HistoryOp> {
        self.undo_stack.pop()
    }

    pub fn push_redo(&mut self, op: HistoryOp) {
        self.redo_stack.push(op);
    }

    pub fn pop_redo(&mut self) -> Option<HistoryOp> {
        self.redo_stack.pop()
    }

    pub fn push_undo_direct(&mut self, op: HistoryOp) {
        self.undo_stack.push(op);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}
