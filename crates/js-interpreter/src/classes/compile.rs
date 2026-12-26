use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Class }

impl Compiler<'_> {
    pub(super) fn classes(&mut self, _id: Id) -> JsResult<()> {
        self.emit(ClassOp(Opcode::Class));
        Ok(())
    }
}
