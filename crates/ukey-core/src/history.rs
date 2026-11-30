use crate::rig::Rig;

/// Undo/Redo на снапшотах. Для перекладки (десятки частей) копия — килобайты, это дешевле
/// и надёжнее, чем Command-паттерн. Снапшот делается один раз на начало жеста.
pub struct History {
    undo: Vec<Rig>,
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
        Self { undo: Vec::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// Вызывать ПЕРЕД изменением.
    pub fn checkpoint(&mut self, rig: &Rig) {
        if self.undo.len() == self.limit {
            self.undo.remove(0);
        }
        self.undo.push(rig.clone());
        self.redo.clear();
    }

    pub fn undo(&mut self, rig: &mut Rig) -> bool {
        match self.undo.pop() {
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
                self.undo.push(std::mem::replace(rig, next));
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
