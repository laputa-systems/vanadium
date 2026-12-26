use super::{Gc, Plain, Trace, Tracer};
use std::{marker::PhantomData, rc::Rc};

pub(crate) const ADDRESS: u64 = (1 << 48) - 1;
const INTEGER: u64 = 0x7ff9 << 48;
const CELL: u64 = 0x7ffa << 48;
const SPECIAL: u64 = 0x7ffb << 48;

#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub struct Value(u64, PhantomData<Rc<()>>);

impl !Plain for Value {}

impl Value {
    pub fn number(x: f64) -> Self {
        let i = x as i32;
        let bits = if x.is_nan() {
            f64::NAN.to_bits()
        } else if (i as f64).to_bits() == x.to_bits() {
            INTEGER | i as u32 as u64
        } else {
            x.to_bits()
        };
        Self(bits, PhantomData)
    }

    pub const fn undefined() -> Self { Self(SPECIAL, PhantomData) }
    pub const fn null() -> Self { Self(SPECIAL | 1, PhantomData) }
    pub const fn bool(b: bool) -> Self { Self(SPECIAL | (2 + b as u64), PhantomData) }
    pub const fn hole() -> Self { Self(SPECIAL | 4, PhantomData) }

    pub fn same_bits(self, other: Self) -> bool { self.0 == other.0 }

    pub fn as_number(self) -> Option<f64> {
        match self.0 & !ADDRESS {
            INTEGER => Some(self.0 as i32 as f64),
            CELL | SPECIAL => None,
            _ => Some(f64::from_bits(self.0)),
        }
    }

    pub fn as_bool(self) -> Option<bool> {
        if self.same_bits(Self::bool(true)) { Some(true) }
        else if self.same_bits(Self::bool(false)) { Some(false) }
        else { None }
    }

    pub(crate) fn address(self) -> Option<usize> {
        (self.0 & !ADDRESS == CELL).then_some((self.0 & ADDRESS) as usize)
    }

    pub fn downcast<T: Trace>(self) -> Option<Gc<T>> {
        Gc::checked(self.address()?)
    }
}

impl<T> From<Gc<T>> for Value {
    fn from(gc: Gc<T>) -> Self { Self(CELL | gc.address as u64, PhantomData) }
}

// SAFETY: only the cell tag denotes an edge. Number construction canonicalizes
// all NaNs, and marking validates the decoded address against the live heap.
unsafe impl Trace for Value {
    fn trace(&self, tracer: &mut Tracer<'_>) {
        if let Some(address) = self.address() { tracer.mark(address); }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Key(Value);

impl !Plain for Key {}

impl Key {
    pub fn index(index: u32) -> Option<Self> {
        (index != u32::MAX).then(|| Self(Value::number(index.into())))
    }

    /// The caller interns strings before constructing a property key.
    pub fn name<T>(name: Gc<T>) -> Self { Self(Value::from(name)) }

    pub fn as_index(self) -> Option<u32> { self.0.as_number().map(|i| i as u32) }
    pub fn as_name(self) -> Option<Value> { self.0.address().map(|_| self.0) }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool { self.0.same_bits(other.0) }
}

impl Eq for Key {}

impl std::hash::Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, hasher: &mut H) { self.0.0.hash(hasher); }
}

// SAFETY: the wrapped value holds the entire index or interned name.
unsafe impl Trace for Key {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.trace(tracer); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_word_in_float_local() {
        let heap = crate::Heap::new(1024 * 1024, true);
        let bits = Value::from(heap.alloc(29u32)).0;
        let float = std::hint::black_box(f64::from_bits(bits));
        heap.collect();
        let value = Value(std::hint::black_box(float).to_bits(), PhantomData);
        assert_eq!(*value.downcast::<u32>().unwrap().borrow().unwrap(), 29);
        heap.collect_with(&(), false);
        assert!(value.downcast::<u32>().is_none());
    }

    #[test]
    fn numeric_boundaries_and_tags() {
        assert_eq!(size_of::<Value>(), 8);
        assert_eq!(size_of::<Gc<Value>>(), 8);
        for n in [0.0, -0.0, 1.5, f64::INFINITY, f64::NEG_INFINITY, i32::MIN as f64,
                  i32::MAX as f64, i32::MAX as f64 + 1.0, i32::MIN as f64 - 1.0] {
            assert_eq!(Value::number(n).as_number().unwrap().to_bits(), n.to_bits());
        }
        assert_eq!(Value::number(-1.0).0, INTEGER | u32::MAX as u64);
        for tag in [CELL, INTEGER, SPECIAL, 0xfffa000000000000] {
            let n = Value::number(f64::from_bits(tag | 0x1234));
            assert!(n.same_bits(Value::number(f64::NAN)));
            assert!(n.address().is_none());
        }
        assert_eq!(Key::index(u32::MAX - 1).unwrap().as_index(), Some(u32::MAX - 1));
        assert!(Key::index(u32::MAX).is_none());
    }
}
