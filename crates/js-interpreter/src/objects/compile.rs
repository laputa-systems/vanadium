//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

use super::*;

impl Compiler<'_> {
    pub(super) fn object(&mut self, entries: &[(Id, Id)]) -> JsResult<()> {
        let object = self.reserve(2)?;
        self.emit(ObjectLiteral);
        self.emit(Save(object));
        for &(key, value) in entries { self.property(object, key, value)?; }
        self.emit(Restore(object));
        Ok(())
    }

    pub(super) fn spread_object(&mut self, entries: &[js_parser::ObjectProperty]) -> JsResult<()> {
        let object = self.reserve(2)?;
        self.emit(ObjectLiteral);
        self.emit(Save(object));
        for entry in entries {
            self.cx.poll()?;
            match *entry {
                js_parser::ObjectProperty::Pair(key, value) => self.property(object, key, value)?,
                js_parser::ObjectProperty::Spread(source) => {
                    self.visit(source)?;
                    self.emit(CopyProperties(object));
                }
            }
        }
        self.emit(Restore(object));
        Ok(())
    }

    fn property(&mut self, object: usize, key: Id, value: Id) -> JsResult<()> {
        self.cx.poll()?;
        if self.program.node(key).is_proto_setter() {
            self.visit(value)?;
            self.emit(SetPrototype(object));
        } else {
            self.visit(key)?;
            self.emit(ToKey);
            self.emit(Save(object + 1));
            self.visit(value)?;
            let naming = match &self.program.node(value).kind {
                Kind::Function(f) if f.name.is_none() => Some(f.method.unwrap_or(js_parser::Method::Ordinary)),
                _ => None,
            };
            self.emit(Define(object, naming));
        }
        Ok(())
    }

    pub(super) fn array(&mut self, elements: &[Option<Id>]) -> JsResult<()> {
        let object = self.reserve(1)?;
        for id in elements {
            self.cx.poll()?;
            if id.is_some_and(|v| matches!(self.program.node(v).kind, Kind::Spread(..))) {
                self.collect_values(object, elements.iter().copied())?;
                self.emit(FinishArray(object));
                return Ok(());
            }
        }
        self.emit(ArrayLiteral(elements.len()));
        self.emit(Save(object));
        for (i, element) in elements.iter().enumerate() {
            self.cx.poll()?;
            if let Some(id) = element {
                self.visit(*id)?;
                self.emit(Element(object, i as u32));
            }
        }
        self.emit(Restore(object));
        Ok(())
    }
}

impl Compiler<'_> {
    pub(super) fn chain_reference(&mut self, inner: Id, receiver: usize, delete: bool) -> JsResult<()> {
        let start = self.forward(None);
        let saved = self.chain.replace(self.position());
        self.emit(Constant(self.pool(if delete { Value::bool(true) } else { Value::undefined() })?));
        let end = self.forward(None);
        self.bind(start)?;
        if let Kind::Member(obj, key) | Kind::OptionalMember(obj, key) = self.program.node(inner).kind {
            self.visit(obj)?;
            if matches!(self.program.node(inner).kind, Kind::OptionalMember(..)) {
                self.emit(BranchNullish(self.chain.ok_or(js_runtime::Limit)?));
            }
            self.emit(Save(receiver));
            self.visit(key)?;
            self.emit(if delete { Delete(receiver) } else { Get(receiver) });
        } else {
            self.visit(inner)?;
            if delete { self.emit(Constant(self.pool(Value::bool(true))?)); }
        }
        self.bind(end)?;
        self.chain = saved;
        Ok(())
    }

    pub(super) fn delete_binding(&mut self, name: &str) -> JsResult<()> {
        self.code.arguments |= name == "arguments";
        self.emit(DeleteBinding(self.name(name)?));
        Ok(())
    }
}
