//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.

use super::*;
use js_runtime::{Args, Intrinsic, List};

pub(super) fn closure(cx: &Context, compiled: Value, environment: Gc<Environment>) -> JsResult<Value> {
    let bytecode = compiled.downcast::<Bytecode>().ok_or(Limit)?;
    let data = cx.heap().try_alloc(Captures::new(bytecode, environment))?;
    let body = bytecode.borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let function = cx.script_function(body.source.get(), code.start, code.end, data.into())?;
    if code.named_expression {
        let bindings = cx.object_with_prototype(Value::null())?;
        cx.define_property(bindings, cx.key(&code.name)?, Descriptor::data(function, Attributes::CONSTANT))?;
        let outer = environment.borrow().ok_or(Limit)?;
        let named = Environment::new(Some(environment), bindings, outer.receiver.get(), outer.variables.get(), true);
        data.borrow().ok_or(Limit)?.environment.set(cx.heap().try_alloc(named)?);
    }
    let constructible = !code.arrow && !code.method;
    function.downcast::<Function>().and_then(Gc::borrow).ok_or(Limit)?.constructible.set(constructible);
    cx.name_function(function, &code.name, code.formal_length)?;
    if constructible {
        let prototype = cx.object()?;
        cx.define_property(prototype, cx.key("constructor")?, Descriptor::data(function, Attributes::METHOD))?;
        cx.define_property(function, cx.key("prototype")?, Descriptor::data(prototype, Attributes::WRITABLE))?;
    }
    Ok(function)
}

#[derive(Clone, Copy)]
pub(super) enum Incoming {
    Collected(List),
    Registers { start: usize, count: usize },
}

impl Incoming {
    fn len(self) -> usize {
        match self {
            Self::Collected(list) => list.len(),
            Self::Registers { count, .. } => count,
        }
    }

    fn get(self, cx: &Context, i: usize) -> Value {
        match self {
            Self::Collected(list) => list.get(i).expect("argument indices are bounded by the collected length"),
            Self::Registers { start, .. } => cx.heap().registers().get(start + i),
        }
    }

    pub(super) fn collect(self, cx: &Context) -> JsResult<List> {
        if let Self::Collected(list) = self { return Ok(list); }
        let list = cx.list();
        for i in 0..self.len() {
            cx.poll()?;
            list.push(cx.heap(), self.get(cx, i))?;
        }
        Ok(list)
    }
}

pub(super) fn enter(cx: &Context, parent: Option<Gc<Frame>>, callee: Value, this: Value, target: Value, args: Incoming) -> JsResult<Gc<Frame>> {
    cx.check_stack()?;
    let function = callee.downcast::<Function>().and_then(Gc::borrow).ok_or(Limit)?;
    let captures = function.data.get().downcast::<Captures>().and_then(Gc::borrow).ok_or(Limit)?;
    let body = captures.code.get().borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let constructing = !target.same_bits(Value::undefined());
    if let Some(offset) = code.parameter_base && !constructing {
        let stack = cx.heap().registers();
        let frame = Frame::new(captures.code.get(), captures.environment.get(), parent, stack.top(), 0, callee, false);
        let frame = cx.heap().try_alloc(frame)?;
        let base = stack.push_frame(code.registers.max(1))
            .ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
        // The caller's register window stays rooted below the new frame.
        // push_frame has already filled missing arguments with undefined.
        for i in 0..body.parameters.get().len().min(args.len()) {
            cx.poll()?;
            stack.set(base + offset + i, args.get(cx, i));
        }
        return Ok(frame);
    }
    let args = args.collect(cx)?;
    let receiver = if constructing {
        if !function.constructible.get() { return Err(cx.type_error("not a constructor")); }
        let proto = cx.get(target, cx.key("prototype")?)?;
        cx.object_with_prototype(if proto.downcast::<Object>().is_some() { proto } else { cx.intrinsic(Intrinsic::ObjectPrototype) })?
    } else if code.arrow {
        captures.environment.get().borrow().ok_or(Limit)?.receiver.get()
    } else if code.strict { this }
    else if this.same_bits(Value::undefined()) || this.same_bits(Value::null()) { cx.global_this() }
    else { cx.to_object(this)? };
    let bindings = cx.object_with_prototype(Value::null())?;
    let params = body.parameters.get();
    let mut rest = Value::undefined();
    if code.rest {
        rest = cx.array()?;
        for (j, i) in (params.len().saturating_sub(1)..args.len()).enumerate() {
            cx.poll()?;
            let key = cx.key(&j.to_string())?;
            cx.define(rest, key, args.get(i).expect("argument list remains live during parameter binding"))?;
        }
    }
    let argument = |i| if code.rest && i + 1 == params.len() { rest } else { args.get(i).unwrap_or(Value::undefined()) };
    for i in 0..params.len() {
        cx.poll()?;
        let key = params.get(i).expect("parameters are immutable during binding");
        cx.define(bindings, key, if code.parameter_defaults { Value::hole() } else { argument(i) })?;
    }
    if code.arguments && !code.arrow && !cx.has(bindings, cx.key("arguments")?)? {
        let arguments = cx.object()?;
        cx.define_property(arguments, cx.key("length")?, Descriptor::data(Value::number(args.len() as f64), Attributes::METHOD))?;
        for i in 0..args.len() {
            cx.poll()?;
            cx.define(arguments, Key::index(i as u32).ok_or(Limit)?, args.get(i).ok_or(Limit)?)?;
        }
        let callee_descriptor = if !code.strict && !code.rest && !code.parameter_defaults {
            Descriptor::data(callee, Attributes::METHOD)
        } else {
            let throw = cx.intrinsic(Intrinsic::ThrowTypeError);
            Descriptor { get: Some(throw), set: Some(throw), enumerable: Some(false), configurable: Some(false),
                ..Descriptor::default() }
        };
        cx.define_property(arguments, cx.key("callee")?, callee_descriptor)?;
        cx.define_property(arguments, cx.well_known(js_runtime::Symbol::Iterator)?,
            Descriptor::data(cx.intrinsic(Intrinsic::ArrayPrototypeValues), Attributes::METHOD))?;
        cx.define(bindings, cx.key("arguments")?, arguments)?;
    }
    let environment = cx.heap().try_alloc(Environment::new(Some(captures.environment.get()), bindings, receiver, bindings, false))?;
    let stack = cx.heap().registers();
    let frame = cx.heap().try_alloc(Frame::new(captures.code.get(), environment, parent, stack.top(), 0, callee, constructing))?;
    let base = stack.push_frame(code.registers.max(1))
        .ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
    if code.parameter_defaults || code.parameter_base.is_some() {
        let offset = code.parameter_base.unwrap_or(0);
        for i in 0..params.len() {
            cx.poll()?;
            stack.set(base + offset + i, argument(i));
        }
    }
    Ok(frame)
}

pub fn invoke(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let list = cx.list();
    for i in 0..args.count() {
        cx.poll()?;
        list.push(cx.heap(), args.get(i))?;
    }
    let top = cx.heap().registers().top();
    let result = enter(cx, None, args.callee(), args.this(), args.new_target(), Incoming::Collected(list))
        .and_then(|frame| dispatch(cx, frame));
    cx.heap().registers().truncate(top);
    result
}

/// Compile a dynamic function in the current realm's global environment.
///
/// # Errors
/// Returns conversion errors, syntax errors and uncatchable stops unchanged.
pub fn compile_function(
    cx: &Context, args: Args<'_>, parse: impl Fn(&[u16]) -> JsResult<js_parser::Program>,
) -> JsResult<Value> {
    if args.callee().same_bits(cx.intrinsic(Intrinsic::GeneratorFunction)) {
        return super::generators::compile_function(cx, args);
    }
    if args.callee().same_bits(cx.intrinsic(Intrinsic::AsyncFunction))
        || args.callee().same_bits(cx.intrinsic(Intrinsic::AsyncGeneratorFunction)) {
        return super::r#async::compile_function(cx, args);
    }
    if !cx.heap().has_stack_space(8 << 20) { return Err(cx.range_error("Maximum call stack size exceeded")); }
    let count = args.count().saturating_sub(1);
    let mut head = cx.string("function anonymous(")?;
    for i in 0..count {
        cx.poll()?;
        if i != 0 { head = cx.concat(head, cx.string(",")?)?; }
        head = cx.concat(head, cx.to_string(args.get(i))?)?;
    }
    let body = if args.count() == 0 { cx.string("")? } else { cx.to_string(args.get(count))? };
    head = cx.concat(head, cx.string("\n) {\n")?)?;
    let end = cx.string("\n}")?;
    let one_function = |source, parameters_only| {
        cx.with_str(source, |units| {
            let program = parse(units)?;
            if let [id] = program.body.as_slice()
                && let js_parser::Kind::Function(f) = &program.node(*id).kind
                && program.node(*id).end == units.len() && (!parameters_only || f.body.is_empty()) {
                return Ok(program);
            }
            Err(cx.syntax_error("Unexpected token"))
        })?
    };
    let source = cx.concat(cx.concat(head, body)?, end)?;
    cx.check_compilation(js_runtime::Compilation::Function, source)?;
    if count != 0 { one_function(cx.concat(head, end)?, true)?; }
    let program = one_function(source, false)?;
    let id = *program.body.first().expect("validated a single function declaration");
    let js_parser::Kind::Function(f) = &program.node(id).kind else {
        unreachable!("validated a function declaration")
    };
    if !f.patterns.is_empty() { return Err(cx.unsupported("non-simple parameters")); }
    let compiled = crate::compile::generate(cx, &program, source, Some((id, f)))?;
    let result = closure(cx, compiled.into(), global_environment(cx)?)?;
    if !args.new_target().same_bits(Value::undefined()) && !args.new_target().same_bits(args.callee()) {
        let proto = cx.get(args.new_target(), cx.key("prototype")?)?;
        if proto.downcast::<Object>().is_some() { cx.set_prototype(result, proto)?; }
    }
    Ok(result)
}

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, instruction: crate::compile::functions::Opcode,
) -> JsResult<js_runtime::Value> {
    use crate::compile::functions::Opcode;
    Err(cx.unsupported(match instruction {
        Opcode::Parameters => "non-simple parameters",
        Opcode::NewTarget => "new.target",
        Opcode::Tagged => "tagged templates",
        Opcode::Spread => "spread arguments",
    }))
}

pub(super) fn capture_stack(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.unsupported("Error.captureStackTrace"))
}
