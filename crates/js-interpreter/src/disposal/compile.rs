use super::*;

impl Compiler<'_> {
    #[expect(dead_code, reason = "the parser does not yet expose using declarations")]
    pub(super) fn disposal(&mut self, _id: Id) {
        self.emit(Dispose);
    }
}
