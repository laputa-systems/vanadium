//! Partial port of V8 src/interpreter/bytecode-generator.cc: arithmetic and calls.

use super::{Bytecode, Code, Instruction::*};
use js_parser::{Id, Kind, Program};
use js_runtime::{Buf, Context, Gc, JsResult, List, Shared, Value};

pub(super) fn compile(cx: &Context, program: &Program, source: Value) -> JsResult<Gc<Bytecode>> {
    generate(cx, program, source, None)
}

fn generate(cx: &Context, program: &Program, source: Value, function: Option<(Id, &js_parser::Function)>) -> JsResult<Gc<Bytecode>> {
    let mut code = Code {
        instructions: Buf::new(), registers: 0, name: String::new(), strict: program.strict,
        start: 0, end: 0, arrow: false, method: false,
    };
    let parameters = cx.list();
    let body = if let Some((id, f)) = function {
        code.name = f.name.clone().unwrap_or_default();
        code.strict = f.strict;
        code.start = program.node(id).start as u32;
        code.end = program.node(id).end as u32;
        code.arrow = f.arrow;
        code.method = f.method.is_some();
        for param in &f.params {
            cx.poll()?;
            parameters.push(cx.heap(), cx.string(param)?)?;
        }
        &f.body
    } else { &program.body };
    let mut compiler = Compiler { cx, program, code, source, constants: cx.list(), next: 0 };
    compiler.body(body)?;
    if function.is_some() { compiler.emit(Constant(compiler.pool(Value::undefined())?)); }
    compiler.emit(End);
    Ok(cx.heap().try_alloc(Bytecode::new(Shared::new(compiler.code), compiler.constants, parameters, source))?)
}

struct Compiler<'a> {
    cx: &'a Context,
    program: &'a Program,
    code: Code,
    source: Value,
    constants: List,
    next: usize,
}

impl Compiler<'_> {
    fn emit(&mut self, instruction: super::Instruction) {
        self.code.instructions.push(instruction);
    }

    fn reserve(&mut self, count: usize) -> JsResult<usize> {
        let start = self.next;
        self.next = start.checked_add(count).ok_or(js_runtime::Limit)?;
        self.code.registers = self.code.registers.max(self.next);
        Ok(start)
    }

    fn pool(&self, value: Value) -> JsResult<usize> {
        let index = self.constants.len();
        self.constants.push(self.cx.heap(), value)?;
        Ok(index)
    }

    fn body(&mut self, body: &[Id]) -> JsResult<()> {
        for &id in body {
            self.cx.poll()?;
            if let Kind::Function(f) = &self.program.node(id).kind && f.declaration {
                self.visit(id)?;
                self.emit(Declare(self.pool(self.cx.string(f.name.as_deref().ok_or(js_runtime::Limit)?)?)?));
            }
        }
        for &id in body {
            self.cx.poll()?;
            if !matches!(&self.program.node(id).kind, Kind::Function(f) if f.declaration) { self.visit(id)?; }
        }
        Ok(())
    }

    fn visit(&mut self, id: Id) -> JsResult<()> {
        let cx = self.cx;
        cx.check_stack()?;
        let next = self.next;
        match &self.program.node(id).kind {
            Kind::Empty => {}
            Kind::Block(body) => self.body(body)?,
            Kind::This => self.emit(This),
            Kind::Function(f) => {
                if f.flavor != js_parser::Flavor::Normal {
                    self.emit(Unsupported(if f.flavor.is_async() { "async functions" } else { "generators" }));
                } else {
                    let compiled = generate(cx, self.program, self.source, Some((id, f)))?;
                    self.emit(Closure(self.pool(compiled.into())?));
                }
            }
            Kind::Return(expr) => {
                if let Some(expr) = expr { self.visit(*expr)?; }
                else { self.emit(Constant(self.pool(Value::undefined())?)); }
                self.emit(Return);
            }
            Kind::Throw(expr) => { self.visit(*expr)?; self.emit(Throw); }
            Kind::Expression(expr) => self.visit(*expr)?,
            Kind::Identifier(name) => self.emit(Load(self.pool(cx.string(name)?)?)),
            Kind::Number(n) => self.emit(Constant(self.pool(Value::number(*n))?)),
            Kind::Bool(b) => self.emit(Constant(self.pool(Value::bool(*b))?)),
            Kind::Null => self.emit(Constant(self.pool(Value::null())?)),
            Kind::String(s) => self.emit(Constant(self.pool(cx.utf16(s)?)?)),
            Kind::Binary(op, left, right) => {
                self.visit(*left)?;
                let reg = self.reserve(1)?;
                self.emit(Save(reg));
                self.visit(*right)?;
                self.emit(Binary(*op, reg));
            }
            Kind::Call(target, args) => {
                self.visit(*target)?;
                let start = self.reserve(1 + args.len())?;
                self.emit(Save(start));
                for (i, &arg) in args.iter().enumerate() {
                    self.visit(arg)?;
                    self.emit(Save(start + 1 + i));
                }
                self.emit(Call(start, args.len()));
            }
            _ => self.emit(Unsupported("syntax node")),
        }
        self.next = next;
        Ok(())
    }
}
