use super::*;

impl Compiler<'_> {
    pub(super) fn generators(&mut self, _id: Id) {
        self.emit(Generator);
    }
}
