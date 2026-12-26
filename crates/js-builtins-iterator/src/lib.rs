//! Intrinsic tables for iterator.

use js_runtime::{
    Args, Constructor, Context, Entry, Intrinsic, JsResult, Key, Object, Symbol, Value, accessor,
    constant, constructor, method, unsupported_method,
};

const ITERATOR_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "Iterator.from"),
    unsupported_method("concat", 0, "Iterator.concat"),
    unsupported_method("zip", 1, "Iterator.zip"),
    unsupported_method("zipKeyed", 1, "Iterator.zipKeyed"),
];

const ITERATOR_PROTOTYPE: &[Entry] = &[
    accessor("constructor", Some(|cx, _| Ok(cx.intrinsic(Intrinsic::Iterator))),
        Some(|cx, args| set_inherited(cx, args, cx.key("constructor")?))),
    unsupported_method("reduce", 1, "Iterator.prototype.reduce"),
    unsupported_method("toArray", 0, "Iterator.prototype.toArray"),
    unsupported_method("forEach", 1, "Iterator.prototype.forEach"),
    unsupported_method("some", 1, "Iterator.prototype.some"),
    unsupported_method("every", 1, "Iterator.prototype.every"),
    unsupported_method("find", 1, "Iterator.prototype.find"),
    unsupported_method("map", 1, "Iterator.prototype.map"),
    unsupported_method("filter", 1, "Iterator.prototype.filter"),
    unsupported_method("take", 1, "Iterator.prototype.take"),
    unsupported_method("drop", 1, "Iterator.prototype.drop"),
    unsupported_method("flatMap", 1, "Iterator.prototype.flatMap"),
    unsupported_method("join", 1, "Iterator.prototype.join"),
    unsupported_method("includes", 1, "Iterator.prototype.includes"),
    method("", 0, |_, args| Ok(args.this())).symbol(Symbol::Iterator),
    accessor("", Some(|cx, _| cx.string("Iterator")),
        Some(|cx, args| set_inherited(cx, args, cx.well_known(Symbol::ToStringTag)?))).symbol(Symbol::ToStringTag),
    unsupported_method("", 0, "Iterator.prototype.Symbol.dispose").symbol(Symbol::Dispose),
];

pub const ITERATOR: Constructor = constructor("Iterator", 0, |cx, _| Err(cx.unsupported("Iterator")),
    ITERATOR_STATICS, ITERATOR_PROTOTYPE);

fn set_inherited(cx: &Context, args: Args<'_>, key: Key) -> JsResult<Value> {
    let receiver = args.this();
    if receiver.downcast::<Object>().is_none() || receiver.same_bits(cx.intrinsic(Intrinsic::IteratorPrototype)) {
        return Err(cx.type_error("Cannot assign to read only property"));
    }
    if cx.own_property(receiver, key)?.is_some() { cx.set(receiver, key, args.get(0))?; }
    else { cx.define(receiver, key, args.get(0))?; }
    Ok(Value::undefined())
}

pub const HELPER: &[Entry] = &[
    unsupported_method("next", 0, "Iterator Helper.next"),
    unsupported_method("return", 0, "Iterator Helper.return"),
    constant(Symbol::ToStringTag, "Iterator Helper"),
];

pub const WRAPPER: &[Entry] = &[
    unsupported_method("next", 0, "WrapForValidIterator.next"),
    unsupported_method("return", 0, "WrapForValidIterator.return"),
];

pub const ASYNC: &[Entry] = &[
    method("", 0, |_, args| Ok(args.this())).symbol(Symbol::AsyncIterator),
    unsupported_method("", 0, "AsyncIterator.prototype.Symbol.asyncDispose").symbol(Symbol::AsyncDispose),
];

pub const ASYNC_FROM_SYNC: &[Entry] = &[
    unsupported_method("next", 1, "AsyncFromSyncIterator.next"),
    unsupported_method("return", 1, "AsyncFromSyncIterator.return"),
    unsupported_method("throw", 1, "AsyncFromSyncIterator.throw"),
];
