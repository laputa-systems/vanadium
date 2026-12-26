//! Partial port of V8 src/objects/js-objects.cc: ordinary descriptors, prototype traversal and primitive conversion.

use crate::{Attributes, Context, Descriptor, JsResult, Value};

impl Descriptor {
    pub fn data(value: Value, attributes: Attributes) -> Self {
        let Attributes { writable, enumerable, configurable } = attributes;
        Self { value: Some(value), writable: Some(writable), enumerable: Some(enumerable),
            configurable: Some(configurable), ..Self::default() }
    }

    pub fn is_accessor(self) -> bool { self.get.is_some() || self.set.is_some() }
    pub fn is_data(self) -> bool { self.value.is_some() || self.writable.is_some() }

    pub(crate) fn validate(self, cx: &Context) -> JsResult<()> {
        if self.is_accessor() && self.is_data() {
            return Err(cx.type_error("Invalid property descriptor. Cannot both specify accessors and a value or writable attribute"));
        }
        for function in [self.get, self.set].into_iter().flatten() {
            if !function.same_bits(Value::undefined()) && !cx.is_callable(function) {
                return Err(cx.type_error("Getter or setter must be a function"));
            }
        }
        Ok(())
    }

    pub(crate) fn apply(self, cx: &Context, current: Option<Self>, extensible: bool) -> Option<Self> {
        if current.is_none() && !extensible { return None; }
        let old = current.unwrap_or_default();
        let accessor = self.is_accessor() || (!self.is_data() && old.is_accessor());
        if old.configurable == Some(false) {
            if self.configurable == Some(true)
                || self.enumerable.is_some_and(|value| Some(value) != old.enumerable)
                || accessor != old.is_accessor() { return None; }
            if old.writable == Some(false)
                && (self.writable == Some(true) || self.value.zip(old.value).is_some_and(|(a,b)| !cx.same_value(a,b))) {
                return None;
            }
            if self.get.zip(old.get).is_some_and(|(a,b)| !cx.same_value(a,b))
                || self.set.zip(old.set).is_some_and(|(a,b)| !cx.same_value(a,b)) { return None; }
        }
        let mut complete = Self {
            enumerable: self.enumerable.or(old.enumerable).or(Some(false)),
            configurable: self.configurable.or(old.configurable).or(Some(false)),
            ..Self::default()
        };
        if accessor {
            complete.get = self.get.or(old.get).or(Some(Value::undefined()));
            complete.set = self.set.or(old.set).or(Some(Value::undefined()));
        } else {
            complete.value = self.value.or(old.value).or(Some(Value::undefined()));
            complete.writable = self.writable.or(old.writable).or(Some(false));
        }
        Some(complete)
    }
}
