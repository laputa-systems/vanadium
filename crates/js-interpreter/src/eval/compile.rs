use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { With }

impl Compiler<'_> {
    pub(super) fn eval(&mut self, _id: Id) -> JsResult<()> {
        self.emit(EvalOp(Opcode::With));
        Ok(())
    }
}
