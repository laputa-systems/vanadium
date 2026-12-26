//! Partial port of V8 src/interpreter/bytecodes.h: missing suspension and class initialization bytecodes.
//!
//! Compile and run an already parsed script on the current context's register stack.
//!
//! ```
//! use js_parser::{ErrorKind, Goal, parse};
//! use js_runtime::Context;
//! let cx = Context::new(4 << 20, false)?;
//! let source: &[u16] = &[49, 43, 50];
//! let program = parse(source, Goal::Script, 48,
//!     |_, _| Err(ErrorKind::Unsupported("regexp")), || Ok(()))
//!     .map_err(|_| cx.syntax_error("Invalid script"))?;
//! let result = js_interpreter::evaluate(&cx, &program, cx.utf16(source)?)?;
//! assert_eq!(result.as_number(), Some(3.));
//! # Ok::<(), js_runtime::Throw>(())
//! ```

mod compile;
mod execute;
#[doc(inline)]
pub use execute::{compile_function, evaluate_module, hooks};

use std::cell::Cell;
use js_parser::Op;
use js_runtime::{Buf, Context, JsResult, List, Shared, Value, cell};

#[derive(Clone, Copy)]
enum Arguments { Fixed(usize), Collected(usize) }

#[derive(Clone, Copy)]
enum Instruction {
    Constant(usize),
    Load(usize),
    LoadOrUndefined(usize),
    Set(usize),
    Get(usize),
    Put(usize),
    ToKey,
    ToString,
    ObjectLiteral,
    RegExpLiteral(usize, usize),
    ArrayLiteral(usize),
    SetPrototype(usize),
    Define(usize, Option<js_parser::Method>),
    Element(usize, u32),
    Restore(usize),
    Unary(Op),
    Numeric,
    InvalidTarget,
    BranchDefined(usize),
    BranchNotUndefined(usize),
    Jump(usize),
    Branch(bool, usize),
    SaveEnvironment(usize),
    RestoreEnvironment(usize),
    NextIteration,
    CopyProperties(usize),
    BranchNullish(usize),
    Catch(Option<usize>),
    ExitScope,
    Delete(usize),
    Enumerate,
    NextKey(usize, usize),
    Save(usize),
    This,
    Closure(usize),
    Declare(usize),
    EnterScope,
    EnterBody,
    Variable(usize),
    CopyBlockFunction(usize),
    Lexical(usize),
    Initialize(usize, bool),
    InferName(usize),
    CheckBase(usize),
    InvokeFinally(usize, usize),
    ResumeFinally(usize),
    Return,
    Throw,
    Binary(Op, usize),
    StartList(usize),
    Append(usize),
    Extend(usize),
    FinishArray(usize),
    Call(usize, Arguments),
    EvalCall(usize, Arguments),
    FunctionOp(compile::functions::Opcode),
    LoopOp(compile::loops::Opcode),
    DeleteBinding(usize),
    Construct(usize, Arguments),
    ClassOp(compile::classes::Opcode),
    GeneratorOp(compile::generators::Opcode),
    AsyncOp(compile::r#async::Opcode),
    PatternOp(compile::destructuring::Opcode),
    EvalOp(compile::eval::Opcode),
    ModuleOp(compile::modules::Opcode),
    DisposalOp(compile::disposal::Opcode),
    End,
}

struct Handler { start: usize, end: usize, target: usize, saved: usize }

#[derive(Clone, Copy, PartialEq, Eq)]
enum GlobalBinding { Lexical, Var, Function }

struct Code {
    instructions: Buf<Cell<Instruction>>,
    handlers: Buf<Handler>,
    registers: usize,
    name: String,
    strict: bool,
    start: u32,
    end: u32,
    arrow: bool,
    method: bool,
    arguments: bool,
    formal_length: u32,
    rest: bool,
    parameter_defaults: bool,
    parameter_base: Option<usize>,
    named_expression: bool,
    block_functions: Buf<usize>,
    globals: Buf<(usize, GlobalBinding)>,
}

cell! { struct Bytecode { code: Shared<Code>, constants: List, names: List<js_runtime::Key>, parameters: List<js_runtime::Key>, source: Value } }

/// Compile a script using its original source for function text.
///
/// # Errors
/// Propagates exceptions and stops from compilation or execution.
pub fn evaluate(cx: &Context, program: &js_parser::Program, source: Value) -> JsResult<Value> {
    let bytecode = compile::compile(cx, program, source)?;
    execute::run(cx, bytecode)
}
