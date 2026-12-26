//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

use super::*;

impl Compiler<'_> {
    pub(super) fn call(&mut self, id: Id, target: Id, args: &[Id]) -> JsResult<()> {
        let construct = matches!(self.program.node(id).kind, Kind::New(..));
        let start = self.reserve(2 + args.len())?;
        if !construct && let Kind::Chain(inner) = self.program.node(target).kind
            && matches!(self.program.node(inner).kind, Kind::Member(..) | Kind::OptionalMember(..)) {
            self.chain_reference(inner, start + 1, false)?;
        } else if !construct && let Kind::Member(obj, key) | Kind::OptionalMember(obj, key) = &self.program.node(target).kind {
            self.visit(*obj)?;
            if matches!(self.program.node(target).kind, Kind::OptionalMember(..)) {
                self.emit(BranchNullish(self.chain.ok_or(js_runtime::Limit)?));
            }
            self.emit(Save(start + 1));
            self.visit(*key)?;
            self.emit(Get(start + 1));
        } else {
            self.emit(Constant(self.pool(Value::undefined())?));
            self.emit(Save(start + 1));
            self.visit(target)?;
        }
        if matches!(self.program.node(id).kind, Kind::OptionalCall(..)) {
            self.emit(BranchNullish(self.chain.ok_or(js_runtime::Limit)?));
        }
        self.emit(Save(start));
        for (i, &arg) in args.iter().enumerate() {
            self.visit(arg)?;
            self.emit(Save(start + 2 + i));
        }
        let direct = matches!(self.program.node(id).kind, Kind::Call(..))
            && matches!(&self.program.node(target).kind, Kind::Identifier(name) if name == "eval");
        self.emit(if construct { Construct(start, args.len()) }
            else if direct { EvalCall(start, args.len()) }
            else { Call(start, args.len()) });
        Ok(())
    }
}

impl Compiler<'_> {
    pub(super) fn extended_function(&mut self, id: Id) {
        self.emit(match self.program.node(id).kind {
            Kind::Function(_) => Parameters,
            Kind::NewTarget => NewTarget,
            Kind::TaggedTemplate { .. } => Tagged,
            _ => Spread,
        });
    }
}
