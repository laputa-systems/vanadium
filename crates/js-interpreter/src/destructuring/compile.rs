use super::*;

impl Compiler<'_> {
    pub(super) fn destructuring(&mut self, _id: Id) {
        self.emit(Pattern);
    }
}
