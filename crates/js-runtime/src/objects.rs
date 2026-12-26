//! Partial port of V8 src/objects/js-objects.cc: ordinary descriptors, prototype traversal and primitive conversion.
//! Partial port of V8 src/objects/objects.cc: primitive conversions, addition, equality, function names and array definitions.

mod arguments;
mod storage;
mod feedback;
use crate::{Attributes, Array, Context, Gc, Intrinsic, JsResult, JsString, Key, Lease, List, Object, PrimitiveWrapper, Shape, Shared, Value};

#[derive(Clone, Copy, Debug, Default)]
pub struct Descriptor {
    pub value: Option<Value>,
    pub writable: Option<bool>,
    pub get: Option<Value>,
    pub set: Option<Value>,
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
}

type OwnProperty = fn(&Context, Value, Key) -> JsResult<Option<Descriptor>>;
type DefineProperty = fn(&Context, Value, Key, Descriptor) -> JsResult<bool>;
type PropertyTest = fn(&Context, Value, Key) -> JsResult<bool>;
type Get = fn(&Context, Value, Key, Value) -> JsResult<Value>;
type Set = fn(&Context, Value, Key, Value, Value) -> JsResult<bool>;
type Keys = fn(&Context, Value) -> JsResult<List<Key>>;
type Prototype = fn(&Context, Value) -> JsResult<Value>;
type ChangePrototype = fn(&Context, Value, Value) -> JsResult<bool>;
type ObjectTest = fn(&Context, Value) -> JsResult<bool>;

/// Absent internal methods use ordinary object behavior.
#[derive(Clone, Copy, Default, Debug)]
pub struct ObjectKind {
    pub own_property: Option<OwnProperty>,
    pub define_property: Option<DefineProperty>,
    pub has: Option<PropertyTest>,
    pub delete: Option<PropertyTest>,
    pub get: Option<Get>,
    pub set: Option<Set>,
    pub own_keys: Option<Keys>,
    pub prototype: Option<Prototype>,
    pub set_prototype: Option<ChangePrototype>,
    pub is_extensible: Option<ObjectTest>,
    pub prevent_extensions: Option<ObjectTest>,
}

impl Object {
    fn layout(&self) -> Lease<Shape> {
        self.shape.get().borrow().expect("the object lease traces its shape")
    }

    fn methods(&self) -> ObjectKind { self.kind.get().map(|kind| **kind.get()).unwrap_or_default() }
    fn invalidate(&self) { self.validity.set(None); }
}

impl Context {
    fn require_object(&self, value: Value) -> JsResult<Lease<Object>> {
        value.downcast::<Object>().and_then(Gc::borrow).ok_or_else(|| self.type_error("Object expected"))
    }

    pub(crate) fn intrinsic_or_object(&self, id: Intrinsic) -> Value {
        let proto = self.intrinsic(id);
        if proto.same_bits(Value::undefined()) { self.intrinsic(Intrinsic::ObjectPrototype) } else { proto }
    }

    pub fn object_base(&self, proto: Value, kind: Option<&'static ObjectKind>) -> JsResult<Object> {
        if !proto.same_bits(Value::null()) && proto.downcast::<Object>().is_none() {
            return Err(self.type_error("Object prototype may only be an Object or null"));
        }
        Ok(Object::new(self.empty_shape(proto)?, self.list(), self.heap.list_of(), true, kind.map(Shared::new), None, None))
    }

    pub fn object_with_prototype(&self, proto: Value) -> JsResult<Value> {
        Ok(self.heap.try_alloc(self.object_base(proto, None)?)?.into())
    }

    pub fn object(&self) -> JsResult<Value> { self.object_with_prototype(self.intrinsic(Intrinsic::ObjectPrototype)) }

    pub fn array(&self) -> JsResult<Value> {
        let base = self.object_base(self.intrinsic_or_object(Intrinsic::ArrayPrototype), None)?;
        let array = self.heap.try_alloc(Array::new(base))?;
        self.write(&array.borrow().expect("a freshly allocated array is live").base, self.key("length")?,
            Descriptor::data(Value::number(0.), Attributes::WRITABLE))?;
        Ok(array.into())
    }

    pub fn prototype(&self, value: Value) -> JsResult<Value> {
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().prototype { self.check_stack()?; return method(self, value); }
        Ok(object.layout().prototype.get())
    }

    pub fn set_prototype(&self, value: Value, proto: Value) -> JsResult<bool> {
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().set_prototype { self.check_stack()?; return method(self, value, proto); }
        if !proto.same_bits(Value::null()) && proto.downcast::<Object>().is_none() { return Ok(false); }
        let shape = object.layout();
        if shape.prototype.get().same_bits(proto) { return Ok(true); }
        if !object.extensible.get() { return Ok(false); }
        let mut current = proto;
        while !current.same_bits(Value::null()) {
            self.poll()?;
            if value.same_bits(current) { return Ok(false); }
            let next = self.require_object(current)?;
            if next.methods().prototype.is_some() { break; }
            current = next.layout().prototype.get();
        }
        self.change_prototype(&object, proto)?;
        Ok(true)
    }

    pub fn is_extensible(&self, value: Value) -> JsResult<bool> {
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().is_extensible { self.check_stack()?; return method(self, value); }
        Ok(object.extensible.get())
    }

    pub fn prevent_extensions(&self, value: Value) -> JsResult<bool> {
        self.materialize(value)?;
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().prevent_extensions { self.check_stack()?; return method(self, value); }
        object.extensible.set(false);
        object.invalidate();
        Ok(true)
    }

    fn string_property(&self, value: Value, key: Key) -> JsResult<Option<Descriptor>> {
        let Some(string) = value.downcast::<JsString>().and_then(Gc::borrow) else { return Ok(None); };
        if let Some(index) = key.as_index() {
            if let Some(unit) = self.with_str(value, |s| s.get(index as usize).copied())? {
                return Ok(Some(Descriptor::data(self.utf16(&[unit])?, Attributes::ENUMERABLE)));
            }
        } else if key == self.key("length")? {
            return Ok(Some(Descriptor::data(Value::number(string.length.get() as f64), Attributes::CONSTANT)));
        }
        Ok(None)
    }

    pub fn own_property(&self, value: Value, key: Key) -> JsResult<Option<Descriptor>> {
        self.materialize(value)?;
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().own_property { self.check_stack()?; return method(self, value, key); }
        if let Some(wrapper) = value.downcast::<PrimitiveWrapper>().and_then(Gc::borrow)
            && let Some(descriptor) = self.string_property(wrapper.value.get(), key)? {
            return Ok(Some(descriptor));
        }
        self.read(&object, key)
    }

    pub fn get(&self, value: Value, key: Key) -> JsResult<Value> {
        let object = if value.downcast::<Object>().is_some() { value }
            else if let Some(property) = self.string_property(value, key)? { return Ok(property.value.unwrap_or(Value::undefined())); }
            else { self.primitive_prototype(value)? };
        self.get_with_receiver(object, key, value)
    }

    pub fn get_with_receiver(&self, mut value: Value, key: Key, receiver: Value) -> JsResult<Value> {
        while !value.same_bits(Value::null()) {
            self.poll()?;
            if let Some(method) = self.require_object(value)?.methods().get {
                self.check_stack()?;
                return method(self, value, key, receiver);
            }
            if let Some(d) = self.own_property(value, key)? {
                if let Some(get) = d.get && !get.same_bits(Value::undefined()) {
                    return self.call(get, receiver, &[]);
                }
                return Ok(d.value.unwrap_or(Value::undefined()));
            }
            value = self.prototype(value)?;
        }
        Ok(Value::undefined())
    }

    pub fn has(&self, mut value: Value, key: Key) -> JsResult<bool> {
        while !value.same_bits(Value::null()) {
            self.poll()?;
            if let Some(method) = self.require_object(value)?.methods().has {
                self.check_stack()?;
                return method(self, value, key);
            }
            if self.own_property(value, key)?.is_some() { return Ok(true); }
            value = self.prototype(value)?;
        }
        Ok(false)
    }

    pub fn set(&self, value: Value, key: Key, new: Value) -> JsResult<()> {
        if !self.set_with_receiver(self.to_object(value)?, key, new, value)? {
            return Err(self.type_error("Cannot assign to read only property"));
        }
        Ok(())
    }

    pub fn set_with_receiver(&self, mut value: Value, key: Key, new: Value, receiver: Value) -> JsResult<bool> {
        while !value.same_bits(Value::null()) {
            self.poll()?;
            if let Some(method) = self.require_object(value)?.methods().set {
                self.check_stack()?;
                return method(self, value, key, new, receiver);
            }
            if let Some(d) = self.own_property(value, key)? {
                if let Some(set) = d.set {
                    if set.same_bits(Value::undefined()) { return Ok(false); }
                    self.call(set, receiver, &[new])?;
                    return Ok(true);
                }
                if d.writable != Some(true) { return Ok(false); }
                break;
            }
            value = self.prototype(value)?;
        }
        if receiver.downcast::<Object>().is_none() { return Ok(false); }
        let desc = if let Some(old) = self.own_property(receiver, key)? {
            if old.writable != Some(true) { return Ok(false); }
            Descriptor { value: Some(new), ..Descriptor::default() }
        } else { Descriptor::data(new, Attributes::ORDINARY) };
        self.define_property(receiver, key, desc)
    }

    pub fn define(&self, value: Value, key: Key, new: Value) -> JsResult<()> {
        if !self.define_property(value, key, Descriptor::data(new, Attributes::ORDINARY))? {
            return Err(self.type_error("Cannot redefine property"));
        }
        Ok(())
    }

    pub fn define_property(&self, value: Value, key: Key, desc: Descriptor) -> JsResult<bool> {
        self.materialize(value)?;
        desc.validate(self)?;
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().define_property {
            self.check_stack()?;
            return method(self, value, key, desc);
        }
        self.ordinary_define(value, &object, key, desc)
    }

    fn ordinary_define(&self, value: Value, object: &Object, key: Key, mut desc: Descriptor) -> JsResult<bool> {
        if let Some(wrapper) = value.downcast::<PrimitiveWrapper>().and_then(Gc::borrow)
            && let Some(current) = self.string_property(wrapper.value.get(), key)? {
            return Ok(desc.apply(self, Some(current), false).is_some());
        }
        let mut grow = None;
        let mut shrink = None;
        if value.downcast::<Array>().is_some() {
            let length = self.key("length")?;
            if key == length && let Some(input) = desc.value {
                let new = js_numbers::to_uint32(self.to_number(input)?);
                if new as f64 != self.to_number(input)? { return Err(self.range_error("Invalid array length")); }
                desc.value = Some(Value::number(new as f64));
                shrink = Some(new);
            } else if let Some(index) = key.as_index() {
                let mut old = self.read(object, length)?.ok_or_else(|| self.type_error("Invalid array receiver"))?;
                if old.value.and_then(Value::as_number).is_some_and(|n| index as f64 >= n) {
                    if old.writable != Some(true) { return Ok(false); }
                    old.value = Some(Value::number(index as f64 + 1.));
                    grow = Some((length, old));
                }
            }
        }
        let current = self.read(object, key)?;
        let Some(mut next) = desc.apply(self, current, object.extensible.get()) else { return Ok(false); };
        let mut success = true;
        if let Some(length) = shrink && let Some(blocked) = self.shrink(object, length)? {
            next.value = Some(Value::number(blocked as f64 + 1.));
            success = false;
        }
        self.write(object, key, next)?;
        if let Some((length, desc)) = grow { self.write(object, length, desc)?; }
        Ok(success)
    }

    pub fn delete(&self, value: Value, key: Key) -> JsResult<bool> {
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().delete { self.check_stack()?; return method(self, value, key); }
        self.ordinary_delete(value, &object, key)
    }

    fn ordinary_delete(&self, value: Value, object: &Object, key: Key) -> JsResult<bool> {
        let Some(desc) = self.own_property(value, key)? else { return Ok(true); };
        if desc.configurable != Some(true) { return Ok(false); }
        self.remove(object, key)?;
        Ok(true)
    }

    pub fn own_keys(&self, value: Value) -> JsResult<List<Key>> {
        self.materialize(value)?;
        let object = self.require_object(value)?;
        if let Some(method) = object.methods().own_keys { self.check_stack()?; return method(self, value); }
        let keys = self.heap.list_of();
        let string = value.downcast::<PrimitiveWrapper>().and_then(Gc::borrow)
            .and_then(|wrapper| wrapper.value.get().downcast::<JsString>()).and_then(Gc::borrow);
        if let Some(ref text) = string {
            for index in 0..text.length.get() {
                self.poll()?;
                keys.push(&self.heap, Key::index(index as u32).expect("string lengths are less than the maximum array index"))?;
            }
        }
        let elements = object.elements.get();
        for i in 0..elements.len() {
            self.poll()?;
            let index = elements.get(i).and_then(Gc::borrow).expect("an in-range element is traced by its object").index.get();
            keys.push(&self.heap, Key::index(index).expect("elements are stored only under valid array indices"))?;
        }
        if string.is_some() { keys.push(&self.heap, self.key("length")?)?; }
        let names = object.layout().keys.get();
        for symbols in [false, true] {
            for i in 0..names.len() {
                self.poll()?;
                let key = names.get(i).expect("the leased object traces an unchanged key list");
                if key.as_name().and_then(Value::downcast::<crate::JsSymbol>).is_some() == symbols {
                    keys.push(&self.heap, key)?;
                }
            }
        }
        Ok(keys)
    }
}
