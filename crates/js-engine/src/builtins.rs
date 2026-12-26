//! Partial port of V8 src/init/bootstrapper.cc: missing generator and async function prototypes.

use js_runtime::{
    Attributes, Constructor, Context, Descriptor, Entry, Function, Gc, Intrinsic, JsResult, Value,
};

const CONSTRUCTORS: &[(Constructor, Intrinsic, Intrinsic)] = &[
    (js_builtins_errors::ERROR, Intrinsic::Error, Intrinsic::ErrorPrototype),
    (js_builtins_array::ARRAY, Intrinsic::Array, Intrinsic::ArrayPrototype),
    (js_builtins_array_buffer::ARRAY_BUFFER, Intrinsic::ArrayBuffer, Intrinsic::ArrayBufferPrototype),
    (js_builtins_array_buffer::DATA_VIEW, Intrinsic::DataView, Intrinsic::DataViewPrototype),
    (js_builtins_collections::MAP, Intrinsic::Map, Intrinsic::MapPrototype),
    (js_builtins_collections::SET, Intrinsic::Set, Intrinsic::SetPrototype),
    (js_builtins_collections::WEAK_MAP, Intrinsic::WeakMap, Intrinsic::WeakMapPrototype),
    (js_builtins_collections::WEAK_SET, Intrinsic::WeakSet, Intrinsic::WeakSetPrototype),
    (js_builtins_date::DATE, Intrinsic::Date, Intrinsic::DatePrototype),
    (js_builtins_disposal::DISPOSABLE_STACK, Intrinsic::DisposableStack, Intrinsic::DisposableStackPrototype),
    (js_builtins_disposal::ASYNC_DISPOSABLE_STACK, Intrinsic::AsyncDisposableStack, Intrinsic::AsyncDisposableStackPrototype),
    (js_builtins_disposal::SUPPRESSED_ERROR, Intrinsic::SuppressedError, Intrinsic::SuppressedErrorPrototype),
    (js_builtins_errors::EVAL_ERROR, Intrinsic::EvalError, Intrinsic::EvalErrorPrototype),
    (js_builtins_errors::RANGE_ERROR, Intrinsic::RangeError, Intrinsic::RangeErrorPrototype),
    (js_builtins_errors::REFERENCE_ERROR, Intrinsic::ReferenceError, Intrinsic::ReferenceErrorPrototype),
    (js_builtins_errors::SYNTAX_ERROR, Intrinsic::SyntaxError, Intrinsic::SyntaxErrorPrototype),
    (js_builtins_errors::TYPE_ERROR, Intrinsic::TypeError, Intrinsic::TypeErrorPrototype),
    (js_builtins_errors::URIERROR, Intrinsic::URIError, Intrinsic::URIErrorPrototype),
    (js_builtins_errors::AGGREGATE_ERROR, Intrinsic::AggregateError, Intrinsic::AggregateErrorPrototype),
    (js_builtins_function::FUNCTION, Intrinsic::Function, Intrinsic::FunctionPrototype),
    (js_builtins_function::GENERATOR_FUNCTION, Intrinsic::GeneratorFunction, Intrinsic::GeneratorFunctionPrototype),
    (js_builtins_function::ASYNC_FUNCTION, Intrinsic::AsyncFunction, Intrinsic::AsyncFunctionPrototype),
    (js_builtins_function::ASYNC_GENERATOR_FUNCTION, Intrinsic::AsyncGeneratorFunction, Intrinsic::AsyncGeneratorFunctionPrototype),
    (js_builtins_iterator::ITERATOR, Intrinsic::Iterator, Intrinsic::IteratorPrototype),
    (js_builtins_number::NUMBER, Intrinsic::Number, Intrinsic::NumberPrototype),
    (js_builtins_number::BIG_INT, Intrinsic::BigInt, Intrinsic::BigIntPrototype),
    (js_builtins_number::BOOLEAN, Intrinsic::Boolean, Intrinsic::BooleanPrototype),
    (js_builtins_object::OBJECT, Intrinsic::Object, Intrinsic::ObjectPrototype),
    (js_builtins_promise::PROMISE, Intrinsic::Promise, Intrinsic::PromisePrototype),
    (js_builtins_regexp::REG_EXP, Intrinsic::RegExp, Intrinsic::RegExpPrototype),
    (js_builtins_string::STRING, Intrinsic::String, Intrinsic::StringPrototype),
    (js_builtins_symbol::SYMBOL, Intrinsic::Symbol, Intrinsic::SymbolPrototype),
    (js_builtins_temporal::PLAIN_DATE, Intrinsic::PlainDate, Intrinsic::PlainDatePrototype),
    (js_builtins_temporal::PLAIN_TIME, Intrinsic::PlainTime, Intrinsic::PlainTimePrototype),
    (js_builtins_temporal::PLAIN_DATE_TIME, Intrinsic::PlainDateTime, Intrinsic::PlainDateTimePrototype),
    (js_builtins_temporal::ZONED_DATE_TIME, Intrinsic::ZonedDateTime, Intrinsic::ZonedDateTimePrototype),
    (js_builtins_temporal::DURATION, Intrinsic::Duration, Intrinsic::DurationPrototype),
    (js_builtins_temporal::INSTANT, Intrinsic::Instant, Intrinsic::InstantPrototype),
    (js_builtins_temporal::PLAIN_YEAR_MONTH, Intrinsic::PlainYearMonth, Intrinsic::PlainYearMonthPrototype),
    (js_builtins_temporal::PLAIN_MONTH_DAY, Intrinsic::PlainMonthDay, Intrinsic::PlainMonthDayPrototype),
    (js_builtins_typed_array::TYPED_ARRAY, Intrinsic::TypedArray, Intrinsic::TypedArrayPrototype),
    (js_builtins_typed_array::UINT8_ARRAY, Intrinsic::Uint8Array, Intrinsic::Uint8ArrayPrototype),
    (js_builtins_typed_array::UINT8_CLAMPED_ARRAY, Intrinsic::Uint8ClampedArray, Intrinsic::Uint8ClampedArrayPrototype),
    (js_builtins_typed_array::INT8_ARRAY, Intrinsic::Int8Array, Intrinsic::Int8ArrayPrototype),
    (js_builtins_typed_array::UINT16_ARRAY, Intrinsic::Uint16Array, Intrinsic::Uint16ArrayPrototype),
    (js_builtins_typed_array::INT16_ARRAY, Intrinsic::Int16Array, Intrinsic::Int16ArrayPrototype),
    (js_builtins_typed_array::UINT32_ARRAY, Intrinsic::Uint32Array, Intrinsic::Uint32ArrayPrototype),
    (js_builtins_typed_array::INT32_ARRAY, Intrinsic::Int32Array, Intrinsic::Int32ArrayPrototype),
    (js_builtins_typed_array::FLOAT16_ARRAY, Intrinsic::Float16Array, Intrinsic::Float16ArrayPrototype),
    (js_builtins_typed_array::FLOAT32_ARRAY, Intrinsic::Float32Array, Intrinsic::Float32ArrayPrototype),
    (js_builtins_typed_array::FLOAT64_ARRAY, Intrinsic::Float64Array, Intrinsic::Float64ArrayPrototype),
    (js_builtins_typed_array::BIG_INT64_ARRAY, Intrinsic::BigInt64Array, Intrinsic::BigInt64ArrayPrototype),
    (js_builtins_typed_array::BIG_UINT64_ARRAY, Intrinsic::BigUint64Array, Intrinsic::BigUint64ArrayPrototype),
    (js_builtins_weak_refs::WEAK_REF, Intrinsic::WeakRef, Intrinsic::WeakRefPrototype),
    (js_builtins_weak_refs::FINALIZATION_REGISTRY, Intrinsic::FinalizationRegistry, Intrinsic::FinalizationRegistryPrototype),
];

fn namespace(cx: &Context, name: &str, id: Intrinsic, entries: &'static [Entry]) -> JsResult<()> {
    let object = cx.object()?;
    cx.set_intrinsic(id, object)?;
    cx.defer(object, entries)?;
    cx.define_property(cx.global(), cx.key(name)?, Descriptor::data(object, Attributes::METHOD))?;
    Ok(())
}

pub(super) fn initialize(cx: &Context) -> JsResult<()> {
    let function = cx.native_function(|_, _| Ok(Value::undefined()), &[])?;
    cx.name_function(function, "", 0)?;
    cx.set_intrinsic(Intrinsic::FunctionPrototype, function)?;
    cx.set_intrinsic(Intrinsic::ArrayPrototype, cx.array()?)?;
    for (id, value) in [
        (Intrinsic::StringPrototype, cx.string("")?),
        (Intrinsic::NumberPrototype, Value::number(0.)),
        (Intrinsic::BooleanPrototype, Value::bool(false)),
    ] {
        cx.set_intrinsic(id, cx.to_object(value)?)?;
    }
    namespace(cx, "Atomics", Intrinsic::Atomics, js_builtins_typed_array::ATOMICS)?;
    namespace(cx, "JSON", Intrinsic::Json, js_builtins_json::JSON)?;
    namespace(cx, "Math", Intrinsic::Math, js_builtins_math::MATH)?;
    namespace(cx, "Reflect", Intrinsic::Reflect, js_builtins_proxy::REFLECT)?;
    let now = cx.object()?;
    cx.set_intrinsic(Intrinsic::TemporalNow, now)?;
    cx.defer(now, js_builtins_temporal::NOW)?;
    namespace(cx, "Temporal", Intrinsic::Temporal, js_builtins_temporal::TEMPORAL)?;
    for &(table, id, prototype) in CONSTRUCTORS {
        let target = match id {
            Intrinsic::Instant | Intrinsic::Duration | Intrinsic::PlainDate | Intrinsic::PlainTime
            | Intrinsic::PlainDateTime | Intrinsic::PlainMonthDay | Intrinsic::PlainYearMonth
            | Intrinsic::ZonedDateTime => cx.intrinsic(Intrinsic::Temporal),
            Intrinsic::TypedArray | Intrinsic::GeneratorFunction | Intrinsic::AsyncFunction
            | Intrinsic::AsyncGeneratorFunction => Value::undefined(),
            _ => cx.global(),
        };
        let parent = match table.parent {
            Intrinsic::Function => Some(Intrinsic::FunctionPrototype),
            Intrinsic::Error => Some(Intrinsic::ErrorPrototype),
            Intrinsic::TypedArray => Some(Intrinsic::TypedArrayPrototype),
            _ => None,
        };
        if let Some(parent) = parent { cx.set_intrinsic(prototype, cx.object_with_prototype(cx.intrinsic(parent))?)?; }
        cx.install_constructor_on(target, table, id, prototype)?;
    }
    for globals in [
        js_builtins_uri::GLOBALS, js_builtins_function::GLOBALS,
        js_builtins_number::GLOBALS, js_builtins_proxy::GLOBALS,
    ] {
        cx.install(cx.global(), globals)?;
    }
    for (id, key) in [(Intrinsic::ParseInt, "parseInt"), (Intrinsic::ParseFloat, "parseFloat"), (Intrinsic::Eval, "eval")] {
        cx.set_intrinsic(id, cx.get(cx.global(), cx.key(key)?)?)?;
    }
    install_prototypes(cx)?;
    save_methods(cx)?;
    let proxy = cx.get(cx.global(), cx.key("Proxy")?)?;
    proxy.downcast::<Function>().and_then(Gc::borrow)
        .expect("the installed Proxy constructor is a live function").constructible.set(true);
    cx.set_intrinsic(Intrinsic::Proxy, proxy)?;
    cx.defer(proxy, js_builtins_proxy::PROXY)
}

fn install_prototypes(cx: &Context) -> JsResult<()> {
    use Intrinsic::*;
    for (id, parent, entries) in [
        (ArrayIteratorPrototype, IteratorPrototype, js_builtins_array::ITERATOR),
        (StringIteratorPrototype, IteratorPrototype, js_builtins_string::ITERATOR),
        (MapIteratorPrototype, IteratorPrototype, js_builtins_collections::MAP_ITERATOR),
        (SetIteratorPrototype, IteratorPrototype, js_builtins_collections::SET_ITERATOR),
        (RegExpStringIteratorPrototype, IteratorPrototype, js_builtins_regexp::ITERATOR),
        (IteratorHelperPrototype, IteratorPrototype, js_builtins_iterator::HELPER),
        (WrapForValidIteratorPrototype, IteratorPrototype, js_builtins_iterator::WRAPPER),
        (AsyncIteratorPrototype, ObjectPrototype, js_builtins_iterator::ASYNC),
        (AsyncFromSyncIteratorPrototype, AsyncIteratorPrototype, js_builtins_iterator::ASYNC_FROM_SYNC),
        (GeneratorPrototype, IteratorPrototype, js_builtins_function::GENERATOR),
        (AsyncGeneratorPrototype, AsyncIteratorPrototype, js_builtins_function::ASYNC_GENERATOR),
    ] {
        let proto = cx.object_with_prototype(cx.intrinsic(parent))?;
        cx.set_intrinsic(id, proto)?;
        cx.defer(proto, entries)?;
    }
    Ok(())
}

fn save_methods(cx: &Context) -> JsResult<()> {
    use Intrinsic::*;
    for (id, owner, name) in [
        (ArrayPrototypeValues, ArrayPrototype, "values"),
        (ArrayPrototypeEntries, ArrayPrototype, "entries"),
        (ArrayPrototypeKeys, ArrayPrototype, "keys"),
        (ArrayPrototypeToString, ArrayPrototype, "toString"),
        (ObjectPrototypeToString, ObjectPrototype, "toString"),
        (PromisePrototypeThen, PromisePrototype, "then"),
        (PromiseResolve, Promise, "resolve"),
        (GeneratorNext, GeneratorPrototype, "next"),
        (GeneratorReturn, GeneratorPrototype, "return"),
        (GeneratorThrow, GeneratorPrototype, "throw"),
        (AsyncGeneratorNext, AsyncGeneratorPrototype, "next"),
        (AsyncGeneratorReturn, AsyncGeneratorPrototype, "return"),
        (AsyncGeneratorThrow, AsyncGeneratorPrototype, "throw"),
    ] {
        cx.set_intrinsic(id, cx.get(cx.intrinsic(owner), cx.key(name)?)?)?;
    }
    let key = cx.well_known(js_runtime::Symbol::Iterator)?;
    cx.set_intrinsic(StringPrototypeIterator, cx.get(cx.intrinsic(StringPrototype), key)?)?;
    let thrower = cx.native_function(|cx, _| Err(cx.type_error("Restricted function property")), &[])?;
    for (name, value) in [("length", Value::number(0.)), ("name", cx.string("")?)] {
        cx.define_property(thrower, cx.key(name)?, Descriptor::data(value, Attributes::CONSTANT))?;
    }
    cx.prevent_extensions(thrower)?;
    cx.set_intrinsic(ThrowTypeError, thrower)
}
