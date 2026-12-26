use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Generator }

impl Compiler<'_> {
    pub(super) fn generators(&mut self, _id: Id) -> JsResult<()> {
        self.emit(GeneratorOp(Opcode::Generator));
        Ok(())
    }
}
