use super::Page;
use js_engine::{Array, Context, Gc, JsString, JsSymbol, Key, Object, PrimitiveWrapper, Throw, Value};
use web_protocol::{InspectorValue, MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES, ValueFailure};
use ValueFailure::{Chain, Internal, Unsupported};

impl Page<'_> {
    /// Copy an already evaluated object in this page's realm. Getters can
    /// execute script. Their jobs run after traversal, even after an ordinary
    /// exception. A retained storage or cookie failure prevents further
    /// getters and jobs from running during this inspection.
    ///
    /// # Errors
    /// Cycles and depth overflow return [`Chain`]. Primitive roots, unsupported
    /// children, oversized output and more than twice [`MAX_VALUE_NODES`]
    /// own keys across all object snapshots return [`Unsupported`].
    /// Uncaught getter or job exceptions, host failures and runtime stops
    /// return [`Internal`]. Check [`Page::storage_error`], [`Page::cookie_error`]
    /// and [`Context::take_stop`] before starting another turn. Catchable
    /// storage access and quota exceptions leave no retained host failure.
    pub fn inspect_value(&self, value: Value) -> Result<InspectorValue, ValueFailure> {
        let _root = value.downcast::<Object>().and_then(Gc::borrow).ok_or(Unsupported)?;
        self.scroll.invalidate();
        self.cx.in_realm(self.scripts.realm(), || {
            let host_failed = || self.cookie_error().is_some() || self.storage_error().is_some();
            if host_failed() { return Ok(Err(Internal)); }
            let mut copy = CopyTree {
                cx: self.cx,
                ancestors: [Value::undefined(); MAX_VALUE_DEPTH],
                nodes: MAX_VALUE_NODES - 1,
                bytes: MAX_VALUE_BYTES - 3,
                keys: MAX_VALUE_NODES * 2,
            };
            let result = copy.visit(value, 0);
            if host_failed() { return Ok(Err(Internal)); }
            self.cx.poll()?;
            self.cx.run_jobs()?;
            Ok(result)
        }).map_err(internal)?
    }
}

fn internal(_: Throw) -> ValueFailure { Internal }

struct CopyTree<'a> {
    cx: &'a Context,
    ancestors: [Value; MAX_VALUE_DEPTH],
    nodes: usize,
    bytes: usize,
    // Include skipped keys so sharing an object full of hidden properties
    // cannot multiply traversal work without spending the output budget.
    keys: usize,
}

fn spend(remaining: &mut usize, count: usize) -> Result<(), ValueFailure> {
    *remaining = remaining.checked_sub(count).ok_or(Unsupported)?;
    Ok(())
}

impl CopyTree<'_> {
    fn text(&mut self, value: Value) -> Result<InspectorValue, ValueFailure> {
        self.cx.with_str(value, |units| {
            spend(&mut self.bytes, std::mem::size_of_val(units))?;
            let mut result = InspectorValue::String(Default::default());
            if let InspectorValue::String(text) = &mut result {
                text.try_reserve_exact(units.len()).map_err(|_| Internal)?;
                text.extend_from_slice(units);
            }
            Ok(result)
        }).map_err(internal)?
    }

    fn visit(&mut self, value: Value, depth: usize) -> Result<InspectorValue, ValueFailure> {
        self.cx.check_stack().map_err(internal)?;
        if depth >= MAX_VALUE_DEPTH { return Err(Chain); }
        spend(&mut self.bytes, 1)?;
        if value.same_bits(Value::undefined()) || value.same_bits(Value::null()) {
            return Ok(InspectorValue::Null);
        }
        if let Some(boolean) = value.as_bool() { return Ok(InspectorValue::Boolean(boolean)); }
        if let Some(number) = value.as_number() {
            if !number.is_finite() { return Ok(InspectorValue::Null); }
            spend(&mut self.bytes, 8)?;
            return Ok(InspectorValue::Number(if number == 0.0 { 0.0 } else { number }));
        }
        spend(&mut self.bytes, 4)?;
        if value.downcast::<JsString>().is_some() {
            return self.text(value);
        }
        let _pin = value.downcast::<Object>().and_then(Gc::borrow).ok_or(Unsupported)?;
        if self.ancestors[..depth].iter().any(|parent| parent.same_bits(value)) {
            return Err(Chain);
        }
        self.ancestors[depth] = value;
        if value.downcast::<Array>().is_some() {
            self.array(value, depth + 1)
        } else {
            self.object(value, depth + 1)
        }
    }

    fn array(&mut self, value: Value, depth: usize) -> Result<InspectorValue, ValueFailure> {
        let length = self.cx.key("length").map_err(internal)?;
        let count = self.cx.get(value, length).map_err(internal)?.as_number().ok_or(Internal)? as usize;
        // Reserve every sibling before descending. A sparse array can have
        // billions of entries even when it has no own indexed properties.
        spend(&mut self.nodes, count)?;
        let mut result = InspectorValue::Array(Default::default());
        if let InspectorValue::Array(items) = &mut result {
            items.try_reserve_exact(count).map_err(|_| Internal)?;
            for index in 0..count {
                self.cx.poll().map_err(internal)?;
                let key = Key::index(index as u32).ok_or(Internal)?;
                let child = self.cx.get(value, key).map_err(internal)?;
                items.push(self.visit(child, depth)?);
            }
        }
        Ok(result)
    }

    fn object(&mut self, value: Value, depth: usize) -> Result<InspectorValue, ValueFailure> {
        // Boxed strings synthesize every index when asked for their keys.
        let string = value.downcast::<PrimitiveWrapper>().and_then(Gc::borrow)
            .and_then(|wrapper| wrapper.value.get().downcast::<JsString>()).and_then(Gc::borrow);
        if string.is_some_and(|s| s.length.get() > self.keys) { return Err(Unsupported); }
        let keys = self.cx.own_keys(value).map_err(internal)?;
        spend(&mut self.keys, keys.len())?;
        // A getter can remove remaining names from the object and collect.
        let keys = self.cx.heap().try_alloc(keys).map_err(|_| Internal)?.borrow().ok_or(Internal)?;
        let mut result = InspectorValue::Object(Default::default());
        if let InspectorValue::Object(fields) = &mut result {
            for index in 0..keys.len() {
                self.cx.poll().map_err(internal)?;
                let key = keys.get(index).ok_or(Internal)?;
                if key.as_name().and_then(Value::downcast::<JsSymbol>).is_some() { continue; }
                let desc = self.cx.own_property(value, key).map_err(internal)?;
                if desc.and_then(|d| d.enumerable) != Some(true) { continue; }
                let child = self.cx.get(value, key).map_err(internal)?;
                if child.same_bits(Value::undefined()) { continue; }
                spend(&mut self.nodes, 1)?;
                spend(&mut self.bytes, 4)?;
                let child = self.visit(child, depth)?;
                let name = self.cx.key_value(key).map_err(internal)?;
                fields.try_reserve(1).map_err(|_| Internal)?;
                let InspectorValue::String(name) = self.text(name)? else { return Err(Internal); };
                fields.push((name, child));
            }
        }
        Ok(result)
    }
}
