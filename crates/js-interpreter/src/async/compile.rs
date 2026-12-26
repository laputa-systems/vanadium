use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Async }

impl Compiler<'_> {
    pub(super) fn asynchronous(&mut self, _id: Id) -> JsResult<()> {
        self.emit(AsyncOp(Opcode::Async));
        Ok(())
    }
}
