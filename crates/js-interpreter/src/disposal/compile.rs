use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Dispose }

impl Compiler<'_> {
    pub(super) fn disposal(&mut self, _id: Id) -> JsResult<()> {
        self.emit(DisposalOp(Opcode::Dispose));
        Ok(())
    }
}
