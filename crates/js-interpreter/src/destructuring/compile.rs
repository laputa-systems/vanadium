use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Pattern }

impl Compiler<'_> {
    pub(super) fn destructuring(&mut self, _id: Id) -> JsResult<()> {
        self.emit(PatternOp(Opcode::Pattern));
        Ok(())
    }
}
