//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

#[path = "completion.rs"]
mod completion;
#[path = "objects/compile.rs"]
mod objects;
#[path = "functions/compile.rs"]
pub(crate) mod functions;
#[path = "disposal/compile.rs"]
pub(crate) mod disposal;
#[path = "modules/compile.rs"]
pub(crate) mod modules;
#[path = "eval/compile.rs"]
pub(crate) mod eval;
#[path = "destructuring/compile.rs"]
pub(crate) mod destructuring;
#[path = "async/compile.rs"]
pub(crate) mod r#async;
#[path = "generators/compile.rs"]
pub(crate) mod generators;
#[path = "classes/compile.rs"]
pub(crate) mod classes;
#[path = "loops/compile.rs"]
pub(crate) mod loops;
#[path = "operators/compile.rs"]
mod operators;
use super::{Bytecode, Code, GlobalBinding, Instruction::*};
use js_parser::{Binding, Id, Kind, Op, Program};
use js_runtime::{Buf, Context, Gc, JsResult, List, Shared, Value};

pub(super) fn compile(cx: &Context, program: &Program, source: Value) -> JsResult<Gc<Bytecode>> {
    generate(cx, program, source, None)
}

pub(super) fn generate(cx: &Context, program: &Program, source: Value, function: Option<(Id, &js_parser::Function)>) -> JsResult<Gc<Bytecode>> {
    let mut code = Code {
        instructions: Buf::new(), handlers: Buf::new(), registers: 0, name: String::new(), strict: program.strict,
        start: 0, end: 0, arrow: false, method: false, arguments: false,
        formal_length: 0, rest: false, parameter_defaults: false, parameter_base: None,
        named_expression: false, block_functions: Buf::new(), globals: Buf::new(),
    };
    let parameters = cx.heap().list_of();
    let body = if let Some((id, f)) = function {
        code.name = f.name.clone().unwrap_or_default();
        code.named_expression = !f.declaration && f.name.is_some();
        code.strict = f.strict;
        code.start = program.node(id).start as u32;
        code.end = program.node(id).end as u32;
        code.arrow = f.arrow;
        code.method = f.method.is_some();
        for param in &f.params {
            cx.poll()?;
            parameters.push(cx.heap(), cx.key(param)?)?;
        }
        &f.body
    } else { &program.body };
    let scope = function.map_or(0, |(_, f)| f.scope);
    let mut compiler = Compiler {
        cx, program, code, source, scope, constants: cx.list(), names: cx.heap().list_of(),
        next: 0, result: None, exit: None, resume: None, chain: None, return_target: None,
    };
    if let Some((_, f)) = function {
        compiler.parameters(f)?;
    } else {
        // Register frames start filled with undefined, the empty script result.
        compiler.result = Some(compiler.reserve(1)?);
    }
    compiler.bindings(scope, true)?;
    compiler.body(body)?;
    if let Some(result) = compiler.result {
        compiler.emit(Restore(result));
    } else {
        compiler.emit(Constant(compiler.pool(Value::undefined())?));
    }
    compiler.emit(End);
    if let Some((_, f)) = function {
        if !compiler.code.parameter_defaults && matches!(
            program.scopes.get(scope).and_then(|scope| scope.bindings.get("arguments")),
            Some(Binding::Let | Binding::Const | Binding::Function)
        ) {
            compiler.code.arguments = false;
        }
        compiler.allocate_parameters(f)?;
    }
    Ok(cx.heap().try_alloc(Bytecode::new(Shared::new(compiler.code), compiler.constants, compiler.names, parameters, source))?)
}

struct Compiler<'a> {
    cx: &'a Context,
    program: &'a Program,
    code: Code,
    source: Value,
    constants: List,
    names: List<js_runtime::Key>,
    next: usize,
    result: Option<usize>,
    scope: usize,
    exit: Option<usize>,
    resume: Option<usize>,
    chain: Option<usize>,
    return_target: Option<usize>,
}

impl Compiler<'_> {
    fn emit(&mut self, instruction: super::Instruction) {
        self.code.instructions.push(std::cell::Cell::new(instruction));
    }

    fn position(&self) -> usize { self.code.instructions.as_slice().len() }

    fn forward(&mut self, condition: Option<bool>) -> usize {
        let site = self.position();
        self.emit(condition.map_or(Jump(0), |value| Branch(value, 0)));
        site
    }

    fn bind(&self, site: usize) -> JsResult<()> {
        let instruction = self.code.instructions.as_slice().get(site).ok_or(js_runtime::Limit)?;
        instruction.set(match instruction.get() {
            BranchDefined(_) => BranchDefined(self.position()),
            BranchNotUndefined(_) => BranchNotUndefined(self.position()),
            Branch(test, _) => Branch(test, self.position()),
            _ => Jump(self.position()),
        });
        Ok(())
    }

    fn reserve(&mut self, count: usize) -> JsResult<usize> {
        let start = self.next;
        self.next = start.checked_add(count).ok_or(js_runtime::Limit)?;
        self.code.registers = self.code.registers.max(self.next);
        Ok(start)
    }

    fn name(&self, name: &str) -> JsResult<usize> {
        let index = self.names.len();
        self.names.push(self.cx.heap(), self.cx.key(name)?)?;
        Ok(index)
    }

    fn pool(&self, value: Value) -> JsResult<usize> {
        let index = self.constants.len();
        self.constants.push(self.cx.heap(), value)?;
        Ok(index)
    }

    fn infer(&mut self, value: Id, name: usize) {
        if matches!(&self.program.node(value).kind, Kind::Function(f) if f.name.is_none()) {
            self.emit(InferName(name));
        }
    }

    fn bindings(&mut self, scope: usize, root: bool) -> JsResult<()> {
        for (name, binding) in &self.program.scopes.get(scope).ok_or(js_runtime::Limit)?.bindings {
            self.cx.poll()?;
            if root && scope == 0 {
                let kind = match binding {
                    Binding::Var => GlobalBinding::Var,
                    Binding::Function => GlobalBinding::Function,
                    Binding::Let | Binding::Const => GlobalBinding::Lexical,
                    Binding::Parameter | Binding::Catch => continue,
                };
                let index = self.name(name)?;
                self.code.globals.push((index, kind));
                continue;
            }
            match binding {
                Binding::Var => self.emit(Variable(self.name(name)?)),
                Binding::Function if root => self.emit(Variable(self.name(name)?)),
                Binding::Let | Binding::Const => self.emit(Lexical(self.name(name)?)),
                _ => {}
            }
        }
        Ok(())
    }

    fn annex_function(&mut self, id: Id, f: &js_parser::Function) -> JsResult<()> {
        let mut scope = self.program.node(id).scope;
        if scope == self.scope || self.code.strict || f.flavor != js_parser::Flavor::Normal { return Ok(()); }
        let name = f.name.as_deref().ok_or(js_runtime::Limit)?;
        while scope != self.scope {
            self.cx.poll()?;
            scope = self.program.scopes.get(scope).and_then(|s| s.parent).ok_or(js_runtime::Limit)?;
            let parent = self.program.scopes.get(scope).ok_or(js_runtime::Limit)?;
            if matches!(parent.bindings.get(name), Some(Binding::Let | Binding::Const | Binding::Parameter)) {
                return Ok(());
            }
        }
        let key = self.name(name)?;
        self.code.block_functions.push(key);
        self.emit(CopyBlockFunction(key));
        Ok(())
    }

    fn collect_values(&mut self, list: usize, values: impl Iterator<Item = Option<Id>>) -> JsResult<()> {
        self.emit(StartList(list));
        for id in values {
            self.cx.poll()?;
            if let Some(id) = id {
                if let Kind::Spread(source) = self.program.node(id).kind {
                    self.visit(source)?;
                    self.emit(Extend(list));
                    continue;
                }
                self.visit(id)?;
            } else { self.emit(Constant(self.pool(Value::hole())?)); }
            self.emit(Append(list));
        }
        Ok(())
    }

    fn body(&mut self, body: &[Id]) -> JsResult<()> {
        self.declare_functions(body)?;
        self.statements(body)
    }

    fn declare_functions(&mut self, body: &[Id]) -> JsResult<()> {
        for &id in body {
            self.cx.poll()?;
            if let Kind::Function(f) = &self.program.node(id).kind && f.declaration {
                self.visit(id)?;
                self.emit(Declare(self.name(f.name.as_deref().ok_or(js_runtime::Limit)?)?));
            }
        }
        Ok(())
    }

    fn statements(&mut self, body: &[Id]) -> JsResult<()> {
        for &id in body {
            self.cx.poll()?;
            if let Kind::Function(f) = &self.program.node(id).kind && f.declaration {
                self.annex_function(id, f)?;
            } else { self.visit(id)?; }
        }
        Ok(())
    }

    fn visit(&mut self, id: Id) -> JsResult<()> {
        let cx = self.cx;
        cx.check_stack()?;
        let next = self.next;
        match &self.program.node(id).kind {
            Kind::Empty => {}
            Kind::Block(body) => {
                let scope = self.program.node(id).scope;
                let block = self.program.scopes.get(scope).ok_or(js_runtime::Limit)?.bindings.values()
                    .any(|b| matches!(b, Binding::Let | Binding::Const | Binding::Function));
                if block {
                    self.emit(EnterScope);
                    self.bindings(scope, false)?;
                }
                self.body(body)?;
                if block { self.emit(ExitScope); }
            }
            Kind::This => self.emit(This),
            Kind::Function(f) => {
                if !f.patterns.is_empty() { self.extended_function(id)?; }
                else if f.flavor != js_parser::Flavor::Normal {
                    if f.flavor.is_async() { self.asynchronous(id)?; } else { self.generators(id)?; }
                } else {
                    let compiled = generate(cx, self.program, self.source, Some((id, f)))?;
                    if f.arrow && compiled.borrow().ok_or(js_runtime::Limit)?.code.get().get().arguments {
                        self.code.arguments = true;
                    }
                    self.emit(Closure(self.pool(compiled.into())?));
                }
            }
            Kind::Return(expr) => {
                if let Some(expr) = expr { self.visit(*expr)?; }
                else { self.emit(Constant(self.pool(Value::undefined())?)); }
                self.emit(self.return_target.map_or(Return, Jump));
            }
            Kind::If { test, then, otherwise } => {
                self.reset_result();
                self.visit(*test)?;
                let skip = self.forward(Some(false));
                self.visit(*then)?;
                if let Some(other) = otherwise {
                    let end = self.forward(None);
                    self.bind(skip)?;
                    self.visit(*other)?;
                    self.bind(end)?;
                } else { self.bind(skip)?; }
            }
            Kind::Conditional(test, yes, no) => {
                self.visit(*test)?;
                let skip = self.forward(Some(false));
                self.visit(*yes)?;
                let end = self.forward(None);
                self.bind(skip)?;
                self.visit(*no)?;
                self.bind(end)?;
            }
            Kind::For { init, test, update, body } => self.iteration(*init, *test, *update, *body, false)?,
            Kind::While(test, body) => self.iteration(None, Some(*test), None, *body, false)?,
            Kind::DoWhile(body, test) => self.iteration(None, Some(*test), None, *body, true)?,
            Kind::ForIn { init, value, body } => self.enumerate(*init, *value, *body)?,
            Kind::Break => self.emit(Jump(self.exit.ok_or(js_runtime::Limit)?)),
            Kind::Continue => self.emit(Jump(self.resume.ok_or(js_runtime::Limit)?)),
            Kind::Switch(value, cases) => {
                self.reset_result();
                let entry = self.forward(None);
                let exit = self.forward(None);
                let old = self.exit.replace(exit);
                self.bind(entry)?;
                self.visit(*value)?;
                let test = self.reserve(1)?;
                self.emit(Save(test));
                let outer = self.reserve(1)?;
                self.emit(SaveEnvironment(outer));
                self.emit(EnterScope);
                self.bindings(self.program.node(id).scope, false)?;
                for case in cases {
                    cx.poll()?;
                    self.declare_functions(&case.body)?;
                }
                let mut jumps = Buf::new();
                for case in cases {
                    cx.poll()?;
                    if let Some(id) = case.test {
                        self.visit(id)?;
                        self.emit(Binary(Op::StrictEq, test));
                        jumps.push(Some(self.forward(Some(true))));
                    } else { jumps.push(None); }
                }
                let fallback = self.forward(None);
                let mut has_default = false;
                for (case, jump) in cases.iter().zip(jumps.as_slice()) {
                    cx.poll()?;
                    has_default |= jump.is_none();
                    self.bind(jump.unwrap_or(fallback))?;
                    self.statements(&case.body)?;
                }
                if !has_default { self.bind(fallback)?; }
                self.bind(exit)?;
                self.emit(RestoreEnvironment(outer));
                self.exit = old;
            }
            Kind::Try { body, catch, finally } => self.protected(*body, catch.as_ref(), *finally)?,
            Kind::Throw(expr) => { self.visit(*expr)?; self.emit(Throw); }
            Kind::Expression(expr) => self.expression_statement(*expr)?,
            Kind::Identifier(name) => {
                self.code.arguments |= name == "arguments";
                self.emit(Load(self.name(name)?));
            }
            Kind::Number(n) => self.emit(Constant(self.pool(Value::number(*n))?)),
            Kind::Bool(b) => self.emit(Constant(self.pool(Value::bool(*b))?)),
            Kind::Null => self.emit(Constant(self.pool(Value::null())?)),
            Kind::String(s) => self.emit(Constant(self.pool(cx.utf16(s)?)?)),
            Kind::ResourceDeclaration { .. } => self.disposal(id)?,
            Kind::Declaration(binding, names) => {
                for (name, init) in names {
                    cx.poll()?;
                    if *binding == Binding::Var && init.is_none() { continue; }
                    let key = self.name(name)?;
                    if let Some(init) = init {
                        self.visit(*init)?;
                        self.infer(*init, key);
                    } else { self.emit(Constant(self.pool(Value::undefined())?)); }
                    if *binding == Binding::Var { self.emit(Set(key)); }
                    else { self.emit(Initialize(key, *binding != Binding::Const)); }
                }
            }
            Kind::ObjectWithSpread(properties) => self.spread_object(properties)?,
            Kind::Chain(inner) => {
                let start = self.forward(None);
                let saved = self.chain.replace(self.position());
                self.emit(Constant(self.pool(Value::undefined())?));
                let end = self.forward(None);
                self.bind(start)?;
                self.visit(*inner)?;
                self.bind(end)?;
                self.chain = saved;
            }
            Kind::Object(entries) => self.object(entries)?,
            Kind::Array(values) => self.array(values)?,
            Kind::Template { strings, expressions } => {
                self.emit(Constant(self.pool(cx.utf16(strings.first().ok_or(js_runtime::Limit)?)?)?));
                let previous = self.reserve(1)?;
                for (&expr, suffix) in expressions.iter().zip(strings.iter().skip(1)) {
                    self.emit(Save(previous));
                    self.visit(expr)?;
                    self.emit(ToString);
                    self.emit(Binary(Op::Add, previous));
                    self.emit(Save(previous));
                    self.emit(Constant(self.pool(cx.utf16(suffix)?)?));
                    self.emit(Binary(Op::Add, previous));
                }
            }
            Kind::BigInt(text) => {
                let n = js_numbers::BigInt::parse(text, || cx.poll())?
                    .ok_or_else(|| cx.range_error("Maximum BigInt size exceeded"))?;
                self.emit(Constant(self.pool(cx.bigint(n)?)?));
            }
            Kind::Member(obj, key) | Kind::OptionalMember(obj, key) => {
                self.visit(*obj)?;
                if matches!(self.program.node(id).kind, Kind::OptionalMember(..)) {
                    self.emit(BranchNullish(self.chain.ok_or(js_runtime::Limit)?));
                }
                let receiver = self.reserve(1)?;
                self.emit(Save(receiver));
                self.visit(*key)?;
                self.emit(Get(receiver));
            }
            Kind::Assign(op, target, value) => self.assignment(*op, *target, *value)?,
            Kind::Update { op, target, prefix } => self.update(*target, *op, *prefix)?,
            Kind::Unary(Op::Delete, value) => match &self.program.node(*value).kind {
                Kind::Chain(inner) => {
                    let receiver = self.reserve(1)?;
                    self.chain_reference(*inner, receiver, true)?;
                }
                Kind::Member(obj, key) => {
                    let receiver = self.reserve(1)?;
                    self.visit(*obj)?;
                    self.emit(Save(receiver));
                    self.visit(*key)?;
                    self.emit(Delete(receiver));
                }
                Kind::Identifier(name) => self.delete_binding(name)?,
                _ => { self.visit(*value)?; self.emit(Constant(self.pool(Value::bool(true))?)); }
            },
            Kind::Unary(op, value) => {
                if *op == Op::TypeOf && let Kind::Identifier(name) = &self.program.node(*value).kind {
                    self.code.arguments |= name == "arguments";
                    self.emit(LoadOrUndefined(self.name(name)?));
                } else { self.visit(*value)?; }
                self.emit(Unary(*op));
            }
            Kind::Binary(op @ (Op::And | Op::Or | Op::Nullish), left, right) => {
                self.visit(*left)?;
                let end = self.short_circuit(*op);
                self.visit(*right)?;
                self.bind(end)?;
            }
            Kind::Binary(op, left, right) => {
                self.visit(*left)?;
                let reg = self.reserve(1)?;
                self.emit(Save(reg));
                self.visit(*right)?;
                self.emit(Binary(*op, reg));
            }
            Kind::Call(target, args) | Kind::New(target, args) | Kind::OptionalCall(target, args) => {
                self.call(id, *target, args)?;
            }
            Kind::Class { .. } | Kind::PrivateName(_) | Kind::Super => self.classes(id)?,
            Kind::Yield { .. } => self.generators(id)?,
            Kind::Await(_) | Kind::ForAwaitOf { .. } => self.asynchronous(id)?,
            Kind::ImportCall(_) | Kind::ImportMeta => self.modules(id)?,
            Kind::With(..) => self.eval(id)?,
            Kind::PatternDeclaration(..) | Kind::ObjectPattern { .. } | Kind::ArrayPattern { .. }
            | Kind::BindingDefault { .. } | Kind::CatchPattern(..) => self.destructuring(id)?,
            Kind::Debugger => {}
            Kind::TaggedTemplate { .. } | Kind::Spread(_) | Kind::NewTarget => self.extended_function(id)?,
            Kind::ForOf { .. } => self.extended_loop(id)?,
            Kind::RegExp(source, flags) => self.emit(RegExpLiteral(self.pool(cx.utf16(source)?)?, self.pool(cx.utf16(flags)?)?)),
            Kind::Label(..) | Kind::BreakLabel(..) | Kind::ContinueLabel(..) => self.extended_loop(id)?,
        }
        self.next = next;
        Ok(())
    }
}
