//! Partial port of V8 src/interpreter/interpreter-generator.cc: synchronous register dispatch.
//! Partial port of V8 src/execution/frames.cc: interpreted activations only.

use super::{Bytecode, Instruction::*};
use js_parser::Op;
use js_runtime::{Args, Context, Descriptor, Function, Gc, Intrinsic, JsResult, Key, Lease, Limit, List, Object, Value, cell};

cell! { struct Environment {
    parent: Option<Gc<Environment>>, bindings: Value, receiver: Value
} }
cell! { struct Captures { code: Gc<Bytecode>, environment: Gc<Environment> } }
cell! { struct Frame {
    code: Gc<Bytecode>, environment: Gc<Environment>, parent: Option<Gc<Frame>>,
    base: usize, pc: usize, callee: Value, constructing: bool
} }

fn resolve(cx: &Context, mut scope: Gc<Environment>, key: Key) -> JsResult<Option<Value>> {
    loop {
        cx.poll()?;
        let env = scope.borrow().ok_or(Limit)?;
        if cx.has(env.bindings.get(), key)? { return Ok(Some(env.bindings.get())); }
        let Some(parent) = env.parent.get() else { return Ok(None); };
        scope = parent;
    }
}

fn closure(cx: &Context, compiled: Value, environment: Gc<Environment>) -> JsResult<Value> {
    let bytecode = compiled.downcast::<Bytecode>().ok_or(Limit)?;
    let data = cx.heap().try_alloc(Captures::new(bytecode, environment))?;
    let body = bytecode.borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let function = cx.script_function(body.source.get(), code.start, code.end, data.into())?;
    let constructible = !code.arrow && !code.method;
    function.downcast::<Function>().and_then(Gc::borrow).ok_or(Limit)?.constructible.set(constructible);
    cx.name_function(function, &code.name, body.parameters.get().len() as u32)?;
    if constructible {
        let prototype = cx.object()?;
        cx.define_property(prototype, cx.key("constructor")?, Descriptor::data(function, true, false, true))?;
        cx.define_property(function, cx.key("prototype")?, Descriptor::data(prototype, true, false, false))?;
    }
    Ok(function)
}

fn enter(cx: &Context, parent: Option<Gc<Frame>>, callee: Value, this: Value, target: Value, args: List) -> JsResult<Gc<Frame>> {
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
    let environment = cx.heap().try_alloc(Environment::new(Some(captures.environment.get()), bindings, receiver))?;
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

pub(super) fn run(cx: &Context, bytecode: Gc<Bytecode>) -> JsResult<Value> {
    let body = bytecode.borrow().ok_or(Limit)?;
    let env = cx.heap().try_alloc(Environment::new(None, cx.global(), cx.global_this()))?;
    let frame = cx.heap().try_alloc(Frame::new(bytecode, env, None, cx.heap().registers().top(), 0, Value::undefined(), false))?;
    let base = cx.heap().registers().push_frame(body.code.get().get().registers)
        .ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
    let result = dispatch(cx, frame);
    cx.heap().registers().truncate(base);
    result
}

enum Control { Enter(Gc<Frame>), Return(Value) }

fn dispatch(cx: &Context, mut current: Gc<Frame>) -> JsResult<Value> {
    let mut acc = Value::undefined();
    loop {
        cx.poll()?;
        let frame = current.borrow().ok_or(Limit)?;
        match execute(cx, current, &frame, acc)? {
            Control::Enter(child) => {
                current = child;
                acc = Value::undefined();
            }
            Control::Return(value) => {
                acc = if frame.constructing.get() && value.downcast::<Object>().is_none() {
                    frame.environment.get().borrow().ok_or(Limit)?.receiver.get()
                } else { value };
                cx.heap().registers().truncate(frame.base.get());
                let Some(parent) = frame.parent.get() else { return Ok(acc); };
                current = parent;
            }
        }
    }
}

fn execute(cx: &Context, current: Gc<Frame>, frame: &Lease<Frame>, mut acc: Value) -> JsResult<Control> {
    let body = frame.code.get().borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let registers = cx.heap().registers();
    let base = frame.base.get();
    let constant = |i| body.constants.get().get(i).ok_or(Limit);
    let env = frame.environment.get();
    loop {
        cx.poll()?;
        let pc = frame.pc.get();
        let instruction = *code.instructions.as_slice().get(pc).ok_or(Limit)?;
        frame.pc.set(pc + 1);
        match instruction {
            Constant(i) => acc = constant(i)?,
            Load(i) => {
                let key = cx.to_property_key(constant(i)?)?;
                let object = resolve(cx, env, key)?.ok_or_else(|| cx.reference_error("is not defined"))?;
                acc = cx.get(object, key)?;
            }
            Save(i) => { registers.set(base + i, acc); }
            This => acc = env.borrow().ok_or(Limit)?.receiver.get(),
            Closure(i) => acc = closure(cx, constant(i)?, env)?,
            Declare(i) => cx.define(env.borrow().ok_or(Limit)?.bindings.get(), cx.to_property_key(constant(i)?)?, acc)?,
            Throw => return Err(cx.throw(acc)),
            Binary(Op::Add, i) => acc = cx.add(registers.get(base + i), acc)?,
            Binary(op, _) => return Err(cx.unsupported(op.as_str())),
            Call(i, count) => {
                let args = cx.list();
                for j in 0..count {
                    cx.poll()?;
                    args.push(cx.heap(), registers.get(base + i + 1 + j))?;
                }
                let callee = registers.get(base + i);
                let receiver = Value::undefined();
                if let Some(f) = callee.downcast::<Function>().and_then(Gc::borrow)
                    && f.native.get().is_none() && Value::from(cx.realm()).same_bits(f.realm.get().into()) {
                    let child = enter(cx, Some(current), callee, receiver, Value::undefined(), args)?;
                    return Ok(Control::Enter(child));
                }
                acc = cx.call_list(callee, receiver, args)?;
            }
            End | Return => return Ok(Control::Return(acc)),
            Unsupported(name) => return Err(cx.unsupported(name)),
        }
    }
}
