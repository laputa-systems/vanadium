use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Module }

impl Compiler<'_> {
    pub(super) fn modules(&mut self, _id: Id) -> JsResult<()> {
        self.emit(ModuleOp(Opcode::Module));
        Ok(())
    }
}
