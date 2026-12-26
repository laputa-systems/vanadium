use super::*;

impl Compiler<'_> {
    pub(super) fn modules(&mut self, _id: Id) {
        self.emit(Module);
    }
}
