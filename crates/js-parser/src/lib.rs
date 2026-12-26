//! Partial port of V8 src/ast/ast.h: eager parser without module records
//! Partial port of V8 src/ast/scopes.h: declaration scopes without slot allocation
//!
//! Parse UTF-16 source into an arena of syntax nodes and declaration scopes.
//!
//! ```
//! use js_parser::{parse, Error, ErrorKind, Goal};
//! let source: Vec<_> = "print(1+2)".encode_utf16().collect();
//! let program = parse(&source, Goal::Script, 32,
//!     |_, _| Err(ErrorKind::Unsupported("regexp")), || Ok(()))?;
//! assert_eq!(program.body.len(), 1);
//! # Ok::<(), Error>(())
//! ```

use std::collections::BTreeMap;

mod scanner;
mod parser;
#[cfg(test)]
mod tests;

#[doc(inline)]
pub use parser::parse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal { Script, Strict, Module }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax(&'static str),
    Unsupported(&'static str),
    Limit,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub kind: ErrorKind,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} at UTF-16 offset {}", self.kind, self.offset)
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Id(usize);

#[derive(Debug)]
pub struct Program {
    pub body: Vec<Id>,
    pub strict: bool,
    pub scopes: Vec<Scope>,
    nodes: Vec<Node>,
}

impl Program {
    /// Look up a node in its originating program.
    ///
    /// # Panics
    /// Passing an id from a different program may index past the arena.
    pub fn node(&self, id: Id) -> &Node {
        &self.nodes[id.0]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding { Var, Let, Const, Function, Parameter, Catch }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method { Ordinary, Get, Set }

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    #[default]
    Normal,
    Async,
    Generator,
    AsyncGenerator,
}

impl Flavor {
    pub fn is_async(self) -> bool {
        matches!(self, Self::Async | Self::AsyncGenerator)
    }

    pub fn is_generator(self) -> bool {
        matches!(self, Self::Generator | Self::AsyncGenerator)
    }
}

#[derive(Debug)]
pub struct Scope {
    pub parent: Option<usize>,
    pub bindings: BTreeMap<String, Binding>,
}

/// Half-open range in UTF-16 code units.
#[derive(Debug)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub scope: usize,
    pub kind: Kind,
    proto_setter: bool,
    parenthesized: bool,
}

impl Node {
    /// True when grouping parentheses surround this expression itself.
    /// A parenthesized identifier does not supply a name in NamedEvaluation.
    pub fn is_parenthesized(&self) -> bool {
        self.parenthesized
    }

    /// Set only on the literal key of a noncomputed __proto__ colon property.
    pub fn is_proto_setter(&self) -> bool {
        self.proto_setter
    }
}

#[derive(Debug)]
pub struct Function {
    pub name: Option<String>,
    /// Identifier parameters in source order, excluding pattern positions.
    pub params: Vec<String>,
    /// Binding patterns indexed by original parameter position.
    pub patterns: Vec<(usize, Id)>,
    /// Default initializer expressions indexed by parameter position.
    pub defaults: Vec<(usize, Id)>,
    /// The last parameter receives the remaining arguments.
    pub rest: bool,
    pub body: Vec<Id>,
    pub strict: bool,
    pub scope: usize,
    pub declaration: bool,
    pub arrow: bool,
    pub method: Option<Method>,
    pub flavor: Flavor,
}

impl Function {
    pub fn has_simple_parameters(&self) -> bool {
        !self.rest && self.defaults.is_empty() && self.patterns.is_empty()
    }
}

/// Class members and initialization blocks in source order.
#[derive(Debug)]
pub enum ClassElement {
    Method(ClassMethod),
    Field(ClassField),
    /// A [`Kind::Block`] with its own lexical and var scope.
    StaticBlock(Id),
}

#[derive(Debug)]
pub struct ClassMethod {
    pub key: Id,
    pub computed: bool,
    pub is_static: bool,
    pub function: Id,
}

#[derive(Debug)]
pub struct ClassField {
    pub key: Id,
    pub computed: bool,
    pub is_static: bool,
    pub value: Option<Id>,
}

#[derive(Debug)]
pub enum ObjectProperty {
    Pair(Id, Id),
    Spread(Id),
}

#[derive(Debug)]
pub struct BindingProperty {
    pub key: Id,
    pub computed: bool,
    pub target: Id,
}

#[derive(Debug)]
pub enum BindingTarget {
    Name(String),
    Pattern(Id),
}

#[derive(Debug)]
pub struct Case {
    pub test: Option<Id>,
    pub body: Vec<Id>,
}

#[derive(Debug)]
pub enum Kind {
    Empty,
    Block(Vec<Id>),
    Expression(Id),
    Declaration(Binding, Vec<(String, Option<Id>)>),
    /// Immutable bindings requiring disposal. The initializer is absent only
    /// in a for-of head, where the iteration supplies the resource.
    ResourceDeclaration { asynchronous: bool, bindings: Vec<(String, Option<Id>)> },
    PatternDeclaration(Binding, Vec<(BindingTarget, Option<Id>)>),
    ObjectPattern { properties: Vec<BindingProperty>, rest: Option<Id> },
    ArrayPattern { elements: Vec<Option<Id>>, rest: Option<Id> },
    BindingDefault { target: Id, value: Id },
    Function(Function),
    Class { name: Option<String>, extends: Option<Id>, elements: Vec<ClassElement>, declaration: bool },
    Super,
    PrivateName(String),
    NewTarget,
    ImportMeta,
    ImportCall(Vec<Id>),
    Return(Option<Id>),
    Throw(Id),
    Try { body: Id, catch: Option<(Option<String>, Id)>, finally: Option<Id> },
    If { test: Id, then: Id, otherwise: Option<Id> },
    Label(String, Id),
    BreakLabel(String),
    ContinueLabel(String),
    CatchPattern(Id, Id),
    With(Id, Id),
    Debugger,
    Switch(Id, Vec<Case>),
    For { init: Option<Id>, test: Option<Id>, update: Option<Id>, body: Id },
    ForIn { init: Id, value: Id, body: Id },
    ForOf { init: Id, value: Id, body: Id },
    ForAwaitOf { init: Id, value: Id, body: Id },
    While(Id, Id),
    DoWhile(Id, Id),
    Break,
    Continue,
    Identifier(String),
    This,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(Vec<u16>),
    String(Vec<u16>),
    Template { strings: Vec<Vec<u16>>, expressions: Vec<Id> },
    TaggedTemplate { tag: Id, raw: Vec<Vec<u16>>, cooked: Vec<Option<Vec<u16>>>, expressions: Vec<Id> },
    RegExp(Vec<u16>, Vec<u16>),
    Array(Vec<Option<Id>>),
    Spread(Id),
    Object(Vec<(Id, Id)>),
    ObjectWithSpread(Vec<ObjectProperty>),
    OptionalMember(Id, Id),
    OptionalCall(Id, Vec<Id>),
    Chain(Id),
    Unary(Op, Id),
    Update { op: Op, target: Id, prefix: bool },
    Binary(Op, Id, Id),
    Assign(Op, Id, Id),
    Conditional(Id, Id, Id),
    Member(Id, Id),
    Call(Id, Vec<Id>),
    New(Id, Vec<Id>),
    Await(Id),
    Yield { value: Option<Id>, delegate: bool },
}

macro_rules! operators {
    ($($name:ident => $token:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Op { $($name),+ }

        impl Op {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => $token),+ }
            }

            fn from_token(token: &str) -> Option<Self> {
                match token { $($token => Some(Self::$name)),+, _ => None }
            }
        }
    }
}

operators! {
    Add => "+", Sub => "-", Mul => "*", Div => "/", Rem => "%", Pow => "**",
    BitAnd => "&", BitOr => "|", BitXor => "^", BitNot => "~",
    Shl => "<<", Shr => ">>", UShr => ">>>",
    Eq => "==", Ne => "!=", StrictEq => "===", StrictNe => "!==",
    Lt => "<", Le => "<=", Gt => ">", Ge => ">=",
    In => "in", InstanceOf => "instanceof",
    And => "&&", Or => "||", Nullish => "??", Not => "!",
    TypeOf => "typeof", Void => "void", Delete => "delete",
    Increment => "++", Decrement => "--", Comma => ",",
    Assign => "=", AddAssign => "+=", SubAssign => "-=", MulAssign => "*=",
    DivAssign => "/=", RemAssign => "%=", PowAssign => "**=",
    BitAndAssign => "&=", BitOrAssign => "|=", BitXorAssign => "^=",
    ShlAssign => "<<=", ShrAssign => ">>=", UShrAssign => ">>>=",
    AndAssign => "&&=", OrAssign => "||=", NullishAssign => "??=",
}
