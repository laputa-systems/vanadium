//! Partial port of V8 src/interpreter/bytecode-generator.cc: ordinary literal definitions.

use super::*;

impl Compiler<'_> {
    pub(super) fn object(&mut self, entries: &[(Id, Id)]) -> JsResult<()> {
        let object = self.reserve(2)?;
        self.emit(ObjectLiteral);
        self.emit(Save(object));
        for &(key, value) in entries {
            self.cx.poll()?;
            if self.program.node(key).is_proto_setter() {
                self.visit(value)?;
                self.emit(SetPrototype(object));
            } else {
                self.visit(key)?;
                self.emit(ToKey);
                self.emit(Save(object + 1));
                self.visit(value)?;
                let method = match &self.program.node(value).kind {
                    Kind::Function(f) => f.method,
                    _ => None,
                };
                self.emit(Define(object, method));
            }
        }
        self.emit(Restore(object));
        Ok(())
    }

    pub(super) fn array(&mut self, elements: &[Option<Id>]) -> JsResult<()> {
        let object = self.reserve(1)?;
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
