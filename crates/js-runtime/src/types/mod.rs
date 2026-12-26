//! Partial port of V8 src/objects/js-function.h: call targets and source ranges, without optimized code.
//! Partial port of V8 src/objects/objects.h: shared object layouts, without compiler metadata.
//! Partial port of V8 src/objects/js-array-buffer.h: non-shared backing stores.
//! Partial port of V8 src/objects/js-promise.h: result and reactions, without debugger state.

use crate::{Builtin, Bytes, Gc, Key, List, ObjectKind, Realm, Shared, Slots, Value, Weak, cell};
mod intrinsics;
pub use intrinsics::{Intrinsic, Symbol};

cell! { pub struct Shape {
    pub(crate) prototype: Value, pub(crate) keys: List<Key>,
    pub(crate) flags: List<u8>, pub(crate) transitions: List<Weak<Shape>>,
    pub(crate) dictionary: bool
} }

cell! { pub struct Object {
    pub(crate) shape: Gc<Shape>, pub(crate) slots: Slots, pub(crate) elements: List<Gc<Element>>,
    pub(crate) extensible: bool, pub(crate) kind: Option<Shared<&'static ObjectKind>>,
    pub(crate) validity: Option<Gc<bool>>, pub(crate) table: Option<Gc<crate::builtins::Deferred>>
} }

cell! { pub struct Element {
    pub(crate) index: u32, pub(crate) flags: u8, pub(crate) first: Value, pub(crate) second: Value
} }

cell! { pub struct Function: Object {
    pub realm: Gc<Realm>, pub native: Option<Shared<Builtin>>,
    pub data: Value, pub constructible: bool, pub feedback: Slots,
    pub details: Gc<FunctionDetails>
} }
cell! { pub struct FunctionDetails {
    pub captures: Slots, pub source: Value, pub start: u32, pub end: u32,
    pub undetectable: bool, pub(crate) unsupported: Option<Shared<&'static str>>
} }

cell! { pub struct BoundFunction: Object { pub target: Value, pub receiver: Value, pub arguments: Slots } }
cell! { pub struct Array: Object {} }
cell! { pub struct PrimitiveWrapper: Object { pub value: Value } }
cell! { pub struct JsError: Object { pub name: Value, pub message: Value, pub stack: Value } }
cell! { pub struct BigInt { pub number: Shared<js_numbers::BigInt> } }
cell! { pub struct JsSymbol { pub description: Value } }
cell! { pub struct Promise: Object {
    pub state: u8, pub result: Value, pub fulfill: Slots, pub reject: Slots, pub handled: bool
} }
cell! { pub struct ArrayBuffer: Object { pub bytes: Option<Gc<Bytes>>, pub max_byte_length: Option<usize> } }
cell! { pub struct TypedArray: Object {
    pub buffer: Gc<ArrayBuffer>, pub byte_offset: usize, pub length: Option<usize>,
    pub element_type: Shared<ElementType>
} }
cell! { pub struct DataView: Object {
    pub buffer: Gc<ArrayBuffer>, pub byte_offset: usize, pub byte_length: Option<usize>
} }
cell! { pub struct RegExp: Object {
    pub source: Value, pub flags: Value, pub compiled: Shared<js_regexp::Regex>
} }
cell! { pub struct Proxy: Object { pub target: Value, pub handler: Value, pub callable: bool, pub constructible: bool } }
cell! { pub struct Date: Object { pub milliseconds: f64 } }
cell! { pub struct Map: Object { pub entries: Slots } }
cell! { pub struct Set: Object { pub entries: Slots } }
cell! { pub struct Generator: Object {
    pub function: Value, pub frame: Slots, pub continuation: i32, pub requests: Slots
} }
cell! { pub struct ModuleNamespace: Object { pub module: Value, pub exports: Slots } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementType {
    Int8, Uint8, Uint8Clamped, Int16, Uint16, Int32, Uint32,
    Float16, Float32, Float64, BigInt64, BigUint64,
}

impl ElementType {
    pub const fn byte_size(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 | Self::Uint8Clamped => 1,
            Self::Int16 | Self::Uint16 | Self::Float16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::BigInt64 | Self::BigUint64 | Self::Float64 => 8,
        }
    }
}
