//! Declarative intrinsic installation. Aliases share the original function.

use crate::{Builtin, Context, Descriptor, Function, Gc, Intrinsic, JsResult, Key, Symbol, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

impl Attributes {
    pub const ORDINARY: Self = Self { writable: true, enumerable: true, configurable: true };
    pub const VARIABLE: Self = Self { writable: true, enumerable: true, configurable: false };
    pub const WRITABLE: Self = Self { writable: true, enumerable: false, configurable: false };
    pub const ENUMERABLE: Self = Self { writable: false, enumerable: true, configurable: false };
    pub const METHOD: Self = Self { writable: true, enumerable: false, configurable: true };
    pub const CONSTANT: Self = Self { writable: false, enumerable: false, configurable: false };
    pub const TAG: Self = Self { writable: false, enumerable: false, configurable: true };
}

#[derive(Clone, Copy, Debug)]
pub enum EntryKey { Name(&'static str), Symbol(Symbol) }

#[derive(Clone, Copy, Debug)]
pub enum EntryValue {
    Method(u32, Builtin),
    Accessor(Option<Builtin>, Option<Builtin>),
    Text(&'static str),
    Number(f64),
    WellKnown(Symbol),
    Unscopables(&'static [&'static str]),
    Alias(&'static str),
    Intrinsic(Intrinsic),
    Unsupported(u32, &'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub key: EntryKey,
    pub value: EntryValue,
    pub attributes: Attributes,
    pub enabled: Option<fn(&Context) -> bool>,
}

impl Entry {
    pub const fn new(key: EntryKey, value: EntryValue, attributes: Attributes) -> Self {
        Self { key, value, attributes, enabled: None }
    }
    pub const fn symbol(mut self, symbol: Symbol) -> Self { self.key = EntryKey::Symbol(symbol); self }
    pub const fn attributes(mut self, attributes: Attributes) -> Self { self.attributes = attributes; self }
    pub const fn when(mut self, predicate: fn(&Context) -> bool) -> Self { self.enabled = Some(predicate); self }
}

pub const fn method(name: &'static str, length: u32, function: Builtin) -> Entry {
    Entry::new(EntryKey::Name(name), EntryValue::Method(length, function), Attributes::METHOD)
}

pub const fn unsupported_method(name: &'static str, length: u32, feature: &'static str) -> Entry {
    Entry::new(EntryKey::Name(name), EntryValue::Unsupported(length, feature), Attributes::METHOD)
}

pub const fn getter(name: &'static str, get: Builtin) -> Entry { accessor(name, Some(get), None) }

pub const fn accessor(name: &'static str, get: Option<Builtin>, set: Option<Builtin>) -> Entry {
    Entry::new(EntryKey::Name(name), EntryValue::Accessor(get, set), Attributes::TAG)
}

pub const fn alias(symbol: Symbol, name: &'static str) -> Entry {
    Entry::new(EntryKey::Symbol(symbol), EntryValue::Alias(name), Attributes::METHOD)
}

pub const fn constant(symbol: Symbol, value: &'static str) -> Entry {
    Entry::new(EntryKey::Symbol(symbol), EntryValue::Text(value), Attributes::TAG)
}

#[derive(Debug, Clone, Copy)]
pub struct Constructor {
    pub name: &'static str,
    pub length: u32,
    pub function: Builtin,
    pub statics: &'static [Entry],
    pub prototype: &'static [Entry],
    pub parent: Intrinsic,
}

pub const fn constructor(name: &'static str, length: u32, function: Builtin,
                         statics: &'static [Entry], prototype: &'static [Entry]) -> Constructor {
    Constructor { name, length, function, statics, prototype, parent: Intrinsic::FunctionPrototype }
}

impl Constructor {
    pub const fn parent(mut self, parent: Intrinsic) -> Self { self.parent = parent; self }
}

crate::cell! { pub(crate) struct Deferred {
    realm: Gc<crate::Realm>, entries: crate::Shared<&'static [Entry]>
} }

impl Context {
    pub fn defer(&self, target: Value, entries: &'static [Entry]) -> JsResult<()> {
        if entries.is_empty() { return Ok(()); }
        let object = target.downcast::<crate::Object>().and_then(Gc::borrow).ok_or_else(|| self.type_error("Object expected"))?;
        if object.table.get().is_some() { self.materialize(target)?; }
        object.table.set(Some(self.heap().try_alloc(Deferred::new(self.realm(), crate::Shared::new(entries)))?));
        Ok(())
    }

    pub(crate) fn materialize(&self, target: Value) -> JsResult<()> {
        let Some(object) = target.downcast::<crate::Object>().and_then(Gc::borrow) else { return Ok(()); };
        let Some(table) = object.table.get() else { return Ok(()); };
        let table = table.borrow().expect("the target lease traces its deferred table");
        object.table.set(None);
        self.in_realm(table.realm.get(), || self.install(target, *table.entries.get().get()))
    }

    fn install_data(&self, target: Value, key: Key, value: Value, attrs: Attributes) -> JsResult<()> {
        let desc = Descriptor::data(value, attrs);
        if !self.define_property(target, key, desc)? { return Err(self.type_error("Cannot redefine property")); }
        Ok(())
    }

    pub fn name_function(&self, function: Value, name: &str, length: u32) -> JsResult<()> {
        self.install_data(function, self.key("length")?, Value::number(length as f64), Attributes::TAG)?;
        self.install_data(function, self.key("name")?, self.string(name)?, Attributes::TAG)
    }

    fn builtin(&self, name: &str, length: u32, callback: Builtin) -> JsResult<Value> {
        let function = self.native_function(callback, &[])?;
        self.name_function(function, name, length)?;
        Ok(function)
    }

    pub fn install(&self, target: Value, entries: &[Entry]) -> JsResult<()> {
        for entry in entries {
            self.poll()?;
            if entry.enabled.is_some_and(|enabled| !enabled(self)) { continue; }
            let symbol_name;
            let (key, name) = match entry.key {
                EntryKey::Name(s) => (self.key(s)?, s),
                EntryKey::Symbol(symbol) => {
                    symbol_name = format!("[{}]", symbol.description());
                    (self.well_known(symbol)?, symbol_name.as_str())
                }
            };
            let value = match entry.value {
                EntryValue::Method(length, callback) => self.builtin(name, length, callback)?,
                EntryValue::Text(text) => self.string(text)?,
                EntryValue::WellKnown(s) => self.key_value(self.well_known(s)?)?,
                EntryValue::Unscopables(names) => {
                    let object = self.object_with_prototype(Value::null())?;
                    for name in names {
                        self.poll()?;
                        self.define(object, self.key(name)?, Value::bool(true))?;
                    }
                    object
                }
                EntryValue::Number(n) => Value::number(n),
                EntryValue::Alias(other) => self.get(target, self.key(other)?)?,
                EntryValue::Intrinsic(id) => self.intrinsic(id),
                EntryValue::Unsupported(length, feature) => {
                    let f = self.native_function(|cx, args| {
                        let feature = args.callee().downcast::<Function>().and_then(Gc::borrow)
                            .and_then(|f| f.details.get().borrow()?.unsupported.get())
                            .expect("unsupported methods are created with a feature name");
                        Err(cx.unsupported(*feature.get()))
                    }, &[])?;
                    f.downcast::<Function>().and_then(Gc::borrow).expect("native_function creates a function")
                        .details.get().borrow().expect("the function lease traces its details").unsupported.set(Some(crate::Shared::new(feature)));
                    self.name_function(f, name, length)?;
                    f
                }
                EntryValue::Accessor(get, set) => {
                    let getter = get.map(|f| self.builtin(&format!("get {name}"), 0, f)).transpose()?;
                    let setter = set.map(|f| self.builtin(&format!("set {name}"), 1, f)).transpose()?;
                    let desc = Descriptor {
                        get: Some(getter.unwrap_or(Value::undefined())), set: Some(setter.unwrap_or(Value::undefined())),
                        enumerable: Some(entry.attributes.enumerable), configurable: Some(entry.attributes.configurable),
                        ..Descriptor::default()
                    };
                    if !self.define_property(target, key, desc)? { return Err(self.type_error("Cannot redefine property")); }
                    continue;
                }
            };
            self.install_data(target, key, value, entry.attributes)?;
        }
        Ok(())
    }

    pub fn install_constructor(&self, table: Constructor, id: Intrinsic, prototype: Intrinsic) -> JsResult<Value> {
        self.install_constructor_on(self.global(), table, id, prototype)
    }

    pub fn install_constructor_on(&self, target: Value, table: Constructor, id: Intrinsic, prototype: Intrinsic) -> JsResult<Value> {
        let function = self.builtin(table.name, table.length, table.function)?;
        function.downcast::<Function>().and_then(Gc::borrow).expect("builtin creates a function").constructible.set(!matches!(id, Intrinsic::BigInt | Intrinsic::Symbol));
        if table.parent != Intrinsic::FunctionPrototype && !self.set_prototype(function, self.intrinsic(table.parent))? {
            return Err(self.type_error("Invalid constructor parent"));
        }
        let mut proto = self.intrinsic(prototype);
        if proto.same_bits(Value::undefined()) {
            proto = self.object()?;
            self.set_intrinsic(prototype, proto)?;
        }
        self.set_intrinsic(id, function)?;
        self.install_data(function, self.key("prototype")?, proto, Attributes::CONSTANT)?;
        if !table.prototype.iter().any(|entry| matches!(entry.key, EntryKey::Name("constructor"))) {
            self.install_data(proto, self.key("constructor")?, function, Attributes::METHOD)?;
        }
        self.defer(function, table.statics)?;
        self.defer(proto, table.prototype)?;
        if !target.same_bits(Value::undefined()) {
            self.install_data(target, self.key(table.name)?, function, Attributes::METHOD)?;
        }
        Ok(function)
    }
}
