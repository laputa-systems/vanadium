use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Dispose }

impl Compiler<'_> {
    #[expect(dead_code, reason = "the parser does not yet expose using declarations")]
    pub(super) fn disposal(&mut self, _id: Id) -> JsResult<()> {
        self.emit(DisposalOp(Opcode::Dispose));
        Ok(())
    }
}
