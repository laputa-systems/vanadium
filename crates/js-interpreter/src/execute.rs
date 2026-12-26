//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.
//! Partial port of V8 src/execution/frames.cc: interpreted activations only.

#[path = "objects/execute.rs"]
mod objects;
#[path = "loops/execute.rs"]
mod loops;
#[path = "operators/execute.rs"]
mod operators;
use super::{Bytecode, Instruction::*};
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
    if code.arguments && !code.arrow && !cx.has(bindings, cx.key("arguments")?)? {
        let arguments = cx.object()?;
        cx.define_property(arguments, cx.key("length")?, Descriptor::data(Value::number(args.len() as f64), true, false, true))?;
        for i in 0..args.len() {
            cx.poll()?;
            cx.define(arguments, Key::index(i as u32).ok_or(Limit)?, args.get(i).ok_or(Limit)?)?;
        }
        cx.define(bindings, cx.key("arguments")?, arguments)?;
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
    let realm = cx.realm().borrow().ok_or(Limit)?;
    let env = if let Some(lexical) = realm.state.get().downcast::<Environment>() { lexical }
        else {
            let global = cx.heap().try_alloc(Environment::new(None, cx.global(), cx.global_this()))?;
            let bindings = cx.object_with_prototype(Value::null())?;
            let lexical = cx.heap().try_alloc(Environment::new(Some(global), bindings, cx.global_this()))?;
            realm.state.set(lexical.into());
            lexical
        };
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
        let result = match execute(cx, current, &frame, acc) {
            Ok(result) => result,
            Err(error) => {
                acc = error.exception()?;
                loop {
                    cx.poll()?;
                    let unwinding = current.borrow().ok_or(Limit)?;
                    let pc = unwinding.pc.get().saturating_sub(1);
                    let code = unwinding.code.get().borrow().ok_or(Limit)?.code.get().get();
                    if let Some(handler) = code.handlers.as_slice().iter().find(|h| h.start <= pc && pc < h.end) {
                        let saved = cx.heap().registers().get(unwinding.base.get() + handler.saved);
                        unwinding.environment.set(saved.downcast::<Environment>().ok_or(Limit)?);
                        unwinding.pc.set(handler.target);
                        break;
                    }
                    cx.heap().registers().truncate(unwinding.base.get());
                    current = unwinding.parent.get().ok_or(error)?;
                }
                continue;
            }
        };
        match result {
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
    loop {
        let env = frame.environment.get();
        cx.poll()?;
        let pc = frame.pc.get();
        let instruction = code.instructions.as_slice().get(pc).ok_or(Limit)?.get();
        frame.pc.set(pc + 1);
        match instruction {
            Constant(i) => acc = constant(i)?,
            Load(i) | LoadOrUndefined(i) => {
                let key = cx.to_property_key(constant(i)?)?;
                acc = match resolve(cx, env, key)? {
                    Some(object) => {
                        let value = cx.get(object, key)?;
                        if value.same_bits(Value::hole()) { return Err(cx.reference_error("Cannot access before initialization")); }
                        value
                    }
                    None if matches!(instruction, LoadOrUndefined(_)) => Value::undefined(),
                    None => return Err(cx.reference_error("is not defined")),
                };
            }
            Set(i) => {
                let key = cx.to_property_key(constant(i)?)?;
                let object = match resolve(cx, env, key)? {
                    Some(object) => object,
                    None if code.strict => return Err(cx.reference_error("is not defined")),
                    None => cx.global(),
                };
                let global = object.same_bits(cx.global());
                if !global && cx.get(object, key)?.same_bits(Value::hole()) {
                    return Err(cx.reference_error("Cannot access before initialization"));
                }
                if !cx.set_with_receiver(object, key, acc, object)? && (code.strict || !global) {
                    return Err(cx.type_error("Cannot assign to read only property"));
                }
            }
            Restore(i) => acc = registers.get(base + i),
            ObjectLiteral => acc = cx.object()?,
            ArrayLiteral(length) => {
                acc = cx.array()?;
                cx.set(acc, cx.key("length")?, Value::number(length as f64))?;
            }
            Element(i, index) => cx.define(registers.get(base + i), Key::index(index).ok_or(Limit)?, acc)?,
            Define(i, method) => objects::define(cx, registers.get(base + i), registers.get(base + i + 1), acc, method)?,
            SetPrototype(i) => {
                if acc.downcast::<Object>().is_some() || acc.same_bits(Value::null()) {
                    cx.set_prototype(registers.get(base + i), acc)?;
                }
            }
            ToString => acc = cx.to_string(acc)?,
            CheckBase(i) => {
                let base = registers.get(base + i);
                if base.same_bits(Value::null()) || base.same_bits(Value::undefined()) {
                    return Err(cx.type_error("Cannot read properties of null or undefined"));
                }
            }
            ToKey => acc = cx.key_value(cx.to_property_key(acc)?)?,
            Get(i) => {
                let receiver = registers.get(base + i);
                let key = cx.to_property_key(acc)?;
                acc = if let Some(f) = frame.callee.get().downcast::<Function>() {
                    cx.get_cached(f, pc, receiver, key)?
                } else { cx.get(receiver, key)? };
            }
            Put(i) => {
                let receiver = registers.get(base + i);
                let key = cx.to_property_key(registers.get(base + i + 1))?;
                if code.strict && let Some(f) = frame.callee.get().downcast::<Function>() {
                    cx.set_cached(f, pc, receiver, key, acc)?;
                } else if !cx.set_with_receiver(cx.to_object(receiver)?, key, acc, receiver)? && code.strict {
                    return Err(cx.type_error("Cannot assign to read only property"));
                }
            }
            Delete(i) => {
                let object = cx.to_object(registers.get(base + i))?;
                let deleted = cx.delete(object, cx.to_property_key(acc)?)?;
                if !deleted && code.strict { return Err(cx.type_error("Cannot delete property")); }
                acc = Value::bool(deleted);
            }
            Enumerate => acc = loops::enumerate(cx, acc)?,
            NextKey(reg, done) => {
                if let Some(value) = loops::next(cx, registers.get(base + reg))? { acc = value; }
                else { frame.pc.set(done); }
            }
            Jump(to) => frame.pc.set(to),
            Branch(test, to) => if cx.to_boolean(acc) == test { frame.pc.set(to); },
            CopyProperties(i) => objects::copy_properties(cx, registers.get(base + i), acc)?,
            RestoreEnvironment(i) => frame.environment.set(registers.get(base + i).downcast::<Environment>().ok_or(Limit)?),
            NextIteration => {
                let old = env.borrow().ok_or(Limit)?;
                let source = old.bindings.get();
                let bindings = cx.object_with_prototype(Value::null())?;
                let keys = cx.own_keys(source)?;
                for i in 0..keys.len() {
                    cx.poll()?;
                    let key = keys.get(i).ok_or(Limit)?;
                    cx.define_property(bindings, key, cx.own_property(source, key)?.ok_or(Limit)?)?;
                }
                frame.environment.set(cx.heap().try_alloc(Environment::new(old.parent.get(), bindings, old.receiver.get()))?);
            }
            SaveEnvironment(i) => { registers.set(base + i, env.into()); }
            Catch(_) | EnterScope => {
                let bindings = cx.object_with_prototype(Value::null())?;
                if let Catch(Some(i)) = instruction { cx.define(bindings, cx.to_property_key(constant(i)?)?, acc)?; }
                let receiver = env.borrow().ok_or(Limit)?.receiver.get();
                frame.environment.set(cx.heap().try_alloc(Environment::new(Some(env), bindings, receiver))?);
            }
            ExitScope => frame.environment.set(env.borrow().ok_or(Limit)?.parent.get().ok_or(Limit)?),
            Numeric => acc = operators::numeric(cx, acc)?,
            InvalidTarget => return Err(cx.reference_error("Invalid left-hand side in assignment")),
            BranchNullish(to) => if acc.same_bits(Value::null()) || acc.same_bits(Value::undefined()) { frame.pc.set(to); },
            BranchDefined(to) => if !acc.same_bits(Value::null()) && !acc.same_bits(Value::undefined()) { frame.pc.set(to); },
            Unary(op) => acc = operators::unary(cx, op, acc)?,
            Save(i) => { registers.set(base + i, acc); }
            This => acc = env.borrow().ok_or(Limit)?.receiver.get(),
            Closure(i) => acc = closure(cx, constant(i)?, env)?,
            Variable(i) | Declare(i) => {
                let key = cx.to_property_key(constant(i)?)?;
                let global = Value::from(env).same_bits(cx.realm().borrow().ok_or(Limit)?.state.get());
                let target = if global { cx.global() } else { env.borrow().ok_or(Limit)?.bindings.get() };
                let existing = cx.own_property(target, key)?;
                if existing.is_none() {
                    if !cx.is_extensible(target)? { return Err(cx.type_error("Cannot declare global variable")); }
                    let value = if matches!(instruction, Variable(_)) { Value::undefined() } else { acc };
                    cx.define_property(target, key, Descriptor::data(value, true, true, !global))?;
                } else if matches!(instruction, Declare(_)) { cx.set(target, key, acc)?; }
            }
            Lexical(i) => {
                let bindings = env.borrow().ok_or(Limit)?.bindings.get();
                let key = cx.to_property_key(constant(i)?)?;
                if cx.has(bindings, key)? { return Err(cx.syntax_error("Identifier has already been declared")); }
                cx.define(bindings, key, Value::hole())?;
            }
            Initialize(i, writable) => {
                let bindings = env.borrow().ok_or(Limit)?.bindings.get();
                let key = cx.to_property_key(constant(i)?)?;
                cx.define_property(bindings, key, Descriptor::data(acc, writable, false, false))?;
            }
            InferName(i) => {
                cx.define_property(acc, cx.key("name")?, Descriptor::data(constant(i)?, false, false, true))?;
            }
            Throw => return Err(cx.throw(acc)),
            Binary(op, i) => acc = operators::binary(cx, op, registers.get(base + i), acc)?,
            Call(i, count) | Construct(i, count) => {
                let args = cx.list();
                for j in 0..count {
                    cx.poll()?;
                    args.push(cx.heap(), registers.get(base + i + 2 + j))?;
                }
                let callee = registers.get(base + i);
                let receiver = registers.get(base + i + 1);
                let construct = matches!(instruction, Construct(..));
                let target = if construct { callee } else { Value::undefined() };
                if let Some(f) = callee.downcast::<Function>().and_then(Gc::borrow)
                    && f.native.get().is_none() && Value::from(cx.realm()).same_bits(f.realm.get().into()) {
                    let child = enter(cx, Some(current), callee, receiver, target, args)?;
                    return Ok(Control::Enter(child));
                }
                acc = if construct { cx.construct_list(callee, args, target)? }
                    else { cx.call_list(callee, receiver, args)? };
            }
            End | Return => return Ok(Control::Return(acc)),
            Unsupported(name) => return Err(cx.unsupported(name)),
        }
    }
}
