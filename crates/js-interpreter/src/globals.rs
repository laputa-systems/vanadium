//! Partial port of V8 src/runtime/runtime-scopes.cc: script globals without eval declarations.

use super::{Bytecode, Environment};
use crate::GlobalBinding;
use js_runtime::{Attributes, Context, Descriptor, Gc, JsResult, Key, Lease, Value, cell};

cell! { pub(super) struct Global {
    pub(super) lexical: Gc<Environment>, names: Value
} }

pub(super) fn current(cx: &Context) -> JsResult<Lease<Global>> {
    let realm = cx.realm().borrow().expect("the current realm is rooted");
    if let Some(global) = realm.state.get().downcast::<Global>() {
        return Ok(global.borrow().expect("the realm traces its global environment"));
    }
    let object = cx.heap().try_alloc(Environment::new(None, cx.global(), cx.global_this(), cx.global(), false))?;
    let bindings = cx.object_with_prototype(Value::null())?;
    let lexical = cx.heap().try_alloc(Environment::new(Some(object), bindings, cx.global_this(), cx.global(), false))?;
    let names = cx.object_with_prototype(Value::null())?;
    let global = cx.heap().try_alloc(Global::new(lexical, names))?;
    realm.state.set(global.into());
    Ok(global.borrow().expect("the newly attached environment is live"))
}

impl Global {
    fn bindings(&self) -> Value {
        self.lexical.get().borrow().expect("the global traces its lexical environment").bindings.get()
    }

    pub(super) fn instantiate(&self, cx: &Context, body: &Bytecode) -> JsResult<()> {
        let code = body.code.get().get();
        let declarations = code.globals.as_slice();
        let key = |index| body.names.get().get(index).expect("global declarations reference pooled names");
        // Every conflict must precede any change visible to the next script.
        for &(index, kind) in declarations {
            cx.poll()?;
            let name = key(index);
            if cx.has(self.bindings(), name)? || kind == GlobalBinding::Lexical
                && (cx.has(self.names.get(), name)?
                    || cx.own_property(cx.global(), name)?.is_some_and(|d| d.configurable == Some(false))) {
                return Err(cx.syntax_error("Identifier has already been declared"));
            }
        }
        for &(index, kind) in declarations {
            cx.poll()?;
            if kind == GlobalBinding::Lexical { continue; }
            if let Some(desc) = cx.own_property(cx.global(), key(index))? {
                if kind == GlobalBinding::Function && desc.configurable != Some(true)
                    && (desc.writable != Some(true) || desc.enumerable != Some(true)) {
                    return Err(cx.type_error("Cannot redefine property"));
                }
            } else if !cx.is_extensible(cx.global())? {
                return Err(cx.type_error("Cannot declare global variable"));
            }
        }
        for &(index, kind) in declarations {
            cx.poll()?;
            let name = key(index);
            match kind {
                GlobalBinding::Lexical => cx.define(self.bindings(), name, Value::hole())?,
                GlobalBinding::Var => self.declare_var(cx, name)?,
                GlobalBinding::Function => cx.define(self.names.get(), name, Value::bool(true))?,
            }
        }
        Ok(())
    }

    fn declare_var(&self, cx: &Context, key: Key) -> JsResult<()> {
        if cx.own_property(cx.global(), key)?.is_none() {
            let desc = Descriptor::data(Value::undefined(), Attributes::VARIABLE);
            if !cx.define_property(cx.global(), key, desc)? {
                return Err(cx.type_error("Cannot declare global variable"));
            }
        }
        cx.define(self.names.get(), key, Value::bool(true))
    }

    pub(super) fn annex_var(&self, cx: &Context, key: Key) -> JsResult<()> {
        if !cx.has(self.bindings(), key)? &&
            (cx.own_property(cx.global(), key)?.is_some() || cx.is_extensible(cx.global())?) {
            self.declare_var(cx, key)?;
        }
        Ok(())
    }

    pub(super) fn declared(&self, cx: &Context, key: Key) -> JsResult<bool> {
        cx.has(self.names.get(), key)
    }

    pub(super) fn delete(&self, cx: &Context, key: Key) -> JsResult<bool> {
        if cx.own_property(cx.global(), key)?.is_none() { return Ok(true); }
        if !cx.delete(cx.global(), key)? { return Ok(false); }
        cx.delete(self.names.get(), key)
    }
}
