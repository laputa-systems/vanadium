use super::*;

impl Compiler<'_> {
    pub(super) fn eval(&mut self, _id: Id) {
        self.emit(With);
    }
}
