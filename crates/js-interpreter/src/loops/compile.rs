//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { ForOf, Label }

impl Compiler<'_> {
    pub(super) fn iteration(&mut self, init: Option<Id>, test: Option<Id>, update: Option<Id>, body: Id, post: bool) -> JsResult<()> {
        let lexical = init.is_some_and(|id| matches!(self.program.node(id).kind,
            Kind::Declaration(Binding::Let | Binding::Const, _)));
        if lexical { self.emit(EnterScope); }
        if let Some(init) = init { self.visit(init)?; }
        let environment = self.reserve(1)?;
        self.emit(SaveEnvironment(environment));
        let entry = self.forward(None);
        let exit = self.forward(None);
        let old_exit = self.exit.replace(exit);
        let old_resume = self.resume.replace(self.position());
        self.emit(RestoreEnvironment(environment));
        if lexical {
            self.emit(NextIteration);
            self.emit(SaveEnvironment(environment));
        }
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
        self.emit(RestoreEnvironment(environment));
        if lexical { self.emit(ExitScope); }
        self.exit = old_exit;
        self.resume = old_resume;
        Ok(())
    }

    pub(super) fn enumerate(&mut self, init: Id, value: Id, body: Id) -> JsResult<()> {
        if matches!(self.program.node(init).kind, Kind::Declaration(Binding::Var, _)) { self.visit(init)?; }
        let state = self.reserve(1)?;
        self.visit(value)?;
        self.emit(Enumerate);
        self.emit(Save(state));
        let environment = self.reserve(1)?;
        self.emit(SaveEnvironment(environment));
        let entry = self.forward(None);
        let exit = self.forward(None);
        let old_exit = self.exit.replace(exit);
        let old_resume = self.resume.replace(self.position());
        self.bind(entry)?;
        self.emit(RestoreEnvironment(environment));
        self.emit(NextKey(state, exit));
        match &self.program.node(init).kind {
            Kind::Declaration(binding, names) => {
                let name = self.pool(self.cx.string(&names.first().ok_or(js_runtime::Limit)?.0)?)?;
                if *binding == Binding::Var { self.emit(Set(name)); }
                else {
                    self.emit(EnterScope);
                    self.emit(Initialize(name, *binding == Binding::Let));
                }
            }
            Kind::PatternDeclaration(..) | Kind::ObjectPattern { .. } | Kind::ArrayPattern { .. } => {
                self.destructuring(init)?;
            }
            _ => {
                let key = self.reserve(1)?;
                self.emit(Save(key));
                let target = self.reference(init, false)?;
                self.emit(Restore(key));
                self.emit(target);
            }
        }
        self.visit(body)?;
        self.emit(Jump(self.resume.ok_or(js_runtime::Limit)?));
        self.bind(exit)?;
        self.emit(RestoreEnvironment(environment));
        self.exit = old_exit;
        self.resume = old_resume;
        Ok(())
    }
}

impl Compiler<'_> {
    pub(super) fn protected(&mut self, body: Id, catch: Option<&(Option<String>, Id)>, finally: Option<Id>) -> JsResult<()> {
        let saved = self.reserve(1)?;
        self.emit(SaveEnvironment(saved));
        let Some(finally) = finally else { return self.try_catch(body, catch, saved); };
        let state = self.reserve(2)?;
        let entry = self.forward(None);
        let cleanup = self.forward(None);
        let old_return = self.return_target.replace(self.position());
        self.emit(InvokeFinally(cleanup, state));
        self.emit(old_return.map_or(Return, Jump));
        let old_exit = self.exit;
        if let Some(exit) = old_exit {
            self.exit = Some(self.position());
            self.emit(InvokeFinally(cleanup, state));
            self.emit(Jump(exit));
        }
        let old_resume = self.resume;
        if let Some(resume) = old_resume {
            self.resume = Some(self.position());
            self.emit(InvokeFinally(cleanup, state));
            self.emit(Jump(resume));
        }
        self.bind(entry)?;
        let start = self.position();
        self.try_catch(body, catch, saved)?;
        let end = self.position();
        self.return_target = old_return;
        self.exit = old_exit;
        self.resume = old_resume;
        self.emit(InvokeFinally(cleanup, state));
        let after = self.forward(None);
        self.code.handlers.push(crate::Handler { start, end, target: self.position(), saved });
        self.emit(InvokeFinally(cleanup, state));
        self.emit(Throw);
        self.bind(cleanup)?;
        self.emit(RestoreEnvironment(saved));
        self.visit(finally)?;
        self.emit(ResumeFinally(state));
        self.bind(after)
    }

    fn try_catch(&mut self, body: Id, catch: Option<&(Option<String>, Id)>, saved: usize) -> JsResult<()> {
        let start = self.position();
        self.visit(body)?;
        let Some((name, catch)) = catch else { return Ok(()); };
        let end = self.forward(None);
        self.code.handlers.push(crate::Handler { start, end, target: self.position(), saved });
        self.emit(Catch(name.as_ref().map(|s| self.pool(self.cx.string(s)?)).transpose()?));
        self.visit(*catch)?;
        self.emit(ExitScope);
        self.bind(end)
    }

    pub(super) fn extended_loop(&mut self, id: Id) -> JsResult<()> {
        self.emit(LoopOp(match self.program.node(id).kind {
            Kind::ForOf { .. } => Opcode::ForOf,
            _ => Opcode::Label,
        }));
        Ok(())
    }
}
