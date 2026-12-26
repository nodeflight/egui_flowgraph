//! Undo and redo by snapshots of the model.

use super::model::{BlockId, ControlLoop};

/// Origin of a change.
#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    /// Event of the widget or command of a menu. Each one is an undo step.
    Command,
    /// Parameters of a block. Successive changes to one block are one step,
    /// because typing changes the model with every key.
    Parameters(BlockId),
}

/// Models before and after the current one.
#[derive(Default)]
pub struct History {
    undo: Vec<(Change, ControlLoop)>,
    redo: Vec<(Change, ControlLoop)>,
}

impl History {
    /// Records `before`, the model before a change.
    pub fn record(&mut self, change: Change, before: ControlLoop) {
        let last = self.undo.last().map(|(change, _)| *change);
        let continues = change != Change::Command && last == Some(change) && self.redo.is_empty();
        if !continues {
            self.undo.push((change, before));
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, model: &mut ControlLoop) {
        if let Some((change, before)) = self.undo.pop() {
            self.redo.push((change, std::mem::replace(model, before)));
        }
    }

    pub fn redo(&mut self, model: &mut ControlLoop) {
        if let Some((change, after)) = self.redo.pop() {
            self.undo.push((change, std::mem::replace(model, after)));
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
