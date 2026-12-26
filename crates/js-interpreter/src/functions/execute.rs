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
    cx.name_function(function, &code.name, body.parameters.get().len() as u32)?;
    if constructible {
        let prototype = cx.object()?;
        cx.define_property(prototype, cx.key("constructor")?, Descriptor::data(function, Attributes::METHOD))?;
        cx.define_property(function, cx.key("prototype")?, Descriptor::data(prototype, Attributes::WRITABLE))?;
    }
    Ok(function)
}

pub(super) fn enter(cx: &Context, parent: Option<Gc<Frame>>, callee: Value, this: Value, target: Value, args: List) -> JsResult<Gc<Frame>> {
    cx.check_stack()?;
    let function = callee.downcast::<Function>().and_then(Gc::borrow).ok_or(Limit)?;
    let captures = function.data.get().downcast::<Captures>().and_then(Gc::borrow).ok_or(Limit)?;
    let body = captures.code.get().borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let constructing = !target.same_bits(Value::undefined());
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
    for i in 0..params.len() {
        cx.poll()?;
        let key = cx.to_property_key(params.get(i).ok_or(Limit)?)?;
        cx.define(bindings, key, args.get(i).unwrap_or(Value::undefined()))?;
    }
    if code.arguments && !code.arrow && !cx.has(bindings, cx.key("arguments")?)? {
        let arguments = cx.object()?;
        cx.define_property(arguments, cx.key("length")?, Descriptor::data(Value::number(args.len() as f64), Attributes::METHOD))?;
        for i in 0..args.len() {
            cx.poll()?;
            cx.define(arguments, Key::index(i as u32).ok_or(Limit)?, args.get(i).ok_or(Limit)?)?;
        }
        if !code.strict {
            cx.define_property(arguments, cx.key("callee")?, Descriptor::data(callee, Attributes::METHOD))?;
        }
        cx.define(bindings, cx.key("arguments")?, arguments)?;
    }
    let environment = cx.heap().try_alloc(Environment::new(Some(captures.environment.get()), bindings, receiver, bindings, false))?;
    let base = cx.heap().registers().push_frame(code.registers.max(1))
        .ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
    Ok(cx.heap().try_alloc(Frame::new(captures.code.get(), environment, parent, base, 0, callee, constructing))?)
}

pub fn invoke(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let list = cx.list();
    for i in 0..args.count() {
        cx.poll()?;
        list.push(cx.heap(), args.get(i))?;
    }
    let top = cx.heap().registers().top();
    let result = enter(cx, None, args.callee(), args.this(), args.new_target(), list)
        .and_then(|frame| dispatch(cx, frame));
    cx.heap().registers().truncate(top);
    result
}

pub(super) fn compile_function(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.unsupported("Function"))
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
