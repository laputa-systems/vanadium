//! Partial port of V8 src/objects/objects.cc: primitive conversions, addition, equality, function names and array definitions.
//! Partial port of V8 src/objects/js-objects.cc: ordinary descriptors, prototype traversal and primitive conversion.

use crate::{BigInt, Context, Descriptor, Gc, Intrinsic, JsResult, JsString, JsSymbol, Key, Object, PrimitiveWrapper, Shared, Symbol, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint { Default, String, Number }

fn bigint(v: Value) -> Option<Shared<js_numbers::BigInt>> {
    Some(v.downcast::<BigInt>()?.borrow()?.number.get())
}

impl Context {
    pub fn instance_of(&self, value: Value, target: Value) -> JsResult<bool> {
        if target.downcast::<Object>().is_none() { return Err(self.type_error("Right-hand side of 'instanceof' is not an object")); }
        let method = self.get(target, self.well_known(Symbol::HasInstance)?)?;
        if !method.same_bits(Value::undefined()) && !method.same_bits(Value::null()) {
            return Ok(self.to_boolean(self.call(method, target, &[value])?));
        }
        if !self.is_callable(target) { return Err(self.type_error("Right-hand side of 'instanceof' is not callable")); }
        self.ordinary_has_instance(target, value)
    }

    pub fn ordinary_has_instance(&self, target: Value, mut value: Value) -> JsResult<bool> {
        if !self.is_callable(target) || value.downcast::<Object>().is_none() { return Ok(false); }
        if let Some(bound) = target.downcast::<crate::Function>().and_then(Gc::borrow)
            .and_then(|f| f.data.get().downcast::<crate::BoundFunction>()).and_then(Gc::borrow) {
            self.check_stack()?;
            return self.instance_of(value, bound.target.get());
        }
        let proto = self.get(target, self.key("prototype")?)?;
        if proto.downcast::<Object>().is_none() { return Err(self.type_error("Function has non-object prototype in instanceof check")); }
        loop {
            self.poll()?;
            value = self.prototype(value)?;
            if value.same_bits(Value::null()) { return Ok(false); }
            if value.same_bits(proto) { return Ok(true); }
        }
    }

    pub fn is_undetectable(&self, value: Value) -> bool {
        value.downcast::<crate::Function>().and_then(Gc::borrow).and_then(|f| f.details.get().borrow()).is_some_and(|d| d.undetectable.get())
    }

    pub fn type_of(&self, value: Value) -> &'static str {
        if value.same_bits(Value::undefined()) || self.is_undetectable(value) { "undefined" }
        else if value.as_bool().is_some() { "boolean" }
        else if value.as_number().is_some() { "number" }
        else if value.downcast::<JsString>().is_some() { "string" }
        else if value.downcast::<JsSymbol>().is_some() { "symbol" }
        else if value.downcast::<BigInt>().is_some() { "bigint" }
        else if self.is_callable(value) { "function" }
        else { "object" }
    }

    pub fn to_boolean(&self, value: Value) -> bool {
        if let Some(b) = value.as_bool() { return b; }
        if let Some(n) = value.as_number() { return n != 0. && !n.is_nan(); }
        if let Some(s) = value.downcast::<JsString>().and_then(Gc::borrow) { return s.length.get() != 0; }
        if let Some(n) = bigint(value) { return !n.get().is_zero(); }
        !value.same_bits(Value::undefined()) && !value.same_bits(Value::null()) && !value.same_bits(Value::hole()) && !self.is_undetectable(value)
    }

    pub fn to_primitive(&self, value: Value, hint: Hint) -> JsResult<Value> {
        if value.downcast::<Object>().is_none() { return Ok(value); }
        let convert = self.get(value, self.well_known(Symbol::ToPrimitive)?)?;
        if !convert.same_bits(Value::undefined()) && !convert.same_bits(Value::null()) {
            let name = match hint { Hint::Default => "default", Hint::Number => "number", Hint::String => "string" };
            let result = self.call(convert, value, &[self.string(name)?])?;
            if result.downcast::<Object>().is_none() { return Ok(result); }
            return Err(self.type_error("Cannot convert object to primitive value"));
        }
        let names = if hint == Hint::String { ["toString", "valueOf"] } else { ["valueOf", "toString"] };
        for name in names {
            let method = self.get(value, self.key(name)?)?;
            if self.is_callable(method) {
                let result = self.call(method, value, &[])?;
                if result.downcast::<Object>().is_none() { return Ok(result); }
            }
        }
        Err(self.type_error("Cannot convert object to primitive value"))
    }

    pub fn to_number(&self, value: Value) -> JsResult<f64> {
        let v = self.to_primitive(value, Hint::Number)?;
        if let Some(n) = v.as_number() { return Ok(n); }
        if let Some(b) = v.as_bool() { return Ok(if b { 1. } else { 0. }); }
        if v.same_bits(Value::null()) { return Ok(0.); }
        if v.same_bits(Value::undefined()) { return Ok(f64::NAN); }
        if v.downcast::<BigInt>().is_some() { return Err(self.type_error("Cannot convert a BigInt value to a number")); }
        if v.downcast::<JsSymbol>().is_some() { return Err(self.type_error("Cannot convert a Symbol value to a number")); }
        self.with_str(v, |s| js_numbers::string_to_number(s, || self.poll()))?
    }

    pub fn to_integer_or_infinity(&self, value: Value) -> JsResult<f64> {
        Ok(js_numbers::to_integer_or_infinity(self.to_number(value)?))
    }

    /// Normalize a possibly negative position relative to the end of a sequence.
    ///
    /// # Errors
    /// Propagates abrupt completions from numeric conversion.
    pub fn relative_index(&self, index: Value, length: usize) -> JsResult<usize> {
        let n = self.to_integer_or_infinity(index)?;
        Ok(if n < 0. { length.saturating_sub((-n) as usize) } else { (n as usize).min(length) })
    }

    pub fn to_length(&self, value: Value) -> JsResult<usize> {
        Ok(self.to_integer_or_infinity(value)?.clamp(0., 9_007_199_254_740_991.) as usize)
    }

    pub fn to_index(&self, value: Value) -> JsResult<usize> {
        let n = self.to_integer_or_infinity(value)?;
        if !(0. ..=9_007_199_254_740_991.).contains(&n) { return Err(self.range_error("Invalid index")); }
        Ok(n as usize)
    }

    pub fn to_string(&self, value: Value) -> JsResult<Value> {
        let v = self.to_primitive(value, Hint::String)?;
        if v.downcast::<JsString>().is_some() { return Ok(v); }
        if let Some(n) = v.as_number() { return self.string(&js_numbers::number_to_string(n)); }
        if let Some(b) = v.as_bool() { return self.string(if b { "true" } else { "false" }); }
        if v.same_bits(Value::null()) { return self.string("null"); }
        if v.same_bits(Value::undefined()) { return self.string("undefined"); }
        if let Some(n) = bigint(v) {
            let text = n.get().to_radix(10, || self.poll())?.ok_or_else(|| self.range_error("Invalid string length"))?;
            return self.string(&text);
        }
        Err(self.type_error("Cannot convert a Symbol value to a string"))
    }

    pub fn to_property_key(&self, value: Value) -> JsResult<Key> {
        let v = self.to_primitive(value, Hint::String)?;
        if let Some(symbol) = v.downcast::<JsSymbol>() { return Ok(Key::name(symbol)); }
        self.with_str(self.to_string(v)?, |s| self.intern(s))?
    }

    pub fn to_property_descriptor(&self, value: Value) -> JsResult<Descriptor> {
        if value.downcast::<Object>().is_none() { return Err(self.type_error("Property description must be an object")); }
        let field = |name| -> JsResult<Option<Value>> {
            let key = self.key(name)?;
            if self.has(value, key)? { Ok(Some(self.get(value, key)?)) } else { Ok(None) }
        };
        let accessor = |name| -> JsResult<Option<Value>> {
            let candidate = field(name)?;
            if candidate.is_some_and(|v| !v.same_bits(Value::undefined()) && !self.is_callable(v)) {
                return Err(self.type_error("Getter or setter must be a function"));
            }
            Ok(candidate)
        };
        let desc = Descriptor {
            enumerable: field("enumerable")?.map(|v| self.to_boolean(v)),
            configurable: field("configurable")?.map(|v| self.to_boolean(v)),
            value: field("value")?,
            writable: field("writable")?.map(|v| self.to_boolean(v)),
            get: accessor("get")?,
            set: accessor("set")?,
        };
        desc.validate(self)?;
        Ok(desc)
    }

    pub fn from_property_descriptor(&self, desc: Descriptor) -> JsResult<Value> {
        let object = self.object()?;
        for (name, value) in [
            ("value", desc.value), ("writable", desc.writable.map(Value::bool)),
            ("get", desc.get), ("set", desc.set),
            ("enumerable", desc.enumerable.map(Value::bool)), ("configurable", desc.configurable.map(Value::bool)),
        ] {
            if let Some(value) = value { self.define(object, self.key(name)?, value)?; }
        }
        Ok(object)
    }

    pub fn iterator(&self, value: Value) -> JsResult<IteratorRecord> {
        let method = self.get(value, self.well_known(Symbol::Iterator)?)?;
        let iterator = self.call(method, value, &[])?;
        if iterator.downcast::<Object>().is_none() { return Err(self.type_error("Result of the Symbol.iterator method is not an object")); }
        Ok(IteratorRecord { iterator, next: self.get(iterator, self.key("next")?)?, done: false })
    }

    pub(crate) fn primitive_prototype(&self, value: Value) -> JsResult<Value> {
        let proto = if value.as_bool().is_some() { Intrinsic::BooleanPrototype }
            else if value.as_number().is_some() { Intrinsic::NumberPrototype }
            else if value.downcast::<JsString>().is_some() { Intrinsic::StringPrototype }
            else if value.downcast::<JsSymbol>().is_some() { Intrinsic::SymbolPrototype }
            else if value.downcast::<BigInt>().is_some() { Intrinsic::BigIntPrototype }
            else { return Err(self.type_error("Cannot convert undefined or null to object")); };
        Ok(self.intrinsic_or_object(proto))
    }

    pub fn unwrap_primitive(&self, value: Value) -> Value {
        value.downcast::<PrimitiveWrapper>().and_then(Gc::borrow).map_or(value, |w| w.value.get())
    }

    pub fn to_object(&self, value: Value) -> JsResult<Value> {
        if value.downcast::<Object>().is_some() { return Ok(value); }
        let base = self.object_base(self.primitive_prototype(value)?, None)?;
        Ok(self.heap.try_alloc(PrimitiveWrapper::new(base, value))?.into())
    }

    pub fn bigint(&self, n: js_numbers::BigInt) -> JsResult<Value> {
        Ok(self.heap.try_alloc(BigInt::new(Shared::new(n)))?.into())
    }

    pub fn add(&self, a: Value, b: Value) -> JsResult<Value> {
        let left = self.to_primitive(a, Hint::Default)?;
        let right = self.to_primitive(b, Hint::Default)?;
        if left.downcast::<JsString>().is_some() || right.downcast::<JsString>().is_some() {
            return self.concat(self.to_string(left)?, self.to_string(right)?);
        }
        match (bigint(left), bigint(right)) {
            (Some(a), Some(b)) => self.bigint(a.get().add(&b.get(), || self.poll())?
                .ok_or_else(|| self.range_error("Maximum BigInt size exceeded"))?),
            (None, None) => Ok(Value::number(self.to_number(left)? + self.to_number(right)?)),
            _ => Err(self.type_error("Cannot mix BigInt and other types, use explicit conversions")),
        }
    }

    pub fn strict_equals(&self, left: Value, right: Value) -> bool {
        if let Some((a, b)) = left.as_number().zip(right.as_number()) { return a == b; }
        self.same_value(left, right)
    }

    pub fn same_value(&self, left: Value, right: Value) -> bool {
        if left.same_bits(right) { return true; }
        if let (Some(a), Some(b)) = (bigint(left), bigint(right)) { return a.get() == b.get(); }
        if let (Some(a), Some(b)) = (left.downcast::<JsString>().and_then(Gc::borrow),
            right.downcast::<JsString>().and_then(Gc::borrow)) {
            return a.with_units(|x| b.with_units(|y| x == y)) == Some(Some(true));
        }
        false
    }

    pub fn same_value_zero(&self, left: Value, right: Value) -> bool {
        self.same_value(left, right) || (left.as_number() == Some(0.) && right.as_number() == Some(0.))
    }
}

#[derive(Debug)]
pub struct IteratorRecord {
    iterator: Value,
    next: Value,
    done: bool,
}

impl IteratorRecord {
    pub fn step(&mut self, cx: &Context) -> JsResult<Option<Value>> {
        if self.done { return Ok(None); }
        self.done = true;
        let result = cx.call(self.next, self.iterator, &[])?;
        if result.downcast::<Object>().is_none() { return Err(cx.type_error("Iterator result is not an object")); }
        if cx.to_boolean(cx.get(result, cx.key("done")?)?) { return Ok(None); }
        let value = cx.get(result, cx.key("value")?)?;
        self.done = false;
        Ok(Some(value))
    }

    pub fn close_on<T>(&mut self, cx: &Context, result: JsResult<T>) -> JsResult<T> {
        cx.poll()?;
        if self.done { return result; }
        self.done = true;
        let close = || -> JsResult<()> {
            let method = cx.get(self.iterator, cx.key("return")?)?;
            if method.same_bits(Value::undefined()) || method.same_bits(Value::null()) { return Ok(()); }
            let returned = cx.call(method, self.iterator, &[])?;
            if returned.downcast::<Object>().is_none() { return Err(cx.type_error("Iterator result is not an object")); }
            Ok(())
        };
        if let Err(error) = close() {
            error.exception()?;
            if result.is_ok() { return Err(error); }
        }
        result
    }
}

impl Context {
    pub fn regexp_literal(&self, source: Value, flags: Value) -> JsResult<Value> {
        use js_regexp::{Error, Regex};
        self.check_stack()?;
        let compiled = self.with_str(source, |pattern| self.with_str(flags, |flags| {
            Regex::compile(pattern, flags, 32, || self.poll())
        }))??.map_err(|error| match error {
            Error::Syntax { reason, .. } => self.syntax_error(reason.as_str()),
            Error::Unsupported(feature) => self.unsupported(feature.as_str()),
            Error::Limit(limit) => self.unsupported(limit.as_str()),
            Error::Stop(stop) => stop,
        })?;
        let base = self.object_base(self.intrinsic_or_object(Intrinsic::RegExpPrototype), None)?;
        let regexp = self.heap().try_alloc(crate::RegExp::new(base, source, flags, Shared::new(compiled)))?.into();
        self.define_property(regexp, self.key("lastIndex")?, Descriptor::data(Value::number(0.), crate::Attributes::WRITABLE))?;
        Ok(regexp)
    }
}
