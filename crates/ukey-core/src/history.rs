use std::collections::VecDeque;

use crate::rig::Rig;

/// Undo/Redo на снапшотах. Для перекладки (десятки частей) копия — килобайты, это дешевле
/// и надёжнее, чем Command-паттерн. Снапшот делается один раз на начало жеста.
pub struct History {
    undo: VecDeque<Rig>,
    redo: Vec<Rig>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(200)
    }
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { undo: VecDeque::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// Вызывать ПЕРЕД изменением.
    pub fn checkpoint(&mut self, rig: &Rig) {
        if self.undo.len() == self.limit {
            self.undo.pop_front();
        }
        self.undo.push_back(rig.clone());
        self.redo.clear();
    }

    pub fn undo(&mut self, rig: &mut Rig) -> bool {
        match self.undo.pop_back() {
            Some(prev) => {
                self.redo.push(std::mem::replace(rig, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, rig: &mut Rig) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push_back(std::mem::replace(rig, next));
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
