//! Intrinsic tables for array-buffer.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Symbol, constructor, getter,
    unsupported_method,
};

const ARRAY_BUFFER_STATICS: &[Entry] = &[
    unsupported_method("isView", 1, "ArrayBuffer.isView"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const ARRAY_BUFFER_PROTOTYPE: &[Entry] = &[
    getter("byteLength", |cx, _| Err(cx.unsupported("ArrayBuffer.prototype.byteLength"))),
    unsupported_method("slice", 2, "ArrayBuffer.prototype.slice"),
    getter("maxByteLength", |cx, _| Err(cx.unsupported("ArrayBuffer.prototype.maxByteLength"))),
    getter("resizable", |cx, _| Err(cx.unsupported("ArrayBuffer.prototype.resizable"))),
    unsupported_method("resize", 1, "ArrayBuffer.prototype.resize"),
    unsupported_method("transfer", 0, "ArrayBuffer.prototype.transfer"),
    unsupported_method("transferToFixedLength", 0, "ArrayBuffer.prototype.transferToFixedLength"),
    getter("detached", |cx, _| Err(cx.unsupported("ArrayBuffer.prototype.detached"))),
    Entry::new(EntryKey::Name(""), EntryValue::Text("ArrayBuffer"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const ARRAY_BUFFER: Constructor = constructor("ArrayBuffer", 1, |cx, _| Err(cx.unsupported("ArrayBuffer")),
    ARRAY_BUFFER_STATICS, ARRAY_BUFFER_PROTOTYPE);

const DATA_VIEW_PROTOTYPE: &[Entry] = &[
    getter("buffer", |cx, _| Err(cx.unsupported("DataView.prototype.buffer"))),
    getter("byteLength", |cx, _| Err(cx.unsupported("DataView.prototype.byteLength"))),
    getter("byteOffset", |cx, _| Err(cx.unsupported("DataView.prototype.byteOffset"))),
    unsupported_method("getInt8", 1, "DataView.prototype.getInt8"),
    unsupported_method("setInt8", 2, "DataView.prototype.setInt8"),
    unsupported_method("getUint8", 1, "DataView.prototype.getUint8"),
    unsupported_method("setUint8", 2, "DataView.prototype.setUint8"),
    unsupported_method("getInt16", 1, "DataView.prototype.getInt16"),
    unsupported_method("setInt16", 2, "DataView.prototype.setInt16"),
    unsupported_method("getUint16", 1, "DataView.prototype.getUint16"),
    unsupported_method("setUint16", 2, "DataView.prototype.setUint16"),
    unsupported_method("getInt32", 1, "DataView.prototype.getInt32"),
    unsupported_method("setInt32", 2, "DataView.prototype.setInt32"),
    unsupported_method("getUint32", 1, "DataView.prototype.getUint32"),
    unsupported_method("setUint32", 2, "DataView.prototype.setUint32"),
    unsupported_method("getFloat16", 1, "DataView.prototype.getFloat16"),
    unsupported_method("setFloat16", 2, "DataView.prototype.setFloat16"),
    unsupported_method("getFloat32", 1, "DataView.prototype.getFloat32"),
    unsupported_method("setFloat32", 2, "DataView.prototype.setFloat32"),
    unsupported_method("getFloat64", 1, "DataView.prototype.getFloat64"),
    unsupported_method("setFloat64", 2, "DataView.prototype.setFloat64"),
    unsupported_method("getBigInt64", 1, "DataView.prototype.getBigInt64"),
    unsupported_method("setBigInt64", 2, "DataView.prototype.setBigInt64"),
    unsupported_method("getBigUint64", 1, "DataView.prototype.getBigUint64"),
    unsupported_method("setBigUint64", 2, "DataView.prototype.setBigUint64"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("DataView"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const DATA_VIEW: Constructor = constructor("DataView", 1, |cx, _| Err(cx.unsupported("DataView")),
    &[], DATA_VIEW_PROTOTYPE);
