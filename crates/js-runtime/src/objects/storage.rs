//! Partial port of V8 src/objects/map.cc: named shape transitions without representation changes.
//! Partial port of V8 src/objects/elements.cc: ordered sparse elements.

use crate::{Context, Descriptor, Element, Gc, JsResult, Key, List, Object, Shape, Value, Weak};

const WRITABLE: u8 = 1;
const ENUMERABLE: u8 = 2;
const CONFIGURABLE: u8 = 4;
const ACCESSOR: u8 = 8;

impl Descriptor {
    fn encode(self) -> (u8, Value, Value) {
        let mut flags = 0;
        if self.writable == Some(true) { flags |= WRITABLE; }
        if self.enumerable == Some(true) { flags |= ENUMERABLE; }
        if self.configurable == Some(true) { flags |= CONFIGURABLE; }
        if self.is_accessor() { flags |= ACCESSOR; }
        (flags, self.value.or(self.get).unwrap_or(Value::undefined()), self.set.unwrap_or(Value::undefined()))
    }

    fn decode(flags: u8, first: Value, second: Value) -> Self {
        let accessor = flags & ACCESSOR != 0;
        Self {
            value: (!accessor).then_some(first),
            writable: (!accessor).then_some(flags & WRITABLE != 0),
            get: accessor.then_some(first),
            set: accessor.then_some(second),
            enumerable: Some(flags & ENUMERABLE != 0),
            configurable: Some(flags & CONFIGURABLE != 0),
        }
    }
}

impl Context {
    fn shape(&self, proto: Value, dictionary: bool) -> JsResult<Gc<Shape>> {
        Ok(self.heap.try_alloc(Shape::new(proto, self.heap.list_of(), self.heap.list_of(),
            self.heap.list_of(), dictionary))?)
    }

    fn transition(&self, choices: List<Weak<Shape>>, matches: impl Fn(&Shape) -> bool,
                  make: impl FnOnce() -> JsResult<Gc<Shape>>) -> JsResult<Gc<Shape>> {
        let mut free = None;
        for i in 0..choices.len() {
            self.poll()?;
            if let Some(shape) = choices.get(i).and_then(|weak| weak.get(&self.heap)) {
                let lease = shape.borrow().expect("a selected live transition or freshly allocated shape is live");
                if matches(&lease) { return Ok(shape); }
            } else { free = Some(i); }
        }
        let shape = make()?;
        let weak = self.heap.weak(shape);
        if let Some(index) = free { choices.set(index, weak); }
        else { choices.push(&self.heap, weak)?; }
        Ok(shape)
    }

    pub(super) fn empty_shape(&self, proto: Value) -> JsResult<Gc<Shape>> {
        self.transition(self.roots.shapes.get(), |s| s.prototype.get().same_bits(proto), || self.shape(proto, false))
    }

    fn copy_shape(&self, old: &Shape, proto: Value, omit: Option<usize>, dictionary: bool) -> JsResult<Gc<Shape>> {
        let shape = self.shape(proto, dictionary)?;
        let next = shape.borrow().expect("a selected live transition or freshly allocated shape is live");
        for i in 0..old.keys.get().len() {
            self.poll()?;
            if omit == Some(i) { continue; }
            next.keys.get().push(&self.heap, old.keys.get().get(i).expect("shape copies iterate the original keys"))?;
            next.flags.get().push(&self.heap, old.flags.get().get(i).expect("each shape key has flags"))?;
        }
        Ok(shape)
    }

    pub(super) fn change_prototype(&self, object: &Object, proto: Value) -> JsResult<()> {
        let old = object.layout();
        let next = self.copy_shape(&old, proto, None, old.dictionary.get())?;
        object.shape.set(next);
        object.invalidate();
        Ok(())
    }

    pub(super) fn slot_index(&self, shape: &Shape, key: Key) -> JsResult<Option<usize>> {
        let keys = shape.keys.get();
        for i in 0..keys.len() {
            self.poll()?;
            if keys.get(i) == Some(key) { return Ok(Some(i)); }
        }
        Ok(None)
    }

    fn element_index(&self, elements: List<Gc<Element>>, index: u32) -> JsResult<(usize, bool)> {
        let mut low = 0;
        let mut high = elements.len();
        while low < high {
            self.poll()?;
            let mid = low + (high - low) / 2;
            let item = elements.get(mid).and_then(Gc::borrow).expect("binary search stays inside the traced element list");
            match item.index.get().cmp(&index) {
                std::cmp::Ordering::Less => low = mid + 1,
                std::cmp::Ordering::Equal => return Ok((mid, true)),
                std::cmp::Ordering::Greater => high = mid,
            }
        }
        Ok((low, false))
    }

    pub(super) fn read(&self, object: &Object, key: Key) -> JsResult<Option<Descriptor>> {
        if let Some(index) = key.as_index() {
            let elements = object.elements.get();
            let (i, exists) = self.element_index(elements, index)?;
            if !exists { return Ok(None); }
            let item = elements.get(i).and_then(Gc::borrow).expect("an in-range element is traced by its object");
            return Ok(Some(Descriptor::decode(item.flags.get(), item.first.get(), item.second.get())));
        }
        let shape = object.layout();
        let Some(i) = self.slot_index(&shape, key)? else { return Ok(None); };
        let slots = object.slots.get();
        Ok(Some(Descriptor::decode(shape.flags.get().get(i).expect("each shape key has flags"),
            slots.get(2*i).expect("each shape key has a value or getter slot"), slots.get(2*i+1).expect("each shape key has a reserved setter slot"))))
    }

    pub(super) fn write(&self, object: &Object, key: Key, desc: Descriptor) -> JsResult<()> {
        let (flags, first, second) = desc.encode();
        object.invalidate();
        if let Some(index) = key.as_index() {
            let elements = object.elements.get();
            let (i, exists) = self.element_index(elements, index)?;
            if exists {
                let item = elements.get(i).and_then(Gc::borrow).expect("an in-range element is traced by its object");
                item.flags.set(flags);
                item.first.set(first);
                item.second.set(second);
            } else {
                let item = self.heap.try_alloc(Element::new(index, flags, first, second))?;
                if i == elements.len() { elements.push(&self.heap, item)?; }
                else { self.splice(object, i, Some(item))?; }
            }
            return Ok(());
        }
        let old = object.layout();
        let slots = object.slots.get();
        if let Some(i) = self.slot_index(&old, key)? {
            if old.flags.get().get(i) != Some(flags) {
                let next = self.copy_shape(&old, old.prototype.get(), None, true)?;
                next.borrow().expect("a freshly copied shape is live").flags.get().set(i, flags);
                object.shape.set(next);
            }
            slots.set(2*i, first);
            slots.set(2*i+1, second);
            return Ok(());
        }
        let n = old.keys.get().len();
        let append = |shape: &Shape| -> JsResult<()> {
            shape.flags.get().push(&self.heap, flags)?;
            if let Err(limit) = shape.keys.get().push(&self.heap, key) {
                shape.flags.get().truncate(n);
                return Err(limit.into());
            }
            Ok(())
        };
        let next = if old.dictionary.get() { None } else if n >= 32 {
            let private = self.copy_shape(&old, old.prototype.get(), None, true)?;
            let lease = private.borrow().expect("a freshly copied private shape is live");
            append(&lease)?;
            Some(private)
        } else {
            Some(self.transition(old.transitions.get(),
                |s| s.keys.get().get(n) == Some(key) && s.flags.get().get(n) == Some(flags), || {
                    let shape = self.copy_shape(&old, old.prototype.get(), None, false)?;
                    let lease = shape.borrow().expect("a selected live transition or freshly allocated shape is live");
                    append(&lease)?;
                    Ok(shape)
                })?)
        };
        slots.push(&self.heap, first)?;
        if let Err(limit) = slots.push(&self.heap, second) {
            slots.truncate(2*n);
            return Err(limit.into());
        }
        if let Some(next) = next { object.shape.set(next); }
        else if let Err(error) = append(&old) {
            slots.truncate(2*n);
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn shrink(&self, object: &Object, length: u32) -> JsResult<Option<u32>> {
        let elements = object.elements.get();
        for i in (0..elements.len()).rev() {
            self.poll()?;
            let item = elements.get(i).and_then(Gc::borrow).expect("an in-range element is traced by its object");
            if item.index.get() < length { break; }
            if item.flags.get() & CONFIGURABLE == 0 { return Ok(Some(item.index.get())); }
            elements.truncate(i);
        }
        Ok(None)
    }

    fn splice(&self, object: &Object, start: usize, insert: Option<Gc<Element>>) -> JsResult<()> {
        let elements = object.elements.get();
        let next = self.heap.list_of();
        for i in 0..elements.len() {
            self.poll()?;
            if i == start {
                if let Some(item) = insert { next.push(&self.heap, item)?; }
                else { continue; }
            }
            next.push(&self.heap, elements.get(i).expect("splice iterates an unchanged element list"))?;
        }
        object.elements.set(next);
        Ok(())
    }

    pub(super) fn remove(&self, object: &Object, key: Key) -> JsResult<()> {
        object.invalidate();
        if let Some(index) = key.as_index() {
            let elements = object.elements.get();
            let (start, exists) = self.element_index(elements, index)?;
            if exists && start + 1 == elements.len() { elements.truncate(start); }
            else if exists { self.splice(object, start, None)?; }
        } else {
            let old = object.layout();
            let Some(start) = self.slot_index(&old, key)? else { return Ok(()); };
            let shape = self.copy_shape(&old, old.prototype.get(), Some(start), true)?;
            let slots = object.slots.get();
            let next = self.list();
            for i in 0..slots.len() {
                self.poll()?;
                if i / 2 != start { next.push(&self.heap, slots.get(i).expect("removal iterates the original slot list"))?; }
            }
            object.slots.set(next);
            object.shape.set(shape);
        }
        Ok(())
    }
}
