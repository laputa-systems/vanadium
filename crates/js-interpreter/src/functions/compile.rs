//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Opcode { Parameters, NewTarget, Tagged, Spread }

impl Compiler<'_> {
    // Parameter slots can replace the activation only if no code can observe
    // or retain that environment. A duplicate name denotes its last parameter.
    pub(super) fn allocate_parameters(&mut self, f: &js_parser::Function) -> JsResult<()> {
        if !f.has_simple_parameters() || self.code.arguments { return Ok(()); }
        let cx = self.cx;
        let instructions = self.code.instructions.as_slice();
        for op in instructions {
            cx.poll()?;
            if matches!(op.get(),
                Closure(_) | This | EvalCall(..) | EnterScope | EnterBody | Catch(_) | Variable(_) | Declare(_)
                | Initialize(..) | Lexical(_) | DeleteBinding(_) | CopyBlockFunction(_) | NextIteration
                | EvalOp(_) | ClassOp(_) | PatternOp(_) | GeneratorOp(_) | AsyncOp(_) | FunctionOp(_)
                | LoopOp(_) | ModuleOp(_) | DisposalOp(_)) {
                return Ok(());
            }
        }
        let base = self.code.registers;
        self.code.parameter_base = Some(base);
        if f.params.is_empty() { return Ok(()); }
        self.code.registers = base.checked_add(f.params.len()).ok_or(js_runtime::Limit)?;
        let slots = cx.object_with_prototype(Value::null())?;
        for (index, name) in f.params.iter().enumerate() {
            cx.poll()?;
            cx.define(slots, cx.key(name)?, Value::number((base + index) as f64))?;
        }
        for op in instructions {
            cx.poll()?;
            if let Load(i) | LoadOrUndefined(i) | Set(i) = op.get() {
                let name = self.names.get(i).expect("binding opcodes reference pooled names");
                if let Some(slot) = cx.get(slots, name)?.as_number() {
                    op.set(if matches!(op.get(), Set(_)) { Save(slot as usize) } else { Restore(slot as usize) });
                }
            }
        }
        Ok(())
    }

    pub(super) fn parameters(&mut self, f: &js_parser::Function) -> JsResult<()> {
        self.code.rest = f.rest;
        let length = f.params.len().saturating_sub(usize::from(f.rest));
        self.code.formal_length = f.defaults.first().map_or(length, |(index, _)| *index) as u32;
        if f.defaults.is_empty() { return Ok(()); }
        self.code.parameter_defaults = true;
        let start = self.reserve(f.params.len())?;
        let mut defaults = f.defaults.iter().peekable();
        for (i, name) in f.params.iter().enumerate() {
            self.cx.poll()?;
            let slot = self.name(name)?;
            self.emit(Restore(start + i));
            if let Some(&(_, expr)) = defaults.next_if(|(index, _)| *index == i) {
                let site = self.position();
                self.emit(BranchNotUndefined(0));
                self.visit(expr)?;
                self.infer(expr, slot);
                self.bind(site)?;
            }
            self.emit(Initialize(slot, true));
        }
        // Initializer closures keep the parameter environment across body declarations.
        self.emit(EnterBody);
        self.next = start;
        Ok(())
    }

    pub(super) fn call(&mut self, id: Id, target: Id, args: &[Id]) -> JsResult<()> {
        let construct = matches!(self.program.node(id).kind, Kind::New(..));
        let mut spread = false;
        for &arg in args {
            self.cx.poll()?;
            if matches!(self.program.node(arg).kind, Kind::Spread(_)) { spread = true; break; }
        }
        let start = self.reserve(if spread { 3 } else { 2 + args.len() })?;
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
        let arguments = if spread {
            self.collect_values(start + 2, args.iter().copied().map(Some))?;
            crate::Arguments::Collected(start + 2)
        } else {
            for (i, &arg) in args.iter().enumerate() {
                self.visit(arg)?;
                self.emit(Save(start + 2 + i));
            }
            crate::Arguments::Fixed(args.len())
        };
        let direct = matches!(self.program.node(id).kind, Kind::Call(..))
            && matches!(&self.program.node(target).kind, Kind::Identifier(name) if name == "eval");
        self.emit(if construct { Construct(start, arguments) }
            else if direct { EvalCall(start, arguments) }
            else { Call(start, arguments) });
        Ok(())
    }
}

impl Compiler<'_> {
    pub(super) fn extended_function(&mut self, id: Id) -> JsResult<()> {
        self.emit(FunctionOp(match self.program.node(id).kind {
            Kind::Function(_) => Opcode::Parameters,
            Kind::NewTarget => Opcode::NewTarget,
            Kind::TaggedTemplate { .. } => Opcode::Tagged,
            _ => Opcode::Spread,
        }));
        Ok(())
    }
}
