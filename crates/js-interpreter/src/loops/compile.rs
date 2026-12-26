//! Partial port of V8 src/interpreter/bytecode-generator.cc: loop tests and enumeration.

use super::*;

impl Compiler<'_> {
    pub(super) fn iteration(&mut self, init: Option<Id>, test: Option<Id>, update: Option<Id>, body: Id, post: bool) -> JsResult<()> {
        if let Some(init) = init { self.visit(init)?; }
        let entry = self.forward(None);
        let exit = self.forward(None);
        let old_exit = self.exit.replace(exit);
        let old_resume = self.resume.replace(self.position());
        if let Some(update) = update { self.visit(update)?; }
        if !post { self.bind(entry)?; }
        if let Some(test) = test {
            self.visit(test)?;
            self.emit(Branch(false, exit));
        }
        if post { self.bind(entry)?; }
        self.visit(body)?;
        self.emit(Jump(self.resume.ok_or(js_runtime::Limit)?));
        self.bind(exit)?;
        self.exit = old_exit;
        self.resume = old_resume;
        Ok(())
    }

    pub(super) fn enumerate(&mut self, init: Id, value: Id, body: Id) -> JsResult<()> {
        let target = match &self.program.node(init).kind {
            Kind::Declaration(_, names) => Declare(self.pool(self.cx.string(&names.first().ok_or(js_runtime::Limit)?.0)?)?),
            Kind::Identifier(name) => Set(self.pool(self.cx.string(name)?)?),
            _ => { self.emit(Unsupported("for-in target")); return Ok(()); }
        };
        let state = self.reserve(1)?;
        self.visit(value)?;
        self.emit(Enumerate);
        self.emit(Save(state));
        let entry = self.forward(None);
        let exit = self.forward(None);
        let old_exit = self.exit.replace(exit);
        let old_resume = self.resume.replace(self.position());
        self.bind(entry)?;
        self.emit(NextKey(state, exit));
        self.emit(target);
        self.visit(body)?;
        self.emit(Jump(self.resume.ok_or(js_runtime::Limit)?));
        self.bind(exit)?;
        self.exit = old_exit;
        self.resume = old_resume;
        Ok(())
    }
}
