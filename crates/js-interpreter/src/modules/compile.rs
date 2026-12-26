use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Import { start: usize, count: usize }, Meta }

impl Compiler<'_> {
    pub(super) fn modules(&mut self, id: Id) -> JsResult<()> {
        if let Kind::ImportCall(args) = &self.program.node(id).kind {
            let start = self.reserve(args.len())?;
            for (i, &arg) in args.iter().enumerate() {
                self.visit(arg)?;
                self.emit(Save(start + i));
            }
            self.emit(ModuleOp(Opcode::Import { start, count: args.len() }));
        } else {
            self.emit(ModuleOp(Opcode::Meta));
        }
        Ok(())
    }
}
