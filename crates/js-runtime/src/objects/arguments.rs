//! Partial port of V8 src/objects/arguments.h: mapped entries without optimized argument frames.
//! Partial port of V8 src/objects/elements.cc: ordered sparse elements.

use crate::{Attributes, Context, Descriptor, Gc, Intrinsic, JsResult, Key, Lease, List, Object, ObjectKind, Symbol, Value, cell};

cell! { struct Arguments: Object {
    bindings: Value, names: List<Option<Key>>, active: usize
} }

// Ordinary Get and Set consult these hooks, including when a different
// receiver inherits a property from an arguments object.
static MAPPED: ObjectKind = ObjectKind {
    own_property: Some(own_property),
    define_property: Some(define_property),
    delete: Some(delete),
    has: None, get: None, set: None, own_keys: None, prototype: None,
    set_prototype: None, is_extensible: None, prevent_extensions: None,
};

impl Arguments {
    fn from_value(value: Value) -> Lease<Self> {
        value.downcast::<Self>().and_then(Gc::borrow)
            .expect("only a live arguments object has the mapped arguments methods")
    }

    fn alias(&self, key: Key) -> Option<Key> {
        self.names.get().get(key.as_index()? as usize)?
    }

    fn disconnect(&self, key: Key) {
        let Some(index) = key.as_index() else { return; };
        let names = self.names.get();
        if names.get(index as usize).flatten().is_none() { return; }
        names.set(index as usize, None);
        let remaining = self.active.get() - 1;
        self.active.set(remaining);
        if remaining == 0 {
            self.bindings.set(Value::undefined());
            self.base.kind.set(None);
        }
    }
}

fn own_property(cx: &Context, value: Value, key: Key) -> JsResult<Option<Descriptor>> {
    let args = Arguments::from_value(value);
    let Some(mut desc) = cx.read(&args.base, key)? else { return Ok(None); };
    if let Some(name) = args.alias(key) {
        desc.value = Some(cx.get(args.bindings.get(), name)?);
    }
    Ok(Some(desc))
}

fn define_property(cx: &Context, value: Value, key: Key, desc: Descriptor) -> JsResult<bool> {
    let args = Arguments::from_value(value);
    let Some(name) = args.alias(key) else { return cx.ordinary_define(value, &args.base, key, desc); };
    let bindings = args.bindings.get();
    let mut stored = desc;
    if desc.writable == Some(false) && desc.value.is_none() {
        // Snapshot the current parameter before severing the alias.
        stored.value = Some(cx.get(bindings, name)?);
    } else if desc.writable != Some(false) && desc.value.is_some() {
        // Only the binding holds a live mapped value. Do not retain stale objects.
        stored.value = Some(Value::undefined());
    }
    if !cx.ordinary_define(value, &args.base, key, stored)? { return Ok(false); }
    if let Some(new) = desc.value { cx.set(bindings, name, new)?; }
    if desc.is_accessor() || desc.writable == Some(false) { args.disconnect(key); }
    Ok(true)
}

fn delete(cx: &Context, value: Value, key: Key) -> JsResult<bool> {
    let args = Arguments::from_value(value);
    if !cx.ordinary_delete(value, &args.base, key)? { return Ok(false); }
    args.disconnect(key);
    Ok(true)
}

impl Context {
    /// Test the internal arguments brand, independent of prototype and symbol properties.
    pub fn is_arguments(&self, value: Value) -> bool { value.downcast::<Arguments>().is_some() }

    /// Create the arguments object for a sloppy function with simple parameters.
    /// `bindings` is the function's private declarative record, already initialized
    /// in formal parameter order. The final occurrence of a name owns its alias.
    /// The realm must have its array iteration intrinsics installed.
    ///
    /// # Errors
    /// Propagates allocation failures, cancellation and property definition errors.
    pub fn mapped_arguments(&self, actual: List, callee: Value, formal: List<Key>, bindings: Value) -> JsResult<Value> {
        self.create_arguments(actual, Descriptor::data(callee, Attributes::METHOD), Some((formal, bindings)))
    }

    /// Create the independent arguments object for strict or non-simple functions.
    /// The realm must have its thrower and array iteration intrinsics installed.
    ///
    /// # Errors
    /// Propagates allocation failures, cancellation and property definition errors.
    pub fn unmapped_arguments(&self, actual: List) -> JsResult<Value> {
        let throw = self.intrinsic(Intrinsic::ThrowTypeError);
        let callee = Descriptor { get: Some(throw), set: Some(throw), enumerable: Some(false),
            configurable: Some(false), ..Descriptor::default() };
        self.create_arguments(actual, callee, None)
    }

    fn create_arguments(&self, actual: List, callee: Descriptor, mapping: Option<(List<Key>, Value)>) -> JsResult<Value> {
        let aliases = self.heap.list_of();
        let mut active = 0;
        let mut bindings = Value::undefined();
        if let Some((formal, record)) = mapping && !formal.is_empty() && !actual.is_empty() {
            let seen = self.object_with_prototype(Value::null())?;
            for _ in 0..formal.len().min(actual.len()) {
                self.poll()?;
                aliases.push(&self.heap, None)?;
            }
            // A missing final argument still shadows earlier duplicates.
            for i in (0..formal.len()).rev() {
                self.poll()?;
                let name = formal.get(i).expect("the formal parameter list is immutable during entry");
                if self.has(seen, name)? { continue; }
                self.define(seen, name, Value::bool(true))?;
                if aliases.set(i, Some(name)) { active += 1; }
            }
            if active != 0 { bindings = record; }
        }
        let base = self.object_base(self.intrinsic(Intrinsic::ObjectPrototype), (active != 0).then_some(&MAPPED))?;
        let object = self.heap.try_alloc(Arguments::new(base, bindings, aliases, active))?;
        let args = object.borrow().expect("a freshly allocated arguments object is live");
        for i in 0..actual.len() {
            self.poll()?;
            let key = u32::try_from(i).ok().and_then(Key::index)
                .ok_or_else(|| self.range_error("Too many arguments"))?;
            let value = if args.alias(key).is_some() { Value::undefined() }
                else { actual.get(i).expect("the actual argument list is immutable during entry") };
            self.write(&args.base, key, Descriptor::data(value, Attributes::ORDINARY))?;
        }
        self.write(&args.base, self.key("length")?, Descriptor::data(Value::number(actual.len() as f64), Attributes::METHOD))?;
        self.write(&args.base, self.key("callee")?, callee)?;
        self.write(&args.base, self.well_known(Symbol::Iterator)?,
            Descriptor::data(self.intrinsic(Intrinsic::ArrayPrototypeValues), Attributes::METHOD))?;
        Ok(object.into())
    }
}
