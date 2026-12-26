//! Partial port of V8 src/objects/feedback-vector.h: monomorphic named data accesses only.
//! Partial port of V8 src/ic/ic.cc: no polymorphic handlers or lexical binding caches.

use crate::{Context, Function, Gc, JsResult, Key, Object, PrimitiveWrapper, Shape, Value, cell};

cell! { struct Access {
    key: Key, shape: Gc<Shape>, slot: usize, writable: bool,
    prototype: Option<Value>, validity: Option<Gc<bool>>
} }

impl Context {
    fn feedback(&self, function: Gc<Function>, site: usize, receiver: Value, key: Key) -> Option<Gc<Access>> {
        let f = function.borrow()?;
        let record = f.feedback.get().get(site)?.downcast::<Access>()?;
        let cache = record.borrow()?;
        let object = receiver.downcast::<Object>()?.borrow()?;
        if object.kind.get().is_some() || receiver.downcast::<PrimitiveWrapper>().is_some()
            || cache.key.get() != key || !Value::from(cache.shape.get()).same_bits(object.shape.get().into()) {
            return None;
        }
        if let Some(proto) = cache.prototype.get() {
            let token = proto.downcast::<Object>()?.borrow()?.validity.get()?;
            if !Value::from(token).same_bits(cache.validity.get()?.into()) { return None; }
        }
        Some(record)
    }

    fn record_access(&self, function: Gc<Function>, site: usize, receiver: Value, key: Key) -> JsResult<()> {
        if key.as_index().is_some() || site > u16::MAX as usize { return Ok(()); }
        let Some(object) = receiver.downcast::<Object>().and_then(Gc::borrow) else { return Ok(()); };
        if object.kind.get().is_some() || receiver.downcast::<PrimitiveWrapper>().is_some() { return Ok(()); }
        let shape = object.layout();
        let own = self.slot_index(&shape, key)?;
        let (slot, desc, prototype, validity) = if let Some(index) = own {
            (index, self.read(&object, key)?, None, None)
        } else {
            // Dictionary keys can be appended in place. An existing own slot
            // survives appends, but a prototype lookup may be shadowed.
            if shape.dictionary.get() { return Ok(()); }
            let proto = shape.prototype.get();
            let Some(parent) = proto.downcast::<Object>().and_then(Gc::borrow) else { return Ok(()); };
            if parent.kind.get().is_some() || proto.downcast::<PrimitiveWrapper>().is_some() { return Ok(()); }
            let layout = parent.layout();
            let Some(index) = self.slot_index(&layout, key)? else { return Ok(()); };
            if parent.validity.get().is_none() { parent.validity.set(Some(self.heap.try_alloc(true)?)); }
            (index, self.read(&parent, key)?, Some(proto), parent.validity.get())
        };
        let Some(desc) = desc.filter(|d| d.is_data()) else { return Ok(()); };
        let Some(f) = function.borrow() else { return Ok(()); };
        let entry = Access::new(key, object.shape.get(), slot * 2, desc.writable == Some(true), prototype, validity);
        self.store_at(f.feedback.get(), site, self.heap.try_alloc(entry)?.into())
    }

    /// Look up a global binding, distinguishing an absent name from undefined.
    ///
    /// # Errors
    /// Preserves accessor exceptions and abrupt completion of property checks.
    pub fn global_binding(&self, function: Option<Gc<Function>>, site: usize, key: Key) -> JsResult<Option<Value>> {
        self.poll()?;
        let global = self.global();
        if let Some(f) = function
            && let Some(hit) = self.feedback(f, site, global, key).and_then(Gc::borrow)
            && hit.prototype.get().is_none()
            && let Some(value) = self.require_object(global)?.slots.get().get(hit.slot.get()) {
            return Ok(Some(value));
        }
        if !self.has(global, key)? { return Ok(None); }
        let result = self.get(global, key)?;
        if let Some(f) = function { self.record_access(f, site, global, key)?; }
        Ok(Some(result))
    }

    pub fn get_cached(&self, function: Gc<Function>, site: usize, receiver: Value, key: Key) -> JsResult<Value> {
        self.poll()?;
        if let Some(hit) = self.feedback(function, site, receiver, key).and_then(Gc::borrow) {
            let source = hit.prototype.get().unwrap_or(receiver);
            if let Some(value) = self.require_object(source)?.slots.get().get(hit.slot.get()) { return Ok(value); }
        }
        let result = self.get(receiver, key)?;
        self.record_access(function, site, receiver, key)?;
        Ok(result)
    }

    pub fn set_cached(&self, function: Gc<Function>, site: usize, receiver: Value, key: Key, value: Value) -> JsResult<()> {
        self.poll()?;
        if let Some(hit) = self.feedback(function, site, receiver, key).and_then(Gc::borrow)
            && hit.prototype.get().is_none() && hit.writable.get() {
            let object = self.require_object(receiver)?;
            object.invalidate();
            object.slots.get().set(hit.slot.get(), value);
            return Ok(());
        }
        self.set(receiver, key, value)?;
        self.record_access(function, site, receiver, key)
    }
}
