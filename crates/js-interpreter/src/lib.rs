//! Partial port of V8 src/interpreter/bytecodes.h: accumulator and register operations.

mod compile;
mod execute;
pub use execute::invoke;

use js_parser::Op;
use js_runtime::{Buf, Context, JsResult, List, Shared, Value, cell};

#[derive(Clone, Copy)]
enum Instruction {
    Constant(usize),
    Load(usize),
    Save(usize),
    This,
    Closure(usize),
    Declare(usize),
    Return,
    Throw,
    Unsupported(&'static str),
    Binary(Op, usize),
    Call(usize, usize),
    End,
}

struct Code {
    instructions: Buf<Instruction>,
    registers: usize,
    name: String,
    strict: bool,
    start: u32,
    end: u32,
    arrow: bool,
    method: bool,
}

cell! { struct Bytecode { code: Shared<Code>, constants: List, parameters: List, source: Value } }

pub fn evaluate(cx: &Context, program: &js_parser::Program, source: Value) -> JsResult<Value> {
    let bytecode = compile::compile(cx, program, source)?;
    execute::run(cx, bytecode)
}
