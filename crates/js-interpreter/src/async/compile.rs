use super::*;

impl Compiler<'_> {
    pub(super) fn asynchronous(&mut self, _id: Id) {
        self.emit(Async);
    }
}
