//! Partial port of V8 src/objects/string.cc: flat two-byte strings, including lone surrogates.
//! Partial port of V8 src/objects/string-table.cc: internalized property names.

use crate::{Buf, Context, Flat, Gc, JsResult, JsSymbol, Key, Symbol, Value, cell};

pub const MAX_STRING_LENGTH: usize = (1 << 29) - 24;

cell! { pub struct JsString { units: Flat<u16>, pub length: usize } }

impl JsString {
    pub fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> Option<R> { self.units.get().with(read) }
}

impl Context {
    pub fn string(&self, text: &str) -> JsResult<Value> {
        let mut buf = Buf::new();
        for (i, unit) in text.encode_utf16().enumerate() {
            self.poll()?;
            if i >= MAX_STRING_LENGTH { return Err(self.range_error("Invalid string length")); }
            buf.push(unit);
        }
        self.utf16(buf.as_slice())
    }

    pub fn utf16(&self, units: &[u16]) -> JsResult<Value> {
        self.poll()?;
        if units.len() > MAX_STRING_LENGTH { return Err(self.range_error("Invalid string length")); }
        let flat = self.heap.flat(units)?;
        Ok(self.heap.try_alloc(JsString::new(flat, units.len()))?.into())
    }

    pub fn flatten(&self, value: Value) -> JsResult<Flat<u16>> {
        let string = value.downcast::<JsString>().and_then(Gc::borrow)
            .ok_or_else(|| self.type_error("String expected"))?;
        Ok(string.units.get())
    }

    pub fn with_str<R>(&self, value: Value, read: impl FnOnce(&[u16]) -> R) -> JsResult<R> {
        self.flatten(value)?.with(read).ok_or_else(|| self.type_error("String expected"))
    }

    pub fn concat(&self, left: Value, right: Value) -> JsResult<Value> {
        let mut buf = Buf::new();
        for value in [left, right] {
            self.with_str(value, |text| {
                if text.len().saturating_add(buf.as_slice().len()) > MAX_STRING_LENGTH {
                    return Err(self.range_error("Invalid string length"));
                }
                for &unit in text {
                    self.poll()?;
                    buf.push(unit);
                }
                Ok(())
            })??;
        }
        self.utf16(buf.as_slice())
    }

    pub fn key(&self, text: &str) -> JsResult<Key> {
        let mut buf = Buf::new();
        for unit in text.encode_utf16() {
            self.poll()?;
            buf.push(unit);
        }
        self.intern(buf.as_slice())
    }

    pub fn intern(&self, units: &[u16]) -> JsResult<Key> {
        if let Some(key) = index_key(units) { return Ok(key); }
        let mut hash = 0usize;
        for &unit in units {
            self.poll()?;
            hash = hash.wrapping_mul(31).wrapping_add(unit as usize);
        }
        let index = hash % 256;
        let buckets = self.roots.names.get();
        let names = if let Some(Some(names)) = buckets.get(index) { names }
            else {
                while buckets.len() <= index {
                    self.poll()?;
                    buckets.push(&self.heap, None)?;
                }
                let names = self.heap.list_of();
                buckets.set(index, Some(names));
                names
            };
        let mut free = None;
        for i in 0..names.len() {
            self.poll()?;
            let Some(name) = names.get(i).expect("the intern bucket is unchanged while scanning").get(&self.heap) else {
                free = Some(i);
                continue;
            };
            if self.with_str(name.into(), |s| s == units)? { return Ok(Key::name(name)); }
        }
        let name = self.utf16(units)?.downcast::<JsString>().expect("utf16 returns a string");
        let weak = self.heap.weak(name);
        if let Some(i) = free { names.set(i, weak); }
        else { names.push(&self.heap, weak)?; }
        Ok(Key::name(name))
    }

    pub fn key_value(&self, key: Key) -> JsResult<Value> {
        if let Some(index) = key.as_index() { return self.string(&index.to_string()); }
        key.as_name().ok_or_else(|| self.type_error("Invalid property key"))
    }

    pub fn symbol(&self, description: Value) -> JsResult<Value> {
        Ok(self.heap.try_alloc(JsSymbol::new(description))?.into())
    }

    pub fn symbol_description(&self, value: Value) -> JsResult<Value> {
        let symbol = value.downcast::<JsSymbol>().and_then(Gc::borrow)
            .ok_or_else(|| self.type_error("Symbol expected"))?;
        let description = symbol.description.get();
        let label = if description.same_bits(Value::undefined()) { self.string("")? } else { description };
        self.concat(self.concat(self.string("Symbol(")?, label)?, self.string(")")?)
    }

    pub fn well_known(&self, symbol: Symbol) -> JsResult<Key> {
        let symbols = self.roots.symbols.get();
        if let Some(value) = symbols.get(symbol as usize).and_then(Value::downcast::<JsSymbol>) {
            return Ok(Key::name(value));
        }
        let value = self.symbol(self.string(symbol.description())?)?;
        self.store_at(symbols, symbol as usize, value)?;
        Ok(Key::name(value.downcast::<JsSymbol>().expect("symbol creates a symbol")))
    }
}

fn index_key(units: &[u16]) -> Option<Key> {
    if units.is_empty() || units.len() > 10 || (units.len() > 1 && units.first() == Some(&48)) { return None; }
    let mut number = 0u32;
    for &unit in units {
        if !(48..=57).contains(&unit) { return None; }
        number = number.checked_mul(10)?.checked_add(u32::from(unit - 48))?;
    }
    Key::index(number)
}
