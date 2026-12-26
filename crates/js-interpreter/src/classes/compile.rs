use super::*;

impl Compiler<'_> {
    pub(super) fn classes(&mut self, _id: Id) {
        self.emit(Class);
    }
}
