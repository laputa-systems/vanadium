//! Partial port of V8 src/parsing/parser-base.h: no module declarations
//! Partial port of V8 src/parsing/parser.cc: no module declarations or lazy parsing
//! Partial port of V8 src/ast/scopes.cc: declaration conflicts without resolution

use std::collections::{BTreeMap, BTreeSet};

use crate::scanner::{Scanner, Symbol, Symbol::Operator, Token, Value};
use crate::{Binding, BindingProperty, BindingTarget, Case, ClassElement, ClassField, ClassMethod, Error, ErrorKind, Flavor, Function, Goal, Id, Kind, Method, Node, ObjectProperty, Op, Program, Scope};

type Result<T> = std::result::Result<T, Error>;
type RegExpCheck<'a> = dyn FnMut(&[u16], &[u16]) -> std::result::Result<(), ErrorKind> + 'a;

/// Parse one UTF-16 source, checking each regexp body and flags with the caller.
/// Both recursive productions and pending groups are bounded by the requested
/// depth (at most 48). Input is capped at 4 Mi code units and 256 Ki nodes.
///
/// # Errors
/// Reports syntax errors, unsupported constructs, limits and callback failures
/// at a UTF-16 offset. Callback stops are propagated without recovery.
pub fn parse(
    source: &[u16],
    goal: Goal,
    depth_limit: usize,
    mut check_regexp: impl FnMut(&[u16], &[u16]) -> std::result::Result<(), ErrorKind>,
    mut poll: impl FnMut() -> std::result::Result<(), ErrorKind>,
) -> Result<Program> {
    if source.len() > 4 * 1024 * 1024 {
        return Err(Error { offset: 0, kind: ErrorKind::Limit });
    }
    poll().map_err(|kind| Error { offset: 0, kind })?;
    let mut scanner = Scanner { source, pos: 0, module: goal == Goal::Module, poll: &mut poll };
    let look = scanner.next()?;
    let depth = depth_limit.min(48);
    let mut parser = Parser {
        scanner, look, end: 0, goal, check_regexp: &mut check_regexp,
        depth, groups_left: depth,
        program: Program {
            nodes: Vec::new(), body: Vec::new(), strict: goal != Goal::Script,
            scopes: vec![Scope { parent: None, bindings: Default::default() }],
        },
        scope: 0, function_scope: 0, loops: 0, switches: 0, vars: Vec::new(), flavor: Flavor::Normal,
        super_access: SuperAccess::None, in_params: false, ban_arguments: false, in_static_block: false,
        labels: Vec::new(), cover: Cover::default(),
        ordinary_block_functions: BTreeSet::new(), duplicate_proto: Vec::new(),
        private: Vec::new(), new_target: false,
        cover_defaults: BTreeSet::new(), computed_keys: BTreeSet::new(), trailing_spreads: BTreeSet::new(),
    };
    parser.program.body = parser.body(Symbol::End, true)?;
    // Only object literals keep the setter flag after cover grammar resolution.
    for key in parser.duplicate_proto {
        let node = parser.program.node(key);
        if node.proto_setter {
            return Err(Error { offset: node.start, kind: ErrorKind::Syntax("Duplicate __proto__ fields are not allowed in object literals") });
        }
    }
    if let Some(&offset) = parser.cover_defaults.first() {
        return Err(Error { offset, kind: ErrorKind::Syntax("Invalid shorthand property initializer") });
    }
    for (mut scope, target, name, offset) in parser.vars {
        while scope != target {
            let block = &parser.program.scopes[scope];
            if matches!(block.bindings.get(&name), Some(Binding::Let | Binding::Const | Binding::Function)) {
                return Err(Error { offset, kind: ErrorKind::Syntax("Identifier has already been declared") });
            }
            let Some(parent) = block.parent else { break };
            scope = parent;
        }
    }
    Ok(parser.program)
}

// A group or async call can become formal parameters when followed by =>.
// Keep offsets in this function only, so nested function bodies are excluded.
#[derive(Default)]
struct Cover {
    suspend: Option<usize>,
    await_name: Option<usize>,
}

#[derive(Default)]
struct Parameters {
    names: Vec<String>,
    patterns: Vec<(usize, Id)>,
    defaults: Vec<(usize, Id)>,
    rest: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum SuperAccess { None, Property, Constructor }

struct PropertyName {
    id: Id,
    computed: bool,
    ident: Option<String>,
}

#[derive(Default)]
struct PrivateScope {
    declarations: BTreeMap<String, (bool, Method)>,
    references: BTreeMap<String, usize>,
}

enum Initializer {
    Field,
    StaticBlock(usize),
}

enum Form {
    Declaration(Flavor),
    Expression(Flavor),
    Arrow { params: Parameters, flavor: Flavor, accept_in: bool },
    Method(Method, Flavor),
    DerivedConstructor,
}

struct Parser<'a> {
    scanner: Scanner<'a>,
    look: Token,
    end: usize,
    goal: Goal,
    check_regexp: &'a mut RegExpCheck<'a>,
    depth: usize,
    groups_left: usize,
    program: Program,
    scope: usize,
    function_scope: usize,
    flavor: Flavor,
    super_access: SuperAccess,
    in_params: bool,
    ban_arguments: bool,
    in_static_block: bool,
    labels: Vec<(String, bool)>,
    cover: Cover,
    ordinary_block_functions: BTreeSet<(usize, String)>,
    duplicate_proto: Vec<Id>,
    private: Vec<PrivateScope>,
    new_target: bool,
    cover_defaults: BTreeSet<usize>,
    computed_keys: BTreeSet<usize>,
    trailing_spreads: BTreeSet<usize>,
    loops: usize,
    switches: usize,
    vars: Vec<(usize, usize, String, usize)>,
}

impl Parser<'_> {
    fn error(&self, kind: ErrorKind) -> Error {
        Error { offset: self.look.start, kind }
    }

    fn invalid(&self) -> Error {
        self.error(ErrorKind::Syntax("Unexpected token"))
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth == 0 {
            return Err(self.error(ErrorKind::Limit));
        }
        self.depth -= 1;
        let result = f(self);
        self.depth += 1;
        result
    }

    fn bump(&mut self) -> Result<Token> {
        if self.program.strict && matches!(self.look.value, Value::LegacyString(_)) {
            return Err(self.invalid());
        }
        let next = self.scanner.next()?;
        self.end = self.look.end;
        Ok(std::mem::replace(&mut self.look, next))
    }

    fn eat(&mut self, symbol: Symbol) -> Result<bool> {
        if self.look.symbol() != symbol {
            return Ok(false);
        }
        self.bump()?;
        Ok(true)
    }

    fn expect(&mut self, symbol: Symbol) -> Result<()> {
        if self.eat(symbol)? { Ok(()) } else { Err(self.invalid()) }
    }

    fn semicolon(&mut self) -> Result<()> {
        if self.eat(Symbol::Semicolon)? || self.look.newline || matches!(self.look.symbol(), Symbol::RBrace | Symbol::End) {
            Ok(())
        } else {
            Err(self.invalid())
        }
    }

    fn node(&mut self, start: usize, kind: Kind) -> Result<Id> {
        let id = Id(self.program.nodes.len());
        if id.0 >= 256 * 1024 {
            return Err(self.error(ErrorKind::Limit));
        }
        self.program.nodes.push(Node {
            start, end: self.end, scope: self.scope, kind, proto_setter: false, parenthesized: false,
        });
        Ok(id)
    }

    fn scope(&mut self) -> usize {
        let parent = self.scope;
        self.scope = self.program.scopes.len();
        self.program.scopes.push(Scope { parent: Some(parent), bindings: Default::default() });
        parent
    }

    fn declare(&mut self, name: &str, binding: Binding) -> Result<()> {
        let target = if binding == Binding::Var { self.function_scope } else { self.scope };
        if target != self.scope {
            self.vars.push((self.scope, target, name.to_owned(), self.look.start));
        }
        let var_like = |b| matches!(b, Binding::Parameter | Binding::Var) ||
            (b == Binding::Function && target == self.function_scope && (target != 0 || self.goal != Goal::Module));
        let scope = &mut self.program.scopes[target];
        if let Some(&old) = scope.bindings.get(name) {
            if !var_like(old) || !var_like(binding) {
                return Err(self.error(ErrorKind::Syntax("Identifier has already been declared")));
            }
            if binding != Binding::Function {
                return Ok(());
            }
        }
        scope.bindings.insert(name.to_owned(), binding);
        Ok(())
    }

    fn check_name(&self, name: Symbol, binding: bool) -> Result<()> {
        let strict = self.program.strict;
        if matches!(name, Symbol::Break | Symbol::Case | Symbol::Catch | Symbol::Class | Symbol::Const | Symbol::Continue | Symbol::Debugger |
            Symbol::Default | Operator(Op::Delete) | Symbol::Do | Symbol::Else | Symbol::Enum | Symbol::Export | Symbol::Extends | Symbol::False | Symbol::Finally |
            Symbol::For | Symbol::Function | Symbol::If | Symbol::Import | Operator(Op::In) | Operator(Op::InstanceOf) | Symbol::New | Symbol::Null | Symbol::Return |
            Symbol::Super | Symbol::Switch | Symbol::This | Symbol::Throw | Symbol::True | Symbol::Try | Operator(Op::TypeOf) | Symbol::Var | Operator(Op::Void) | Symbol::While | Symbol::With)
            || (strict && matches!(name, Symbol::Implements | Symbol::Interface | Symbol::Let | Symbol::Package | Symbol::Private |
                Symbol::Protected | Symbol::Public | Symbol::Static | Symbol::Yield))
            || (binding && strict && matches!(name, Symbol::Eval | Symbol::Arguments))
            || ((self.goal == Goal::Module || self.flavor.is_async() || self.in_static_block) && name == Symbol::Await)
            || (self.flavor.is_generator() && name == Symbol::Yield)
        {
            return Err(self.invalid());
        }
        Ok(())
    }

    fn check_identifier_reference(&self, name: Symbol) -> Result<()> {
        if self.ban_arguments && name == Symbol::Arguments {
            return Err(self.error(ErrorKind::Syntax("'arguments' is not allowed in class field initializers or static blocks")));
        }
        self.check_name(name, false)
    }

    fn name(&mut self) -> Result<String> {
        self.checked_identifier(true)
    }

    fn checked_identifier(&mut self, binding: bool) -> Result<String> {
        let Value::Word(name, _) = &self.look.value else { return Err(self.invalid()) };
        self.check_name(Symbol::word(name), binding)?;
        let Value::Word(name, _) = self.bump()?.value else { return Err(self.invalid()) };
        Ok(name)
    }

    fn body(&mut self, until: Symbol, simple_parameters: bool) -> Result<Vec<Id>> {
        let mut directives = true;
        let mut legacy = false;
        let mut body = Vec::new();
        while self.look.symbol() != until {
            directives &= matches!(self.look.value, Value::String(_) | Value::LegacyString(_));
            legacy |= matches!(self.look.value, Value::LegacyString(_));
            let end = self.look.end;
            let strict = directives && self.scanner.source[self.look.start + 1..end - 1]
                .iter().copied().eq("use strict".encode_utf16());
            let id = self.statement_list_item()?;
            if directives {
                directives = matches!(self.program.node(id).kind, Kind::Expression(e) if self.program.node(e).end == end);
                if strict && directives {
                    if legacy {
                        return Err(self.invalid());
                    }
                    if !simple_parameters {
                        return Err(self.error(ErrorKind::Syntax("Illegal 'use strict' directive in function with non-simple parameter list")));
                    }
                    self.program.strict = true;
                }
            }
            body.push(id);
        }
        Ok(body)
    }

    fn block(&mut self, catch: Option<&str>) -> Result<Id> {
        let start = self.look.start;
        self.expect(Symbol::LBrace)?;
        let parent = self.scope();
        if let Some(param) = catch {
            self.declare(param, Binding::Catch)?;
        }
        self.finish_block(start, parent)
    }

    fn finish_block(&mut self, start: usize, parent: usize) -> Result<Id> {
        let mut body = Vec::new();
        while !self.eat(Symbol::RBrace)? {
            body.push(self.statement_list_item()?);
        }
        let id = self.node(start, Kind::Block(body))?;
        self.scope = parent;
        Ok(id)
    }

    fn await_allowed(&self) -> bool {
        self.flavor.is_async() || (self.goal == Goal::Module && self.function_scope == 0)
    }

    fn resource_head(&mut self, in_loop: bool) -> Result<bool> {
        let asynchronous = self.look.symbol() == Symbol::Await;
        let name = match self.look.symbol() {
            Symbol::Using => self.peek_next()?,
            Symbol::Await if self.await_allowed() => {
                let using = self.peek_next()?;
                if using.newline || using.symbol() != Symbol::Using {
                    return Ok(false);
                }
                self.peek_at(using.end)?
            }
            _ => return Ok(false),
        };
        if name.newline || !matches!(name.value, Value::Word(..)) ||
            matches!(name.symbol(), Operator(Op::In | Op::InstanceOf)) {
            return Ok(false);
        }
        // In 'for (using of xs)', using is the assignment target. A classic
        // for initializer can still declare a binding named of.
        if in_loop && !asynchronous && name.symbol() == Symbol::Of {
            return Ok(self.peek_at(name.end)?.symbol() == Operator(Op::Assign));
        }
        Ok(true)
    }

    // Resource declarations may appear in modules, blocks and function bodies,
    // but not directly in a switch clause or at the top level of a script.
    fn statement_list_item(&mut self) -> Result<Id> {
        if (self.scope != 0 || self.goal == Goal::Module) && self.resource_head(false)? {
            return self.nested(|p| {
                let start = p.look.start;
                let declaration = p.declaration(false)?;
                p.semicolon()?;
                p.node(start, declaration)
            });
        }
        self.statement(true)
    }

    fn statement(&mut self, list: bool) -> Result<Id> {
        self.nested(|p| p.statement_inner(list))
    }

    fn let_declaration(next: &Token) -> bool {
        matches!(next.symbol(), Symbol::LBrace | Symbol::LBracket) ||
            (matches!(next.value, Value::Word(..)) && !matches!(next.symbol(), Operator(Op::In | Op::InstanceOf)))
    }

    fn statement_inner(&mut self, list: bool) -> Result<Id> {
        let start = self.look.start;
        if self.async_function()? {
            if !list {
                return Err(self.invalid());
            }
            return self.function(true);
        }
        if matches!(self.look.value, Value::Word(..)) && self.peek_next()?.symbol() == Symbol::Colon {
            return self.labelled(list);
        }
        if self.look.symbol() == Symbol::Let {
            let next = self.peek_next()?;
            if !list && next.symbol() == Symbol::LBracket {
                return Err(self.invalid());
            }
            if !list || !Self::let_declaration(&next) {
                let expr = self.expression(1, true)?;
                self.semicolon()?;
                return self.node(start, Kind::Expression(expr));
            }
        }
        if self.goal == Goal::Module && self.scope == 0 && (self.look.symbol() == Symbol::Export ||
            (self.look.symbol() == Symbol::Import && !matches!(self.peek_next()?.symbol(), Symbol::LParen | Symbol::Dot))) {
            return Err(self.error(ErrorKind::Unsupported("module declaration")));
        }
        let kind = match self.look.symbol() {
            Symbol::LBrace => return self.block(None),
            Symbol::Semicolon => { self.bump()?; Kind::Empty }
            Symbol::Function if list => return self.function(true),
            Symbol::Function | Symbol::Const if !list => return Err(self.invalid()),
            Symbol::Var | Symbol::Let | Symbol::Const => {
                let declaration = self.declaration(false)?;
                self.semicolon()?;
                declaration
            }
            Symbol::Return => {
                if self.function_scope == 0 || self.in_static_block {
                    return Err(self.error(ErrorKind::Syntax("Illegal return statement")));
                }
                self.bump()?;
                let value = if self.look.newline || matches!(self.look.symbol(), Symbol::Semicolon | Symbol::RBrace | Symbol::End) {
                    None
                } else { Some(self.expr(1)?) };
                self.semicolon()?;
                Kind::Return(value)
            }
            Symbol::Throw => {
                self.bump()?;
                if self.look.newline {
                    return Err(self.error(ErrorKind::Syntax("Illegal newline after throw")));
                }
                let value = self.expr(1)?;
                self.semicolon()?;
                Kind::Throw(value)
            }
            Symbol::Try => {
                self.bump()?;
                let body = self.block(None)?;
                let catch = if self.eat(Symbol::Catch)? {
                    Some(self.catch_handler()?)
                } else { None };
                let finally = if self.eat(Symbol::Finally)? { Some(self.block(None)?) } else { None };
                if catch.is_none() && finally.is_none() {
                    return Err(self.invalid());
                }
                Kind::Try { body, catch, finally }
            }
            Symbol::If => {
                self.bump()?;
                let test = self.condition()?;
                let then = self.if_branch()?;
                let otherwise = if self.eat(Symbol::Else)? { Some(self.if_branch()?) } else { None };
                Kind::If { test, then, otherwise }
            }
            Symbol::Switch => return self.switch(),
            Symbol::For => return self.for_loop(),
            Symbol::While => {
                self.bump()?;
                Kind::While(self.condition()?, self.loop_body()?)
            }
            Symbol::Do => {
                self.bump()?;
                let body = self.loop_body()?;
                self.expect(Symbol::While)?;
                let test = self.condition()?;
                self.eat(Symbol::Semicolon)?;
                Kind::DoWhile(body, test)
            }
            Symbol::Break | Symbol::Continue => {
                let exit = self.look.symbol() == Symbol::Break;
                self.bump()?;
                if !self.look.newline && matches!(self.look.value, Value::Word(..)) {
                    let label = self.checked_identifier(false)?;
                    if !self.labels.iter().any(|(name, iteration)| name == &label && (exit || *iteration)) {
                        return Err(self.invalid());
                    }
                    self.semicolon()?;
                    return self.node(start, if exit { Kind::BreakLabel(label) } else { Kind::ContinueLabel(label) });
                }
                if self.loops == 0 && !(exit && self.switches > 0) {
                    return Err(self.invalid());
                }
                self.semicolon()?;
                if exit { Kind::Break } else { Kind::Continue }
            }
            Symbol::Class if list => return self.class(true),
            Symbol::Class => return Err(self.invalid()),
            Symbol::Debugger => {
                self.bump()?;
                self.semicolon()?;
                Kind::Debugger
            }
            Symbol::With if !self.program.strict => {
                self.bump()?;
                Kind::With(self.condition()?, self.statement(false)?)
            }
            _ => {
                // The statement already owns the recursive production.
                let expr = self.expression(1, true)?;
                self.semicolon()?;
                Kind::Expression(expr)
            }
        };
        self.node(start, kind)
    }

    fn catch_handler(&mut self) -> Result<(Option<String>, Id)> {
        if !self.eat(Symbol::LParen)? {
            return Ok((None, self.block(None)?));
        }
        if !matches!(self.look.symbol(), Symbol::LBracket | Symbol::LBrace) {
            let name = self.name()?;
            self.expect(Symbol::RParen)?;
            let block = self.block(Some(&name))?;
            return Ok((Some(name), block));
        }
        let parent = self.scope();
        let start = self.look.start;
        let pattern = self.pattern(Binding::Catch)?;
        self.expect(Symbol::RParen)?;
        let block = self.block(None)?;
        let inner = &self.program.scopes[self.program.node(block).scope].bindings;
        if self.program.scopes[self.scope].bindings.keys().any(|s| inner.contains_key(s)) {
            return Err(self.invalid());
        }
        let handler = self.node(start, Kind::CatchPattern(pattern, block))?;
        self.scope = parent;
        Ok((None, handler))
    }

    fn if_branch(&mut self) -> Result<Id> {
        if self.program.strict || self.look.symbol() != Symbol::Function {
            return self.statement(false);
        }
        if self.peek_next()?.symbol() == Operator(Op::Mul) {
            return Err(self.invalid());
        }
        let parent = self.scope();
        let start = self.look.start;
        let function = self.nested(|p| p.function(true))?;
        let block = self.node(start, Kind::Block(vec![function]))?;
        self.scope = parent;
        Ok(block)
    }

    fn labelled(&mut self, list: bool) -> Result<Id> {
        let base = self.labels.len();
        let mut starts = Vec::new();
        while matches!(self.look.value, Value::Word(..)) && self.peek_next()?.symbol() == Symbol::Colon {
            if self.labels.len() >= 256 {
                return Err(self.error(ErrorKind::Limit));
            }
            starts.push(self.look.start);
            let name = self.checked_identifier(false)?;
            if self.labels.iter().any(|(other, _)| other == &name) {
                return Err(self.invalid());
            }
            self.labels.push((name, false));
            self.expect(Symbol::Colon)?;
        }
        if matches!(self.look.symbol(), Symbol::For | Symbol::While | Symbol::Do) {
            for (_, iteration) in &mut self.labels[base..] {
                *iteration = true;
            }
        }
        let mut body = if list && !self.program.strict && self.look.symbol() == Symbol::Function && self.peek_next()?.symbol() != Operator(Op::Mul) {
            self.nested(|p| p.function(true))?
        } else {
            self.statement(false)?
        };
        for start in starts.into_iter().rev() {
            let (name, _) = self.labels.pop().ok_or_else(|| self.invalid())?;
            body = self.node(start, Kind::Label(name, body))?;
        }
        Ok(body)
    }

    fn declaration(&mut self, in_loop: bool) -> Result<Kind> {
        let keyword = self.bump()?.symbol();
        let resource = matches!(keyword, Symbol::Using | Symbol::Await);
        let binding = match keyword {
            Symbol::Let => Binding::Let,
            Symbol::Const | Symbol::Using => Binding::Const,
            Symbol::Await => {
                self.expect(Symbol::Using)?;
                Binding::Const
            }
            Symbol::Var => Binding::Var,
            _ => return Err(self.invalid()),
        };
        let mut entries = Vec::new();
        let mut patterns = Vec::new();
        loop {
            let target = if !resource && matches!(self.look.symbol(), Symbol::LBrace | Symbol::LBracket) {
                BindingTarget::Pattern(self.pattern(binding)?)
            } else {
                let name = self.name()?;
                self.declare_variable(&name, binding)?;
                BindingTarget::Name(name)
            };
            let init = if self.eat(Operator(Op::Assign))? {
                Some(self.nested(|p| p.expression(2, !in_loop))?)
            } else if (binding == Binding::Const || matches!(target, BindingTarget::Pattern(_))) &&
                !(in_loop && matches!(self.look.symbol(), Symbol::Of | Operator(Op::In))) {
                return Err(self.error(ErrorKind::Syntax("Missing initializer in declaration")));
            } else { None };
            match target {
                BindingTarget::Name(name) if patterns.is_empty() => entries.push((name, init)),
                target => {
                    patterns.extend(entries.drain(..).map(|(n, i)| (BindingTarget::Name(n), i)));
                    patterns.push((target, init));
                }
            }
            if !self.eat(Operator(Op::Comma))? {
                break;
            }
        }
        if resource {
            Ok(Kind::ResourceDeclaration { asynchronous: keyword == Symbol::Await, bindings: entries })
        } else if patterns.is_empty() {
            Ok(Kind::Declaration(binding, entries))
        } else {
            Ok(Kind::PatternDeclaration(binding, patterns))
        }
    }

    fn declare_variable(&mut self, name: &str, binding: Binding) -> Result<()> {
        if Symbol::word(name) == Symbol::Let && matches!(binding, Binding::Let | Binding::Const) {
            return Err(self.invalid());
        }
        if binding == Binding::Parameter && self.program.scopes[self.scope].bindings.contains_key(name) {
            return Err(self.invalid());
        }
        self.check_name(Symbol::word(name), true)?;
        self.declare(name, binding)
    }

    fn pattern(&mut self, binding: Binding) -> Result<Id> {
        self.nested(|p| p.pattern_inner(binding))
    }

    fn binding_default(&mut self, target: Id) -> Result<Id> {
        if !self.eat(Operator(Op::Assign))? {
            return Ok(target);
        }
        let value = self.expr(2)?;
        self.node(self.program.node(target).start, Kind::BindingDefault { target, value })
    }

    fn pattern_inner(&mut self, binding: Binding) -> Result<Id> {
        let start = self.look.start;
        let mut rest = None;
        let kind = if self.eat(Symbol::LBrace)? {
            let mut properties = Vec::new();
            while !self.eat(Symbol::RBrace)? {
                if self.eat(Symbol::Spread)? {
                    if !matches!(self.look.value, Value::Word(..)) {
                        return Err(self.invalid());
                    }
                    rest = Some(self.pattern(binding)?);
                    self.expect(Symbol::RBrace)?;
                    break;
                }
                let at = self.look.start;
                let PropertyName { id: key, computed, ident } = self.property_name()?;
                let target = if self.eat(Symbol::Colon)? {
                    self.pattern(binding)?
                } else {
                    let name = ident.ok_or_else(|| self.invalid())?;
                    self.declare_variable(&name, binding)?;
                    self.node(at, Kind::Identifier(name))?
                };
                let target = self.binding_default(target)?;
                properties.push(BindingProperty { key, computed, target });
                if !self.eat(Operator(Op::Comma))? {
                    self.expect(Symbol::RBrace)?;
                    break;
                }
            }
            Kind::ObjectPattern { properties, rest }
        } else if self.eat(Symbol::LBracket)? {
            let mut elements = Vec::new();
            while !self.eat(Symbol::RBracket)? {
                if self.eat(Operator(Op::Comma))? {
                    elements.push(None);
                    continue;
                }
                if self.eat(Symbol::Spread)? {
                    rest = Some(self.pattern(binding)?);
                    self.expect(Symbol::RBracket)?;
                    break;
                }
                let target = self.pattern(binding)?;
                elements.push(Some(self.binding_default(target)?));
                if !self.eat(Operator(Op::Comma))? {
                    self.expect(Symbol::RBracket)?;
                    break;
                }
            }
            Kind::ArrayPattern { elements, rest }
        } else {
            let name = self.name()?;
            self.declare_variable(&name, binding)?;
            Kind::Identifier(name)
        };
        self.node(start, kind)
    }

    fn condition(&mut self) -> Result<Id> {
        self.expect(Symbol::LParen)?;
        let test = self.expr(1)?;
        self.expect(Symbol::RParen)?;
        Ok(test)
    }

    fn loop_body(&mut self) -> Result<Id> {
        self.loops += 1;
        let body = self.statement(false)?;
        self.loops -= 1;
        Ok(body)
    }

    fn for_loop(&mut self) -> Result<Id> {
        let start = self.bump()?.start;
        let asynchronous = self.eat(Symbol::Await)?;
        if asynchronous && !self.await_allowed() {
            return Err(self.invalid());
        }
        self.expect(Symbol::LParen)?;
        let parent = self.scope();
        let starts_with_async = self.look.symbol() == Symbol::Async;
        let init = match self.look.symbol() {
            Symbol::Semicolon => None,
            Symbol::Let if !Self::let_declaration(&self.peek_next()?) => {
                Some(self.nested(|p| p.expression(1, false))?)
            }
            keyword if matches!(keyword, Symbol::Var | Symbol::Let | Symbol::Const) || self.resource_head(true)? => {
                let at = self.look.start;
                let decl = self.declaration(true)?;
                Some(self.node(at, decl)?)
            }
            _ => Some(self.nested(|p| p.expression(1, false))?),
        };
        if let Some(init) = init && matches!(self.look.symbol(), Symbol::Of | Operator(Op::In)) {
            let of = self.bump()?.symbol() == Symbol::Of;
            if asynchronous && !of {
                return Err(self.invalid());
            }
            if of && !asynchronous && starts_with_async && matches!(self.program.node(init).kind, Kind::Identifier(_)) {
                return Err(self.invalid());
            }
            match &self.program.node(init).kind {
                Kind::Declaration(Binding::Var, names) if !of && !self.program.strict && names.len() == 1 => {}
                Kind::Declaration(_, names) if matches!(names.as_slice(), [(_, None)]) => {}
                Kind::PatternDeclaration(_, names) if matches!(names.as_slice(), [(_, None)]) => {}
                Kind::ResourceDeclaration { bindings, .. } if of && matches!(bindings.as_slice(), [(_, None)]) => {}
                Kind::Declaration(..) | Kind::PatternDeclaration(..) | Kind::ResourceDeclaration { .. } => return Err(self.invalid()),
                _ => self.assignment_target(init)?,
            }
            let value = self.expr(if of { 2 } else { 1 })?;
            self.expect(Symbol::RParen)?;
            let body = self.loop_body()?;
            let kind = if asynchronous {
                Kind::ForAwaitOf { init, value, body }
            } else if of {
                Kind::ForOf { init, value, body }
            } else {
                Kind::ForIn { init, value, body }
            };
            let id = self.node(start, kind)?;
            self.scope = parent;
            return Ok(id);
        }
        if asynchronous {
            return Err(self.invalid());
        }
        self.expect(Symbol::Semicolon)?;
        let test = if self.look.symbol() == Symbol::Semicolon { None } else { Some(self.expr(1)?) };
        self.expect(Symbol::Semicolon)?;
        let update = if self.look.symbol() == Symbol::RParen { None } else { Some(self.expr(1)?) };
        self.expect(Symbol::RParen)?;
        let body = self.loop_body()?;
        let id = self.node(start, Kind::For { init, test, update, body })?;
        self.scope = parent;
        Ok(id)
    }

    fn switch(&mut self) -> Result<Id> {
        let start = self.bump()?.start;
        let value = self.condition()?;
        self.expect(Symbol::LBrace)?;
        let parent = self.scope();
        self.switches += 1;
        let mut cases = Vec::new();
        let mut default = false;
        while !self.eat(Symbol::RBrace)? {
            let test = if self.eat(Symbol::Case)? {
                Some(self.expr(1)?)
            } else if !default && self.eat(Symbol::Default)? {
                default = true;
                None
            } else {
                return Err(self.invalid());
            };
            self.expect(Symbol::Colon)?;
            let mut body = Vec::new();
            while !matches!(self.look.symbol(), Symbol::Case | Symbol::Default | Symbol::RBrace) {
                body.push(self.statement(true)?);
            }
            cases.push(Case { test, body });
        }
        self.switches -= 1;
        let id = self.node(start, Kind::Switch(value, cases))?;
        self.scope = parent;
        Ok(id)
    }

    fn async_function(&mut self) -> Result<bool> {
        if self.look.symbol() != Symbol::Async {
            return Ok(false);
        }
        let next = self.peek_next()?;
        Ok(!next.newline && next.symbol() == Symbol::Function)
    }

    fn peek_next(&mut self) -> Result<Token> {
        self.peek_at(self.scanner.pos)
    }

    fn peek_at(&mut self, start: usize) -> Result<Token> {
        let pos = self.scanner.pos;
        self.scanner.pos = start;
        let next = self.scanner.next();
        self.scanner.pos = pos;
        next
    }

    fn function(&mut self, declaration: bool) -> Result<Id> {
        let start = self.look.start;
        let asynchronous = self.eat(Symbol::Async)?;
        self.expect(Symbol::Function)?;
        let flavor = match (asynchronous, self.eat(Operator(Op::Mul))?) {
            (true, true) => Flavor::AsyncGenerator,
            (true, false) => Flavor::Async,
            (false, true) => Flavor::Generator,
            (false, false) => Flavor::Normal,
        };
        let name = if declaration || self.look.symbol() != Symbol::LParen {
            let enclosing = (self.flavor, self.in_static_block);
            if !declaration {
                self.flavor = flavor;
                self.in_static_block = false;
            }
            let name = self.name()?;
            (self.flavor, self.in_static_block) = enclosing;
            if declaration {
                let annex_b = self.scope != self.function_scope && !self.program.strict && flavor == Flavor::Normal;
                if !annex_b || self.ordinary_block_functions.insert((self.scope, name.clone())) {
                    self.declare(&name, Binding::Function)?;
                }
            }
            Some(name)
        } else { None };
        let form = if declaration { Form::Declaration(flavor) } else { Form::Expression(flavor) };
        self.function_body(start, name, form)
    }

    fn params(&mut self) -> Result<Parameters> {
        self.expect(Symbol::LParen)?;
        let mut params = Parameters::default();
        while !self.eat(Symbol::RParen)? {
            params.rest = self.eat(Symbol::Spread)?;
            let position = params.names.len() + params.patterns.len();
            if matches!(self.look.symbol(), Symbol::LBracket | Symbol::LBrace) {
                params.patterns.push((position, self.pattern(Binding::Parameter)?));
            } else {
                params.names.push(self.name()?);
            }
            if !params.rest && self.eat(Operator(Op::Assign))? {
                params.defaults.push((position, self.expr(2)?));
            }
            if params.rest || !self.eat(Operator(Op::Comma))? {
                self.expect(Symbol::RParen)?;
                break;
            }
        }
        Ok(params)
    }

    fn function_body(
        &mut self,
        start: usize,
        name: Option<String>,
        form: Form,
    ) -> Result<Id> {
        let declaration = matches!(form, Form::Declaration(_));
        let arrow = matches!(form, Form::Arrow { .. });
        let (flavor, method, access) = match &form {
            Form::Declaration(f) | Form::Expression(f) => (*f, None, SuperAccess::None),
            Form::Method(m, f) => (*f, Some(*m), SuperAccess::Property),
            Form::DerivedConstructor => (Flavor::Normal, Some(Method::Ordinary), SuperAccess::Constructor),
            Form::Arrow { flavor, .. } => (*flavor, None, self.super_access),
        };
        let outer_context = (self.super_access, self.in_params, self.new_target, self.ban_arguments);
        let in_static_block = std::mem::take(&mut self.in_static_block);
        self.ban_arguments &= arrow;
        self.new_target |= !arrow;
        let labels = std::mem::take(&mut self.labels);
        let cover = std::mem::take(&mut self.cover);
        self.super_access = access;
        let saved = (self.program.strict, self.function_scope, self.loops, self.switches, self.flavor);
        self.flavor = flavor;
        let parent = self.scope();
        self.function_scope = self.scope;
        self.loops = 0;
        self.switches = 0;
        self.in_params = true;
        let (params, accept_in) = match form {
            Form::Arrow { params, accept_in, .. } => {
                for &(_, pattern) in &params.patterns {
                    self.arrow_bindings(pattern)?;
                }
                (params, accept_in)
            }
            _ => (self.params()?, true),
        };
        let Parameters { names: params, defaults, rest, patterns } = params;
        self.in_params = false;
        let simple = defaults.is_empty() && !rest && patterns.is_empty();
        let count = patterns.len() + params.len();
        if (method == Some(Method::Get) && count != 0) ||
            (method == Some(Method::Set) && (count != 1 || rest)) {
            return Err(self.invalid());
        }
        for param in &params {
            if !patterns.is_empty() && self.program.scopes[self.scope].bindings.contains_key(param) {
                return Err(self.invalid());
            }
            self.declare(param, Binding::Parameter)?;
        }
        let body = if arrow && self.look.symbol() != Symbol::LBrace {
            let at = self.look.start;
            // A concise body inherits the surrounding AssignmentExpression's In parameter.
            let value = self.nested(|p| p.expression(2, accept_in))?;
            vec![self.node(at, Kind::Return(Some(value)))?]
        } else {
            self.expect(Symbol::LBrace)?;
            let list = self.body(Symbol::RBrace, simple)?;
            self.expect(Symbol::RBrace)?;
            list
        };
        let strict = self.program.strict;
        if let Some(name) = &name {
            if declaration {
                self.flavor = saved.4;
            }
            self.check_name(Symbol::word(name), true)?;
            self.flavor = flavor;
        }
        let mut seen = BTreeSet::new();
        for param in &params {
            self.check_name(Symbol::word(param), true)?;
            if (!simple || strict || arrow || method.is_some()) && !seen.insert(param) {
                return Err(self.error(ErrorKind::Syntax("Duplicate parameter name not allowed in this context")));
            }
        }
        let scope = self.scope;
        (self.program.strict, self.function_scope, self.loops, self.switches, self.flavor) = saved;
        (self.super_access, self.in_params, self.new_target, self.ban_arguments) = outer_context;
        self.in_static_block = in_static_block;
        self.labels = labels;
        self.cover = cover;
        self.scope = parent;
        self.node(start, Kind::Function(Function { name, params, patterns, defaults, rest, body, strict, scope, declaration, arrow, method, flavor }))
    }

    fn expr(&mut self, min: u8) -> Result<Id> {
        self.nested(|p| p.expression(min, true))
    }

    fn reference(&self, id: Id) -> Result<()> {
        match &self.program.node(id).kind {
            Kind::Identifier(name) => self.check_name(Symbol::word(name), true),
            Kind::Member(..) => Ok(()),
            Kind::Call(..) if !self.program.strict => Ok(()),
            _ => Err(self.error(ErrorKind::Syntax("Invalid left-hand side in assignment"))),
        }
    }

    fn assignment_element(&mut self, id: Id) -> Result<()> {
        if let Kind::Assign(Op::Assign, target, value) = self.program.node(id).kind {
            self.cover_defaults.remove(&self.program.node(id).start);
            self.program.nodes[id.0].kind = Kind::BindingDefault { target, value };
            return Ok(());
        }
        self.assignment_target(id)
    }

    fn assignment_target(&mut self, id: Id) -> Result<()> {
        if !matches!(self.program.node(id).kind, Kind::Array(_) | Kind::Object(_) | Kind::ObjectWithSpread(_)) {
            return self.reference(id);
        }
        if self.program.node(id).is_parenthesized() {
            return Err(self.invalid());
        }
        self.nested(|p| p.assignment_pattern(id))
    }

    fn assignment_pattern(&mut self, id: Id) -> Result<()> {
        let node = &mut self.program.nodes[id.0];
        let original = std::mem::replace(&mut node.kind, Kind::Empty);
        let mut rest = None;
        let entries = match original {
            Kind::Array(mut elements) => {
                if let Some(&Some(last)) = elements.last() && let Kind::Spread(target) = self.program.node(last).kind {
                    if self.trailing_spreads.contains(&last.0) {
                        return Err(self.invalid());
                    }
                    self.assignment_target(target)?;
                    rest = Some(target);
                    elements.pop();
                }
                for &element in elements.iter().flatten() {
                    self.assignment_element(element)?;
                }
                self.program.nodes[id.0].kind = Kind::ArrayPattern { elements, rest };
                return Ok(());
            }
            Kind::Object(entries) => entries,
            Kind::ObjectWithSpread(mut props) => {
                if let Some(ObjectProperty::Spread(target)) = props.last() {
                    if self.trailing_spreads.contains(&target.0) {
                        return Err(self.invalid());
                    }
                    self.reference(*target)?;
                    rest = Some(*target);
                    props.pop();
                }
                props.into_iter().map(|prop| match prop {
                    ObjectProperty::Pair(k, v) => Ok((k, v)),
                    ObjectProperty::Spread(_) => Err(self.invalid()),
                }).collect::<Result<Vec<_>>>()?
            }
            _ => return Err(self.invalid()),
        };
        let mut properties = Vec::new();
        for (key, target) in entries {
            self.assignment_element(target)?;
            self.program.nodes[key.0].proto_setter = false;
            properties.push(BindingProperty { key, target, computed: self.computed_keys.contains(&key.0) });
        }
        self.program.nodes[id.0].kind = Kind::ObjectPattern { properties, rest };
        Ok(())
    }

    fn precedence(&self, symbol: Symbol, min: u8) -> Result<Option<u8>> {
        use Op::*;

        let precedence = match symbol {
            Symbol::Operator(op) => match op {
                Comma => 1,
                Assign | AddAssign | SubAssign | MulAssign | DivAssign | RemAssign | PowAssign |
                    BitAndAssign | BitOrAssign | BitXorAssign | ShlAssign | ShrAssign |
                    UShrAssign | AndAssign | OrAssign | NullishAssign => 2,
                Or | Nullish => 4,
                And => 5,
                BitOr => 6,
                BitXor => 7,
                BitAnd => 8,
                Eq | Ne | StrictEq | StrictNe => 9,
                Lt | Gt | Le | Ge | In | InstanceOf => 10,
                Shl | Shr | UShr => 11,
                Add | Sub => 12,
                Mul | Div | Rem => 13,
                Pow => 15,
                Increment | Decrement if !self.look.newline => 17,
                Increment | Decrement | Not | BitNot | TypeOf | Void | Delete => return Ok(None),
            },
            Symbol::Question => 3,
            Symbol::LParen => 18,
            Symbol::LBracket | Symbol::Dot => 19,
            Symbol::Optional if min < 19 => 18,
            Symbol::Optional => return Err(self.invalid()),
            _ => return Ok(None),
        };
        Ok(Some(precedence))
    }


    fn member_key(&mut self) -> Result<Id> {
        let at = self.look.start;
        let key = match self.bump()?.value {
            Value::Word(name, _) => Kind::String(name.encode_utf16().collect()),
            Value::Private(name) => {
                let Some(scope) = self.private.last_mut() else { return Err(self.invalid()) };
                scope.references.entry(name.clone()).or_insert(at);
                Kind::PrivateName(name)
            }
            _ => return Err(self.invalid()),
        };
        self.node(at, key)
    }

    fn expression(&mut self, min: u8, accept_in: bool) -> Result<Id> {
        // Consecutive opening parentheses suspend only the outer expression
        // tails. Parse the first operand once, then resume each tail in turn.
        let mut groups = Vec::new();
        while self.look.symbol() == Symbol::LParen {
            if self.groups_left == 0 {
                return Err(self.error(ErrorKind::Limit));
            }
            self.groups_left -= 1;
            groups.push(self.bump()?.start);
        }
        if groups.is_empty() {
            return self.operand_and_tail(min, accept_in);
        }
        let mut first = if matches!(self.look.symbol(), Symbol::RParen | Symbol::Spread) {
            None
        } else {
            Some(self.operand_and_tail(2, true)?)
        };
        while let Some(start) = groups.pop() {
            let outer = groups.is_empty();
            let prec = if outer { min } else { 2 };
            let group_in = !outer || accept_in;
            let grouped = self.finish_group(start, prec, group_in, first)?;
            first = Some(self.expression_tail(start, prec, group_in, false, grouped)?);
        }
        first.ok_or_else(|| self.invalid())
    }

    fn operand_and_tail(&mut self, min: u8, accept_in: bool) -> Result<Id> {
        let start = self.look.start;
        let async_head = self.look.symbol() == Symbol::Async;
        let lhs = if matches!(self.look.value, Value::Private(_)) {
            if min > 10 || !accept_in {
                return Err(self.invalid());
            }
            let key = self.member_key()?;
            self.expect(Operator(Op::In))?;
            let object = self.nested(|p| p.expression(11, accept_in))?;
            self.node(start, Kind::Binary(Op::In, key, object))?
        } else {
            self.primary(min, accept_in)?
        };
        self.expression_tail(start, min, accept_in, async_head, lhs)
    }

    fn expression_tail(&mut self, start: usize, min: u8, accept_in: bool, async_head: bool, mut lhs: Id) -> Result<Id> {
        let mut nullish = None;
        let mut chain = false;
        loop {
            if matches!(self.program.node(lhs).kind, Kind::Yield { .. }) &&
                !self.program.node(lhs).is_parenthesized() && self.look.symbol() != Operator(Op::Comma) {
                break;
            }
            if chain && !matches!(self.look.symbol(), Symbol::Dot | Symbol::LBracket | Symbol::LParen | Symbol::Optional) {
                if matches!(self.look.value, Value::Template(..)) {
                    return Err(self.invalid());
                }
                lhs = self.node(start, Kind::Chain(lhs))?;
                chain = false;
            }
            if matches!(self.look.value, Value::Template(..)) {
                lhs = self.template(start, Some(lhs))?;
                continue;
            }
            let symbol = self.look.symbol();
            let Some(prec) = self.precedence(symbol, min)? else { break };
            if prec < min || (symbol == Operator(Op::In) && !accept_in) {
                break;
            }
            if symbol == Operator(Op::Pow) && !self.program.node(lhs).is_parenthesized() && matches!(self.program.node(lhs).kind, Kind::Unary(..) | Kind::Await(_)) {
                return Err(self.invalid());
            }
            if prec <= 3 {
                nullish = None;
            } else if prec <= 5 && nullish.replace(symbol == Operator(Op::Nullish)).is_some_and(|prev| prev != (symbol == Operator(Op::Nullish))) {
                return Err(self.invalid());
            }
            let token = self.bump()?;
            let kind = match symbol {
                Symbol::Dot => {
                    if matches!(self.look.value, Value::Private(_)) && matches!(self.program.node(lhs).kind, Kind::Super) {
                        return Err(self.invalid());
                    }
                    Kind::Member(lhs, self.member_key()?)
                }
                Symbol::Optional => {
                    chain = true;
                    if self.eat(Symbol::LParen)? {
                        Kind::OptionalCall(lhs, self.arguments()?)
                    } else if self.eat(Symbol::LBracket)? {
                        let key = self.expr(1)?;
                        self.expect(Symbol::RBracket)?;
                        Kind::OptionalMember(lhs, key)
                    } else {
                        Kind::OptionalMember(lhs, self.member_key()?)
                    }
                }
                Symbol::LBracket => {
                    let key = self.expr(1)?;
                    self.expect(Symbol::RBracket)?;
                    Kind::Member(lhs, key)
                }
                Symbol::LParen => {
                    let args = self.arguments()?;
                    if async_head && min <= 2 && !token.newline && !self.look.newline &&
                        !self.program.node(lhs).is_parenthesized() &&
                        matches!(self.program.node(lhs).kind, Kind::Identifier(_)) &&
                        self.eat(Symbol::Arrow)? {
                        return self.arrow(start, args, Flavor::Async, accept_in);
                    }
                    Kind::Call(lhs, args)
                }
                Operator(op @ (Op::Increment | Op::Decrement)) => {
                    self.reference(lhs)?;
                    Kind::Update { op, target: lhs, prefix: false }
                }
                Symbol::Question => {
                    let yes = self.expr(2)?;
                    self.expect(Symbol::Colon)?;
                    Kind::Conditional(lhs, yes, self.nested(|p| p.expression(2, accept_in))?)
                }
                Operator(op) if prec == 2 => {
                    if matches!(op, Op::AndAssign | Op::OrAssign | Op::NullishAssign) && matches!(self.program.node(lhs).kind, Kind::Call(..)) {
                        return Err(self.invalid());
                    }
                    if op == Op::Assign {
                        self.assignment_target(lhs)?;
                    } else {
                        self.reference(lhs)?;
                    }
                    Kind::Assign(op, lhs, self.nested(|p| p.expression(2, accept_in))?)
                }
                Operator(op) => {
                    let next = if op == Op::Pow { prec } else if op == Op::Nullish { 6 } else { prec + 1 };
                    Kind::Binary(op, lhs, self.nested(|p| p.expression(next, accept_in))?)
                }
                _ => return Err(self.invalid()),
            };
            lhs = self.node(start, kind)?;
        }
        Ok(lhs)
    }

    fn primary(&mut self, min: u8, accept_in: bool) -> Result<Id> {
        let start = self.look.start;
        if matches!(self.look.value, Value::Template(..)) {
            return self.template(start, None);
        }
        if let Operator(op @ (Op::Not | Op::BitNot | Op::Add | Op::Sub | Op::TypeOf | Op::Void |
            Op::Delete | Op::Increment | Op::Decrement)) = self.look.symbol() {
            if min > 17 {
                return Err(self.invalid());
            }
            self.bump()?;
            let target = self.expr(16)?;
            if matches!(op, Op::Increment | Op::Decrement) {
                self.reference(target)?;
                return self.node(start, Kind::Update { op, target, prefix: true });
            }
            if op == Op::Delete {
                let operand = match self.program.node(target).kind {
                    Kind::Chain(inner) => inner,
                    _ => target,
                };
                match self.program.node(operand).kind {
                    Kind::Identifier(_) if self.program.strict => return Err(self.invalid()),
                    Kind::Member(_, key) | Kind::OptionalMember(_, key)
                        if matches!(self.program.node(key).kind, Kind::PrivateName(_)) => return Err(self.invalid()),
                    _ => {}
                }
            }
            return self.node(start, Kind::Unary(op, target));
        }
        if self.async_function()? {
            return self.function(false);
        }
        if min <= 2 && self.look.symbol() == Symbol::Async {
            let next = self.peek_next()?;
            if !next.newline && matches!(next.value, Value::Word(..)) {
                let after = self.peek_at(next.end)?;
                if !after.newline && after.symbol() == Symbol::Arrow {
                    self.bump()?;
                    let name = self.name()?;
                    self.expect(Symbol::Arrow)?;
                    let params = Parameters { names: vec![name], ..Parameters::default() };
                    return self.function_body(start, None, Form::Arrow { params, flavor: Flavor::Async, accept_in });
                }
            }
        }
        match self.look.symbol() {
            Symbol::Function => return self.function(false),
            Symbol::New => {
                self.bump()?;
                if self.eat(Symbol::Dot)? {
                    if !self.new_target {
                        return Err(self.invalid());
                    }
                    self.expect(Symbol::Target)?;
                    return self.node(start, Kind::NewTarget);
                }
                let ctor = self.expr(19)?;
                let args = if self.eat(Symbol::LParen)? { self.arguments()? } else { Vec::new() };
                return self.node(start, Kind::New(ctor, args));
            }
            Symbol::Import => {
                self.bump()?;
                if self.eat(Symbol::Dot)? && self.goal == Goal::Module {
                    self.expect(Symbol::Meta)?;
                    return self.node(start, Kind::ImportMeta);
                }
                // A constructor operand admits import.meta but excludes a direct ImportCall.
                if min > 18 {
                    return Err(self.invalid());
                }
                self.expect(Symbol::LParen)?;
                let args = self.arguments()?;
                if !(1..=2).contains(&args.len()) || args.iter().any(|id| matches!(self.program.node(*id).kind, Kind::Spread(_))) {
                    return Err(self.invalid());
                }
                return self.node(start, Kind::ImportCall(args));
            }
            Operator(Op::Div) | Operator(Op::DivAssign) => {
                let (pattern, flags) = self.scanner.regexp(start)?;
                (self.check_regexp)(pattern, flags).map_err(|kind| Error { offset: start, kind })?;
                let kind = Kind::RegExp(pattern.to_vec(), flags.to_vec());
                self.look.end = self.scanner.pos;
                self.bump()?;
                return self.node(start, kind);
            }
            Symbol::LBracket => return self.array(start),
            Symbol::LBrace => return self.object(start),
            Symbol::Class => return self.class(false),
            Symbol::Super => {
                self.bump()?;
                match self.look.symbol() {
                    Symbol::LParen if self.super_access == SuperAccess::Constructor && min <= 18 => {}
                    Symbol::Dot | Symbol::LBracket if self.super_access != SuperAccess::None => {}
                    _ => return Err(self.invalid()),
                }
                return self.node(start, Kind::Super);
            }
            Symbol::Await if self.await_allowed() => {
                self.cover.suspend = Some(start);
                if min > 16 || self.in_params {
                    return Err(self.invalid());
                }
                self.bump()?;
                let value = self.expr(16)?;
                return self.node(start, Kind::Await(value));
            }
            Symbol::Yield if self.flavor.is_generator() => {
                self.cover.suspend = Some(start);
                if min > 2 || self.in_params {
                    return Err(self.invalid());
                }
                self.bump()?;
                let delegate = !self.look.newline && self.eat(Operator(Op::Mul))?;
                let value = if !delegate && (self.look.newline ||
                    matches!(self.look.symbol(), Symbol::Semicolon | Symbol::RBrace | Symbol::RParen | Symbol::RBracket | Operator(Op::Comma | Op::In) | Symbol::Colon | Symbol::End)) {
                    None
                } else {
                    Some(self.nested(|p| p.expression(2, accept_in))?)
                };
                return self.node(start, Kind::Yield { value, delegate });
            }
            _ => {}
        }
        let kind = match self.bump()?.value {
            Value::Number(n) => Kind::Number(n),
            Value::BigInt(n) => Kind::BigInt(n),
            Value::String(s) | Value::LegacyString(s) => Kind::String(s),
            Value::Word(s, symbol) => match symbol {
                Symbol::This => Kind::This,
                Symbol::True => Kind::Bool(true),
                Symbol::False => Kind::Bool(false),
                Symbol::Null => Kind::Null,
                _ => {
                    self.check_identifier_reference(Symbol::word(&s))?;
                    if Symbol::word(&s) == Symbol::Await {
                        self.cover.await_name = Some(start);
                    }
                    if min <= 2 && !self.look.newline && self.eat(Symbol::Arrow)? {
                        let params = Parameters { names: vec![s], ..Parameters::default() };
                        return self.function_body(start, None, Form::Arrow { params, flavor: Flavor::Normal, accept_in });
                    }
                    Kind::Identifier(s)
                }
            },
            _ => return Err(self.invalid()),
        };
        self.node(start, kind)
    }

    fn template(&mut self, start: usize, tag: Option<Id>) -> Result<Id> {
        let mut raw = Vec::new();
        let mut cooked = Vec::new();
        let mut strings = Vec::new();
        let mut expressions = Vec::new();
        loop {
            let token = self.bump()?;
            let Value::Template(segment, more) = token.value else { return Err(self.invalid()) };
            if tag.is_some() {
                let end = token.end - if more { 2 } else { 1 };
                let mut text = Vec::new();
                let mut cr = false;
                for &unit in &self.scanner.source[token.start + 1..end] {
                    if unit != 10 || !cr {
                        text.push(if unit == 13 { 10 } else { unit });
                    }
                    cr = unit == 13;
                }
                raw.push(text);
                cooked.push(segment);
            } else {
                strings.push(segment.ok_or(Error { offset: token.start, kind: ErrorKind::Syntax("Invalid template escape") })?);
            }
            if !more {
                break;
            }
            expressions.push(self.expr(1)?);
            if self.look.symbol() != Symbol::RBrace {
                return Err(self.invalid());
            }
            self.look.value = self.scanner.template_tail()?;
            self.look.end = self.scanner.pos;
        }
        let kind = if let Some(tag) = tag {
            Kind::TaggedTemplate { tag, raw, cooked, expressions }
        } else {
            Kind::Template { strings, expressions }
        };
        self.node(start, kind)
    }

    fn element(&mut self) -> Result<Id> {
        let at = self.look.start;
        if self.eat(Symbol::Spread)? {
            let value = self.expr(2)?;
            self.node(at, Kind::Spread(value))
        } else {
            self.expr(2)
        }
    }

    fn arguments(&mut self) -> Result<Vec<Id>> {
        let mut args = Vec::new();
        while !self.eat(Symbol::RParen)? {
            let arg = self.element()?;
            if self.look.symbol() == Operator(Op::Comma) && matches!(self.program.node(arg).kind, Kind::Spread(_)) {
                self.trailing_spreads.insert(arg.0);
            }
            args.push(arg);
            if !self.eat(Operator(Op::Comma))? {
                self.expect(Symbol::RParen)?;
                break;
            }
        }
        Ok(args)
    }

    fn arrow_bindings(&mut self, pattern: Id) -> Result<()> {
        let mut pending = vec![pattern];
        let mut visited = 0usize;
        while let Some(id) = pending.pop() {
            visited += 1;
            if visited.is_multiple_of(256) {
                (self.scanner.poll)().map_err(|kind| self.error(kind))?;
            }
            let node = self.program.node(id);
            if node.is_parenthesized() {
                return Err(self.invalid());
            }
            match &node.kind {
                Kind::Identifier(name) => self.declare_variable(&name.clone(), Binding::Parameter)?,
                Kind::BindingDefault { target, .. } => pending.push(*target),
                Kind::ArrayPattern { elements, rest } => {
                    pending.extend(elements.iter().flatten());
                    pending.extend(rest);
                }
                Kind::ObjectPattern { properties, rest } => {
                    pending.extend(properties.iter().map(|p| p.target));
                    pending.extend(rest);
                }
                _ => return Err(self.invalid()),
            }
        }
        Ok(())
    }

    fn arrow(&mut self, start: usize, elements: Vec<Id>, flavor: Flavor, accept_in: bool) -> Result<Id> {
        if self.cover.suspend.is_some_and(|at| at >= start) ||
            (flavor.is_async() && self.cover.await_name.is_some_and(|at| at >= start)) {
            return Err(self.invalid());
        }
        let mut params = Parameters::default();
        for id in elements {
            if params.rest || self.program.node(id).is_parenthesized() || self.trailing_spreads.contains(&id.0) {
                return Err(self.invalid());
            }
            let position = params.names.len() + params.patterns.len();
            let target = match self.program.node(id).kind {
                Kind::Assign(Op::Assign, target, value) => {
                    params.defaults.push((position, value));
                    target
                }
                Kind::Spread(target) => {
                    params.rest = true;
                    target
                }
                _ => id,
            };
            match &self.program.node(target).kind {
                Kind::Identifier(name) if !self.program.node(target).is_parenthesized() => params.names.push(name.clone()),
                Kind::Object(_) | Kind::ObjectWithSpread(_) | Kind::Array(_) => {
                    self.assignment_target(target)?;
                    params.patterns.push((position, target));
                }
                Kind::ObjectPattern { .. } | Kind::ArrayPattern { .. } => params.patterns.push((position, target)),
                _ => return Err(self.invalid()),
            }
        }
        self.function_body(start, None, Form::Arrow { params, flavor, accept_in })
    }

    fn finish_group(&mut self, start: usize, min: u8, accept_in: bool, mut first: Option<Id>) -> Result<Id> {
        let mut elements = Vec::new();
        let mut trailing = false;
        while first.is_some() || !self.eat(Symbol::RParen)? {
            let element = match first.take() {
                Some(value) => value,
                None => self.element()?,
            };
            elements.push(element);
            trailing = self.eat(Operator(Op::Comma))?;
            if trailing && matches!(self.program.node(element).kind, Kind::Spread(_)) {
                return Err(self.invalid());
            }
            if !trailing {
                self.expect(Symbol::RParen)?;
                break;
            }
        }
        self.groups_left += 1;
        if min <= 2 && !self.look.newline && self.eat(Symbol::Arrow)? {
            return self.arrow(start, elements, Flavor::Normal, accept_in);
        }
        if trailing || elements.last().is_some_and(|&id| matches!(self.program.node(id).kind, Kind::Spread(_))) {
            return Err(self.invalid());
        }
        let mut elements = elements.into_iter();
        let mut expr = elements.next().ok_or_else(|| self.invalid())?;
        for next in elements {
            expr = self.node(start, Kind::Binary(Op::Comma, expr, next))?;
        }
        self.program.nodes[expr.0].parenthesized = true;
        Ok(expr)
    }

    fn array(&mut self, start: usize) -> Result<Id> {
        self.expect(Symbol::LBracket)?;
        let mut values = Vec::new();
        while !self.eat(Symbol::RBracket)? {
            if self.eat(Operator(Op::Comma))? {
                values.push(None);
                continue;
            }
            let element = self.element()?;
            values.push(Some(element));
            if self.look.symbol() == Operator(Op::Comma) && matches!(self.program.node(element).kind, Kind::Spread(_)) {
                self.trailing_spreads.insert(element.0);
            }
            if !self.eat(Operator(Op::Comma))? {
                self.expect(Symbol::RBracket)?;
                break;
            }
        }
        self.node(start, Kind::Array(values))
    }

    fn property_name(&mut self) -> Result<PropertyName> {
        let at = self.look.start;
        if self.eat(Symbol::LBracket)? {
            let id = self.expr(2)?;
            self.expect(Symbol::RBracket)?;
            return Ok(PropertyName { id, computed: true, ident: None });
        }
        let mut ident = None;
        let kind = match self.bump()?.value {
            Value::Word(name, _) => {
                let key = Kind::String(name.encode_utf16().collect());
                ident = Some(name);
                key
            }
            Value::String(s) | Value::LegacyString(s) => Kind::String(s),
            Value::Number(n) => Kind::Number(n),
            Value::BigInt(n) => Kind::BigInt(n),
            Value::Symbol(Symbol::Spread) => return Err(self.error(ErrorKind::Unsupported("object spread"))),
            _ => return Err(self.invalid()),
        };
        Ok(PropertyName { id: self.node(at, kind)?, computed: false, ident })
    }

    fn method_name(&mut self, class: bool) -> Result<(PropertyName, Option<Method>, Flavor)> {
        let asynchronous = if self.look.symbol() == Symbol::Async {
            let next = self.peek_next()?;
            !next.newline && (matches!(next.value, Value::Word(..) | Value::Private(_) | Value::String(_) | Value::Number(_) | Value::BigInt(_))
                || matches!(next.symbol(), Symbol::LBracket | Operator(Op::Mul)))
        } else { false };
        if asynchronous {
            self.bump()?;
        }
        let flavor = match (asynchronous, self.eat(Operator(Op::Mul))?) {
            (true, true) => Flavor::AsyncGenerator,
            (true, false) => Flavor::Async,
            (false, true) => Flavor::Generator,
            (false, false) => Flavor::Normal,
        };
        let modifier = self.look.symbol();
        let mut key = self.class_or_property_name(class)?;
        let accessor = if flavor == Flavor::Normal && !matches!(self.look.symbol(), Symbol::LParen | Symbol::Colon | Operator(Op::Comma | Op::Mul) | Symbol::RBrace | Operator(Op::Assign) | Symbol::Semicolon) {
            match modifier {
                Symbol::Get => Some(Method::Get),
                Symbol::Set => Some(Method::Set),
                _ => None,
            }
        } else { None };
        if accessor.is_some() {
            key = self.class_or_property_name(class)?;
        }
        Ok((key, accessor, flavor))
    }

    fn class_or_property_name(&mut self, class: bool) -> Result<PropertyName> {
        if class && matches!(self.look.value, Value::Private(_)) {
            let start = self.look.start;
            let Value::Private(name) = self.bump()?.value else { return Err(self.invalid()) };
            let id = self.node(start, Kind::PrivateName(name))?;
            Ok(PropertyName { id, computed: false, ident: None })
        } else {
            self.property_name()
        }
    }

    fn private_declaration(&mut self, key: Id, is_static: bool, method: Method) -> Result<()> {
        let Kind::PrivateName(name) = &self.program.node(key).kind else { return Ok(()) };
        if name == "constructor" {
            return Err(self.invalid());
        }
        let Some(scope) = self.private.last_mut() else { return Err(self.invalid()) };
        if let Some((old_static, old)) = scope.declarations.get_mut(name) {
            if *old_static != is_static || !matches!((*old, method), (Method::Get, Method::Set) | (Method::Set, Method::Get)) {
                return Err(self.invalid());
            }
            *old = Method::Ordinary;
        } else {
            scope.declarations.insert(name.clone(), (is_static, method));
        }
        Ok(())
    }


    fn class_initializer(&mut self, initializer: Initializer) -> Result<Id> {
        let saved = (self.super_access, self.new_target, self.flavor, self.function_scope);
        let context = (self.in_params, self.ban_arguments, self.in_static_block);
        let cover = std::mem::take(&mut self.cover);
        self.super_access = SuperAccess::Property;
        self.new_target = true;
        self.flavor = Flavor::Normal;
        self.ban_arguments = true;
        self.in_params = false;
        self.in_static_block = matches!(initializer, Initializer::StaticBlock(_));
        let id = match initializer {
            Initializer::Field => {
                self.function_scope = self.scope;
                self.expr(2)?
            }
            Initializer::StaticBlock(start) => {
                self.expect(Symbol::LBrace)?;
                let parent = self.scope();
                self.function_scope = self.scope;
                let loops = std::mem::take(&mut self.loops);
                let switches = std::mem::take(&mut self.switches);
                let labels = std::mem::take(&mut self.labels);
                let block = self.finish_block(start, parent)?;
                self.loops = loops;
                self.switches = switches;
                self.labels = labels;
                block
            }
        };
        (self.super_access, self.new_target, self.flavor, self.function_scope) = saved;
        (self.in_params, self.ban_arguments, self.in_static_block) = context;
        self.cover = cover;
        Ok(id)
    }

    fn class(&mut self, declaration: bool) -> Result<Id> {
        let start = self.bump()?.start;
        let outer_strict = self.program.strict;
        self.program.strict = true;
        let name = if declaration || !matches!(self.look.symbol(), Symbol::Extends | Symbol::LBrace) {
            let name = self.name()?;
            if declaration {
                self.declare(&name, Binding::Let)?;
            }
            Some(name)
        } else { None };
        let parent = self.scope();
        if let Some(name) = &name {
            self.declare(name, Binding::Const)?;
        }
        let extends = if self.eat(Symbol::Extends)? { Some(self.expr(18)?) } else { None };
        self.expect(Symbol::LBrace)?;
        let mut elements = Vec::new();
        self.private.push(PrivateScope::default());
        let mut constructor = false;
        while !self.eat(Symbol::RBrace)? {
            if self.eat(Symbol::Semicolon)? {
                continue;
            }
            let is_static = self.look.symbol() == Symbol::Static && !matches!(self.peek_next()?.symbol(), Symbol::LParen | Operator(Op::Assign) | Symbol::Semicolon | Symbol::RBrace);
            if is_static {
                let at = self.bump()?.start;
                if self.look.symbol() == Symbol::LBrace {
                    let block = self.class_initializer(Initializer::StaticBlock(at))?;
                    elements.push(ClassElement::StaticBlock(block));
                    continue;
                }
            }
            let at = self.look.start;
            let (name, accessor, flavor) = self.method_name(true)?;
            let PropertyName { id: key, computed, .. } = name;
            self.private_declaration(key, is_static, accessor.unwrap_or(Method::Ordinary))?;
            let named = |text: &str| !computed && matches!(&self.program.node(key).kind,
                Kind::String(s) if s.iter().copied().eq(text.encode_utf16()));
            if is_static && named("prototype") {
                return Err(self.invalid());
            }
            if self.look.symbol() != Symbol::LParen {
                if named("constructor") || accessor.is_some() || flavor != Flavor::Normal {
                    return Err(self.invalid());
                }
                let value = if self.eat(Operator(Op::Assign))? {
                    Some(self.class_initializer(Initializer::Field)?)
                } else { None };
                self.semicolon()?;
                elements.push(ClassElement::Field(ClassField { key, computed, is_static, value }));
                continue;
            }
            let form = if !is_static && named("constructor") {
                if constructor || accessor.is_some() || flavor != Flavor::Normal {
                    return Err(self.invalid());
                }
                constructor = true;
                if extends.is_some() { Form::DerivedConstructor } else { Form::Method(Method::Ordinary, flavor) }
            } else {
                Form::Method(accessor.unwrap_or(Method::Ordinary), flavor)
            };
            let function = self.function_body(at, None, form)?;
            elements.push(ClassElement::Method(ClassMethod { key, computed, is_static, function }));
        }
        let scope = self.private.pop().ok_or_else(|| self.invalid())?;
        for (name, offset) in scope.references {
            if !scope.declarations.contains_key(&name) {
                let Some(outer) = self.private.last_mut() else {
                    return Err(Error { offset, kind: ErrorKind::Syntax("Undeclared private name") });
                };
                outer.references.entry(name).or_insert(offset);
            }
        }
        let class = self.node(start, Kind::Class { name, extends, elements, declaration })?;
        self.scope = parent;
        self.program.strict = outer_strict;
        Ok(class)
    }

    fn object(&mut self, start: usize) -> Result<Id> {
        self.expect(Symbol::LBrace)?;
        let mut entries = Vec::new();
        let mut spread = Vec::new();
        let mut has_proto = false;
        while !self.eat(Symbol::RBrace)? {
            if self.eat(Symbol::Spread)? {
                spread.extend(entries.drain(..).map(|(k, v)| ObjectProperty::Pair(k, v)));
                let value = self.expr(2)?;
                if self.look.symbol() == Operator(Op::Comma) {
                    self.trailing_spreads.insert(value.0);
                }
                spread.push(ObjectProperty::Spread(value));
                if !self.eat(Operator(Op::Comma))? {
                    self.expect(Symbol::RBrace)?;
                    break;
                }
                continue;
            }
            let at = self.look.start;
            let (name, accessor, flavor) = self.method_name(false)?;
            let PropertyName { id: key, computed, ident: shorthand } = name;
            if computed {
                self.computed_keys.insert(key.0);
            }
            let value = if accessor.is_some() || flavor != Flavor::Normal || self.look.symbol() == Symbol::LParen {
                self.function_body(at, None, Form::Method(accessor.unwrap_or(Method::Ordinary), flavor))?
            } else if self.eat(Symbol::Colon)? {
                if !computed && matches!(&self.program.node(key).kind, Kind::String(s) if s.iter().copied().eq("__proto__".encode_utf16())) {
                    if has_proto {
                        self.duplicate_proto.push(key);
                    }
                    has_proto = true;
                    self.program.nodes[key.0].proto_setter = true;
                }
                self.expr(2)?
            } else if let Some(name) = shorthand {
                self.check_identifier_reference(Symbol::word(&name))?;
                if Symbol::word(&name) == Symbol::Await {
                    self.cover.await_name = Some(at);
                }
                let target = self.node(at, Kind::Identifier(name))?;
                if self.eat(Operator(Op::Assign))? {
                    self.reference(target)?;
                    self.cover_defaults.insert(at);
                    let value = self.expr(2)?;
                    self.node(at, Kind::Assign(Op::Assign, target, value))?
                } else {
                    target
                }
            } else {
                return Err(self.invalid());
            };
            entries.push((key, value));
            if !self.eat(Operator(Op::Comma))? {
                self.expect(Symbol::RBrace)?;
                break;
            }
        }
        if spread.is_empty() {
            self.node(start, Kind::Object(entries))
        } else {
            spread.extend(entries.into_iter().map(|(k, v)| ObjectProperty::Pair(k, v)));
            self.node(start, Kind::ObjectWithSpread(spread))
        }
    }
}
