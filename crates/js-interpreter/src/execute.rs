//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.
//! Partial port of V8 src/execution/frames.cc: interpreted activations only, without stack walking.
//! Partial port of V8 src/ic/ic.cc: no polymorphic handlers or lexical binding caches.

#[path = "globals.rs"]
mod globals;
#[path = "objects/execute.rs"]
mod objects;
#[path = "functions/execute.rs"]
mod functions;
#[path = "disposal/execute.rs"]
mod disposal;
#[path = "modules/execute.rs"]
mod modules;
#[path = "eval/execute.rs"]
mod eval;
#[path = "destructuring/execute.rs"]
mod destructuring;
#[path = "async/execute.rs"]
mod r#async;
#[path = "generators/execute.rs"]
mod generators;
#[path = "classes/execute.rs"]
mod classes;
#[path = "loops/execute.rs"]
mod loops;
#[path = "operators/execute.rs"]
mod operators;
use super::{Bytecode, Instruction::*};
use js_runtime::{Attributes, Context, Descriptor, Function, Gc, JsResult, Key, Lease, Limit, Object, Value, cell};

cell! { struct Values { items: js_runtime::List } }

cell! { struct Environment {
    parent: Option<Gc<Environment>>, bindings: Value, receiver: Value, variables: Value, named: bool
} }
cell! { struct Captures { code: Gc<Bytecode>, environment: Gc<Environment> } }
cell! { struct Frame {
    code: Gc<Bytecode>, environment: Gc<Environment>, parent: Option<Gc<Frame>>,
    base: usize, pc: usize, callee: Option<Gc<Function>>, constructing: bool, realm: Gc<js_runtime::Realm>
} }

fn read_binding(cx: &Context, mut scope: Gc<Environment>, key: Key, frame: &Frame, site: usize) -> JsResult<Option<Value>> {
    loop {
        cx.poll()?;
        let env = scope.borrow().expect("the active frame traces its environment chain");
        let Some(parent) = env.parent.get() else {
            return cx.global_binding(frame.callee.get(), site, key);
        };
        if let Some(binding) = cx.own_property(env.bindings.get(), key)? {
            let value = binding.value.expect("declarative bindings are ordinary data properties");
            if value.same_bits(Value::hole()) { return Err(cx.reference_error("Cannot access before initialization")); }
            return Ok(Some(value));
        }
        scope = parent;
    }
}

fn resolve(cx: &Context, mut scope: Gc<Environment>, key: Key) -> JsResult<Option<(Value, bool)>> {
    loop {
        cx.poll()?;
        let env = scope.borrow().ok_or(Limit)?;
        if cx.has(env.bindings.get(), key)? { return Ok(Some((env.bindings.get(), env.named.get()))); }
        let Some(parent) = env.parent.get() else { return Ok(None); };
        scope = parent;
    }
}

use functions::{closure, enter};
pub use modules::evaluate_module;
pub use functions::compile_function;

/// Supply the runtime entry points, using the engine's dynamic function parser.
pub fn hooks(compile_function: js_runtime::Builtin) -> js_runtime::Hooks {
    js_runtime::Hooks {
        call: functions::invoke,
        construct: functions::invoke,
        compile_function,
        eval: eval::evaluate,
        resume: generators::resume,
        capture_stack: functions::capture_stack,
        import: modules::import,
        evaluate_module: modules::evaluate,
    }
}

fn global_environment(cx: &Context) -> JsResult<Gc<Environment>> {
    Ok(globals::current(cx)?.lexical.get())
}

pub(super) fn run(cx: &Context, bytecode: Gc<Bytecode>) -> JsResult<Value> {
    let body = bytecode.borrow().ok_or(Limit)?;
    let global = globals::current(cx)?;
    global.instantiate(cx, &body)?;
    let env = global.lexical.get();
    let frame = cx.heap().try_alloc(Frame::new(bytecode, env, None, cx.heap().registers().top(), 0, None, false, cx.realm()))?;
    let base = cx.heap().registers().push_frame(body.code.get().get().registers)
        .ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
    let result = dispatch(cx, frame);
    cx.heap().registers().truncate(base);
    result
}

struct Pinned<T> {
    handle: Gc<T>,
    slot: Lease<T>,
}

impl<T: js_runtime::Trace> Pinned<T> {
    fn new(handle: Gc<T>) -> Option<Self> {
        Some(Self { handle, slot: handle.borrow()? })
    }
}

impl Frame {
    fn activate(self, cx: &Context, returned: Option<Pinned<Self>>) -> JsResult<Gc<Self>> {
        let Some(Pinned { handle, slot }) = returned else { return Ok(cx.heap().try_alloc(self)?); };
        slot.code.set(self.code.get());
        slot.environment.set(self.environment.get());
        slot.parent.set(self.parent.get());
        slot.base.set(self.base.get());
        slot.pc.set(self.pc.get());
        slot.callee.set(self.callee.get());
        slot.constructing.set(self.constructing.get());
        slot.realm.set(self.realm.get());
        Ok(handle)
    }
}

enum Control { Enter(Gc<Frame>), Return(Value) }

fn dispatch(cx: &Context, mut current: Gc<Frame>) -> JsResult<Value> {
    let mut acc = Value::undefined();
    let root = current.borrow().ok_or(Limit)?;
    let outer = root.environment.get();
    let mut returned = None;
    loop {
        cx.poll()?;
        let frame = current.borrow().ok_or(Limit)?;
        let mut run = || execute(cx, current, &frame, acc, &mut returned);
        let realm = frame.realm.get();
        let control = if !Value::from(cx.realm()).same_bits(realm.into()) {
            cx.in_realm(realm, run)
        } else { run() };
        let result = match control {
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
                frame.code.set(root.code.get());
                frame.environment.set(outer);
                frame.realm.set(root.realm.get());
                frame.parent.set(None);
                frame.callee.set(None);
                returned = Some(Pinned { handle: current, slot: frame });
                current = parent;
            }
        }
    }
}

fn execute(cx: &Context, current: Gc<Frame>, frame: &Lease<Frame>, mut acc: Value, returned: &mut Option<Pinned<Frame>>) -> JsResult<Control> {
    let body = frame.code.get().borrow().ok_or(Limit)?;
    let code = body.code.get().get();
    let registers = cx.heap().registers();
    let base = frame.base.get();
    let list = |i: usize| registers.get(base + i).downcast::<Values>().and_then(Gc::borrow)
        .expect("a collection register holds its initialized list").items.get();
    let name = |i| body.names.get().get(i).expect("binding opcodes reference pooled names");
    let constant = |i| body.constants.get().get(i).ok_or(Limit);
    if frame.pc.get() == 0 && !code.block_functions.as_slice().is_empty() {
        let variables = frame.environment.get().borrow().ok_or(Limit)?.variables.get();
        for &i in code.block_functions.as_slice() {
            cx.poll()?;
            let key = name(i);
            if variables.same_bits(cx.global()) {
                globals::current(cx)?.annex_var(cx, key)?;
            } else if cx.own_property(variables, key)?.is_none() && cx.is_extensible(variables)? {
                cx.define_property(variables, key, Descriptor::data(Value::undefined(), Attributes::VARIABLE))?;
            }
        }
    }
    loop {
        let env = frame.environment.get();
        cx.poll()?;
        let pc = frame.pc.get();
        let instruction = code.instructions.as_slice().get(pc).ok_or(Limit)?.get();
        frame.pc.set(pc + 1);
        match instruction {
            Constant(i) => acc = constant(i)?,
            Load(i) | LoadOrUndefined(i) => {
                let key = name(i);
                acc = match read_binding(cx, env, key, frame, pc)? {
                    Some(value) => value,
                    None if matches!(instruction, LoadOrUndefined(_)) => Value::undefined(),
                    None => return Err(cx.reference_error("is not defined")),
                };
            }
            Set(i) => {
                let key = name(i);
                let (object, named) = match resolve(cx, env, key)? {
                    Some(object) => object,
                    None if code.strict => return Err(cx.reference_error("is not defined")),
                    None => (cx.global(), false),
                };
                let global = object.same_bits(cx.global());
                if !global && cx.get(object, key)?.same_bits(Value::hole()) {
                    return Err(cx.reference_error("Cannot access before initialization"));
                }
                if !cx.set_with_receiver(object, key, acc, object)? && (code.strict || (!global && !named)) {
                    return Err(cx.type_error("Cannot assign to read only property"));
                }
            }
            Restore(i) => acc = registers.get(base + i),
            RegExpLiteral(source, flags) => acc = cx.regexp_literal(constant(source)?, constant(flags)?)?,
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
            ToKey => acc = cx.key_value(cx.to_property_key(acc)?)?,
            Get(i) => {
                let receiver = registers.get(base + i);
                if receiver.same_bits(Value::null()) || receiver.same_bits(Value::undefined()) {
                    return Err(cx.type_error("Cannot read properties of null or undefined"));
                }
                let key = cx.to_property_key(acc)?;
                acc = if let Some(f) = frame.callee.get() {
                    cx.get_cached(f, pc, receiver, key)?
                } else { cx.get(receiver, key)? };
            }
            Put(i) => {
                let receiver = registers.get(base + i);
                let object = cx.to_object(receiver)?;
                let key = cx.to_property_key(registers.get(base + i + 1))?;
                if code.strict && object.same_bits(receiver) && let Some(f) = frame.callee.get() {
                    cx.set_cached(f, pc, receiver, key, acc)?;
                } else if !cx.set_with_receiver(object, key, acc, receiver)? && code.strict {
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
            InvokeFinally(cleanup, state) => {
                registers.set(base + state, Value::number(frame.pc.get() as f64));
                registers.set(base + state + 1, acc);
                frame.pc.set(cleanup);
            }
            ResumeFinally(state) => {
                let pc = registers.get(base + state).as_number().expect("finally resumes its saved instruction pointer");
                frame.pc.set(pc as usize);
                acc = registers.get(base + state + 1);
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
                frame.environment.set(cx.heap().try_alloc(Environment::new(old.parent.get(), bindings, old.receiver.get(), old.variables.get(), false))?);
            }
            SaveEnvironment(i) => { registers.set(base + i, env.into()); }
            EnterBody => {
                let params = env.borrow().expect("the frame keeps its parameter environment live");
                let bindings = params.variables.get();
                let body = Environment::new(Some(env), bindings, params.receiver.get(), bindings, false);
                frame.environment.set(cx.heap().try_alloc(body)?);
            }
            Catch(_) | EnterScope => {
                let bindings = cx.object_with_prototype(Value::null())?;
                if let Catch(Some(i)) = instruction { cx.define(bindings, name(i), acc)?; }
                let receiver = env.borrow().ok_or(Limit)?.receiver.get();
                frame.environment.set(cx.heap().try_alloc(Environment::new(Some(env), bindings, receiver, env.borrow().ok_or(Limit)?.variables.get(), false))?);
            }
            ExitScope => frame.environment.set(env.borrow().ok_or(Limit)?.parent.get().ok_or(Limit)?),
            Numeric => acc = operators::numeric(cx, acc)?,
            InvalidTarget => return Err(cx.reference_error("Invalid left-hand side in assignment")),
            BranchNullish(to) => if acc.same_bits(Value::null()) || acc.same_bits(Value::undefined()) { frame.pc.set(to); },
            BranchNotUndefined(to) => if !acc.same_bits(Value::undefined()) { frame.pc.set(to); },
            BranchDefined(to) => if !acc.same_bits(Value::null()) && !acc.same_bits(Value::undefined()) { frame.pc.set(to); },
            Unary(op) => acc = operators::unary(cx, op, acc)?,
            Save(i) => { registers.set(base + i, acc); }
            Clear(i) => { registers.set(base + i, Value::undefined()); }
            This => acc = env.borrow().ok_or(Limit)?.receiver.get(),
            Closure(i) => acc = closure(cx, constant(i)?, env)?,
            CopyBlockFunction(i) => {
                let env = env.borrow().ok_or(Limit)?;
                let key = name(i);
                let variables = env.variables.get();
                if variables.same_bits(cx.global()) && !globals::current(cx)?.declared(cx, key)? { continue; }
                let function = cx.get(env.bindings.get(), key)?;
                cx.set_with_receiver(variables, key, function, variables)?;
            }
            Variable(i) | Declare(i) => {
                let key = name(i);
                if frame.callee.get().is_none()
                    && Value::from(env).same_bits(global_environment(cx)?.into()) {
                    if !cx.define_property(cx.global(), key, Descriptor::data(acc, Attributes::VARIABLE))? {
                        return Err(cx.type_error("Cannot redefine property"));
                    }
                } else {
                    let target = env.borrow().expect("the frame traces its environment").bindings.get();
                    if cx.own_property(target, key)?.is_none() {
                        let value = if matches!(instruction, Declare(_)) { acc }
                        else if code.parameter_defaults {
                            let params = env.borrow().and_then(|body| body.parent.get()).and_then(Gc::borrow)
                                .expect("body declarations immediately follow parameter initialization");
                            cx.get(params.bindings.get(), key)?
                        } else { Value::undefined() };
                        cx.define(target, key, value)?;
                    } else if matches!(instruction, Declare(_)) { cx.set(target, key, acc)?; }
                }
            }
            Lexical(i) => {
                let bindings = env.borrow().ok_or(Limit)?.bindings.get();
                let key = name(i);
                if cx.has(bindings, key)? { return Err(cx.syntax_error("Identifier has already been declared")); }
                cx.define(bindings, key, Value::hole())?;
            }
            Initialize(i, writable) => {
                let bindings = env.borrow().ok_or(Limit)?.bindings.get();
                let key = name(i);
                cx.define_property(bindings, key, Descriptor::data(acc, Attributes { writable, ..Attributes::CONSTANT }))?;
            }
            InferName(i) => {
                cx.define_property(acc, cx.key("name")?, Descriptor::data(cx.key_value(name(i))?, Attributes::TAG))?;
            }
            Throw => return Err(cx.throw(acc)),
            Binary(op, i) => acc = operators::binary(cx, op, registers.get(base + i), acc)?,
            StartList(i) => { registers.set(base + i, cx.heap().try_alloc(Values::new(cx.list()))?.into()); }
            Append(i) => list(i).push(cx.heap(), acc)?,
            Extend(i) => {
                let items = list(i);
                let mut iterator = cx.iterator(acc)?;
                while let Some(item) = iterator.step(cx)? {
                    cx.poll()?;
                    items.push(cx.heap(), item)?;
                }
            }
            FinishArray(i) => {
                let items = list(i);
                acc = cx.array()?;
                cx.set(acc, cx.key("length")?, Value::number(items.len() as f64))?;
                for j in 0..items.len() {
                    cx.poll()?;
                    let item = items.get(j).expect("the completed list is immutable");
                    if !item.same_bits(Value::hole()) {
                        cx.define(acc, Key::index(j as u32).expect("array length validated before filling"), item)?;
                    }
                }
            }
            FunctionOp(op) => acc = functions::execute(cx, frame, acc, op)?,
            LoopOp(op) => acc = loops::execute(cx, frame, acc, op)?,
            DeleteBinding(i) => {
                let key = name(i);
                let binding = resolve(cx, env, key)?.map(|(object, _)| object);
                acc = objects::delete_binding(cx, binding, key)?;
            }
            Call(i, count) | EvalCall(i, count) | Construct(i, count) => {
                let args = match count {
                    crate::Arguments::Collected(reg) => functions::Incoming::Collected(list(reg)),
                    crate::Arguments::Fixed(count) => functions::Incoming::Registers { start: base + i + 2, count },
                };
                let callee = registers.get(base + i);
                let receiver = registers.get(base + i + 1);
                if matches!(instruction, EvalCall(..)) && callee.same_bits(cx.intrinsic(js_runtime::Intrinsic::Eval)) {
                    acc = eval::direct(cx, env, code.strict, args.collect(cx)?)?;
                    continue;
                }
                let construct = matches!(instruction, Construct(..));
                let target = if construct { callee } else { Value::undefined() };
                if let Some(f) = callee.downcast::<Function>().and_then(Pinned::new)
                    && f.slot.native.get().is_none() {
                    let realm = f.slot.realm.get();
                    let start = || enter(cx, Some(current), f, receiver, target, args, returned.take());
                    let child = if Value::from(cx.realm()).same_bits(realm.into()) { start()? }
                        else { cx.in_realm(realm, start)? };
                    return Ok(Control::Enter(child));
                }
                let args = args.collect(cx)?;
                acc = if construct { cx.construct_list(callee, args, target)? }
                    else { cx.call_list(callee, receiver, args)? };
            }
            ClassOp(op) => acc = classes::execute(cx, frame, acc, op)?,
            GeneratorOp(op) => acc = generators::execute(cx, frame, acc, op)?,
            AsyncOp(op) => acc = r#async::execute(cx, frame, acc, op)?,
            PatternOp(op) => acc = destructuring::execute(cx, frame, acc, op)?,
            EvalOp(op) => acc = eval::execute(cx, frame, acc, op)?,
            ModuleOp(op) => acc = modules::execute(cx, frame, acc, op)?,
            DisposalOp(op) => acc = disposal::execute(cx, frame, acc, op)?,
            End | Return => return Ok(Control::Return(acc)),
        }
    }
}
