//! Web Storage methods on a window-local wrapper. The host owns the area.

use super::WindowProxy;
use js_engine::{Args, Attributes, Buf, Context, Descriptor, Function, Gc, JsResult, Lease, Limit,
    Object, Shared, Symbol, Value, cell, constant, getter, method};
use std::{cell::Cell, fmt};
use web_protocol::{MAX_STORAGE_BYTES, MAX_STORAGE_KEYS};

/// Synchronous localStorage operations scoped to the active document.
///
/// Return UTF-16 code units verbatim, including lone surrogates. A text
/// response may contain at most [`MAX_STORAGE_BYTES`] bytes. The host checks
/// access on every operation and owns the ordering returned by `key`.
#[derive(Clone, Copy, Debug)]
pub struct StorageHooks {
    /// Check access and report at most [`MAX_STORAGE_KEYS`] keys.
    pub length: fn() -> Result<u32, StorageError>,
    /// Return the key at this index or `None` when out of range.
    pub key: fn(u32) -> Result<Option<Buf<u16>>, StorageError>,
    /// Return a value or `None` for a missing key.
    pub get: fn(&[u16]) -> Result<Option<Buf<u16>>, StorageError>,
    /// Store a key and value atomically, preserving the old value on failure.
    pub set: fn(&[u16], &[u16]) -> Result<(), StorageError>,
    /// Remove the key if it exists.
    pub remove: fn(&[u16]) -> Result<(), StorageError>,
    /// Remove all entries from this area.
    pub clear: fn() -> Result<(), StorageError>,
}

/// Outcome of a failed localStorage exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageError {
    /// The document lacks access to this area.
    Denied,
    /// A set operation would exceed the area's storage quota.
    Quota,
    /// The transport or operation budget was exhausted.
    Limit,
    /// The host could not complete the exchange.
    Internal,
}

impl StorageError {
    /// Return a static diagnostic for the host.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Denied => "localStorage access denied",
            Self::Quota => "localStorage quota exceeded",
            Self::Limit => "localStorage limit exceeded",
            Self::Internal => "localStorage host failure",
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.message()) }
}

impl std::error::Error for StorageError {}

pub(crate) struct Access {
    hooks: StorageHooks,
    error: Cell<Option<StorageError>>,
}

impl Access {
    pub(crate) fn begin_turn(&self) { self.error.set(None); }
    pub(crate) fn error(&self) -> Option<StorageError> { self.error.get() }
}

cell! { pub(super) struct Storage: Object { document: Value, access: Shared<Access> } }

impl Storage {
    fn exchange<T>(&self, cx: &Context, run: impl FnOnce(StorageHooks) -> Result<T, StorageError>) -> JsResult<T> {
        cx.poll()?;
        let access = self.access.get().get();
        let result = run(access.hooks);
        cx.poll()?;
        match result {
            Ok(value) => Ok(value),
            Err(StorageError::Denied) => Err(cx.throw(web_api_dom::storage_denied(cx, self.document.get())?)),
            Err(StorageError::Quota) => Err(cx.throw(web_api_dom::storage_quota_exceeded(cx, self.document.get())?)),
            Err(error @ (StorageError::Limit | StorageError::Internal)) => {
                // The uncatchable resource unwind carries no host payload.
                access.error.set(Some(error));
                Err(Limit.into())
            }
        }
    }

    fn length(&self, cx: &Context) -> JsResult<u32> {
        self.exchange(cx, |hooks| {
            let count = (hooks.length)()?;
            if count > MAX_STORAGE_KEYS { return Err(StorageError::Limit); }
            Ok(count)
        })
    }

    fn text(&self, cx: &Context, read: impl FnOnce(StorageHooks) -> Result<Option<Buf<u16>>, StorageError>) -> JsResult<Value> {
        let result = self.exchange(cx, |hooks| {
            let text = read(hooks)?;
            if text.as_ref().is_some_and(|s| std::mem::size_of_val(s.as_slice()) > MAX_STORAGE_BYTES) {
                return Err(StorageError::Limit);
            }
            Ok(text)
        })?;
        match result {
            Some(text) => cx.utf16(text.as_slice()),
            None => Ok(Value::null()),
        }
    }
}

fn receiver(cx: &Context, args: Args<'_>, required: usize) -> JsResult<Lease<Storage>> {
    let storage = args.this().downcast::<Storage>().and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("Illegal invocation"))?;
    if args.count() < required { return Err(cx.type_error("Missing storage argument")); }
    Ok(storage)
}

fn local_storage(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.this();
    if !value.same_bits(cx.global_this()) && !value.same_bits(cx.global())
        && !value.same_bits(Value::undefined()) && !value.same_bits(Value::null()) {
        return Err(cx.type_error("Illegal invocation"));
    }
    let proxy = cx.global_this().downcast::<WindowProxy>().and_then(Gc::borrow)
        .expect("the window traces its proxy");
    let storage = proxy.storage.get().ok_or_else(|| cx.unsupported("localStorage"))?;
    storage.borrow().expect("the proxy traces its storage").length(cx)?;
    Ok(storage.into())
}

fn key(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let storage = receiver(cx, args, 1)?;
    let index = cx.to_integer_or_infinity(args.get(0))?.rem_euclid(4294967296.0) as u32;
    storage.text(cx, |hooks| (hooks.key)(index))
}

fn get_item(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let storage = receiver(cx, args, 1)?;
    let key = cx.to_string(args.get(0))?;
    cx.with_str(key, |units| storage.text(cx, |hooks| {
        if std::mem::size_of_val(units) > MAX_STORAGE_BYTES { return Err(StorageError::Limit); }
        (hooks.get)(units)
    }))?
}

fn set_item(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let storage = receiver(cx, args, 2)?;
    let key = cx.to_string(args.get(0))?;
    let value = cx.to_string(args.get(1))?;
    let write = |key: &[u16], value: &[u16]| storage.exchange(cx, |hooks| {
        // The largest sealed request also equals the entire storage quota.
        if key.len() + value.len() > MAX_STORAGE_BYTES / 2 { return Err(StorageError::Quota); }
        (hooks.set)(key, value)
    });
    cx.with_str(key, |key| cx.with_str(value, |value| write(key, value))?)??;
    Ok(Value::undefined())
}

fn remove_item(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let storage = receiver(cx, args, 1)?;
    let key = cx.to_string(args.get(0))?;
    cx.with_str(key, |units| storage.exchange(cx, |hooks| {
        if std::mem::size_of_val(units) > MAX_STORAGE_BYTES { return Err(StorageError::Limit); }
        (hooks.remove)(units)
    }))??;
    Ok(Value::undefined())
}

fn clear(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args, 0)?.exchange(cx, |hooks| (hooks.clear)())?;
    Ok(Value::undefined())
}

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

pub(crate) fn install(cx: &Context, hooks: Option<StorageHooks>) -> JsResult<Option<Shared<Access>>> {
    let proto = cx.object()?;
    let constructor = cx.native_function(|cx, _| Err(cx.type_error("Illegal constructor")), &[])?;
    constructor.downcast::<Function>().and_then(Gc::borrow).expect("native function").constructible.set(true);
    cx.name_function(constructor, "Storage", 0)?;
    for (target, key, value, attributes) in [
        (constructor, "prototype", proto, Attributes::CONSTANT),
        (proto, "constructor", constructor, Attributes::METHOD),
        (cx.global(), "Storage", constructor, Attributes::METHOD),
    ] {
        if !cx.define_property(target, cx.key(key)?, Descriptor::data(value, attributes))? {
            return Err(cx.type_error("Cannot define Storage property"));
        }
    }
    cx.install(proto, &[
        constant(Symbol::ToStringTag, "Storage"),
        getter("length", |cx, args| Ok(Value::number(receiver(cx, args, 0)?.length(cx)? as f64))).attributes(PROPERTY),
        method("key", 1, key).attributes(Attributes::ORDINARY),
        method("getItem", 1, get_item).attributes(Attributes::ORDINARY),
        method("setItem", 2, set_item).attributes(Attributes::ORDINARY),
        method("removeItem", 1, remove_item).attributes(Attributes::ORDINARY),
        method("clear", 0, clear).attributes(Attributes::ORDINARY),
    ])?;
    cx.install(cx.global(), &[getter("localStorage", local_storage).attributes(PROPERTY)])?;
    let Some(hooks) = hooks else { return Ok(None) };
    let access = Shared::new(Access { hooks, error: Cell::new(None) });
    let document = cx.get(cx.global(), cx.key("document")?)?;
    let storage = Storage::new(cx.object_base(proto, None)?, document, access.clone());
    let proxy = cx.global_this().downcast::<WindowProxy>().and_then(Gc::borrow)
        .expect("the window traces its proxy");
    proxy.storage.set(Some(cx.heap().try_alloc(storage)?));
    Ok(Some(access))
}
