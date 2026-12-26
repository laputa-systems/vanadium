//! Partial port of V8 src/parsing/parser-base.h: no assignment patterns or private class elements
//! Partial port of V8 src/parsing/parser.cc: no module declarations or lazy parsing
//! Partial port of V8 src/ast/scopes.cc: declaration conflicts without resolution

use std::collections::BTreeSet;

use crate::scanner::{Scanner, Token, Value};
use crate::{Binding, BindingProperty, BindingTarget, Case, ClassMethod, Error, ErrorKind, Flavor, Function, Goal, Id, Kind, Method, Node, Op, Program, Scope};

type Result<T> = std::result::Result<T, Error>;
type RegExpCheck<'a> = dyn FnMut(&[u16], &[u16]) -> std::result::Result<(), ErrorKind> + 'a;

/// Parse one UTF-16 source, checking each regexp body and flags with the caller.
/// Nesting is capped at 48 recursive productions, 4 Mi code units and 256 Ki nodes.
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
    let mut scanner = Scanner { source, pos: 0, poll: &mut poll };
    let look = scanner.next()?;
    let mut parser = Parser {
        scanner, look, end: 0, goal, check_regexp: &mut check_regexp,
        depth: depth_limit.min(48),
        program: Program {
            nodes: Vec::new(), body: Vec::new(), strict: goal != Goal::Script,
            scopes: vec![Scope { parent: None, bindings: Default::default() }],
        },
        scope: 0, function_scope: 0, loops: 0, switches: 0, vars: Vec::new(), flavor: Flavor::Normal,
        super_access: SuperAccess::None, in_params: false,
    };
    parser.program.body = parser.body("<end>", true)?;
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

#[derive(Default)]
struct Parameters {
    names: Vec<String>,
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

enum Form {
    Declaration(Flavor),
    Expression(Flavor),
    Arrow(Parameters),
    Method(Method),
    DerivedConstructor,
}

struct Parser<'a> {
    scanner: Scanner<'a>,
    look: Token,
    end: usize,
    goal: Goal,
    check_regexp: &'a mut RegExpCheck<'a>,
    depth: usize,
    program: Program,
    scope: usize,
    function_scope: usize,
    flavor: Flavor,
    super_access: SuperAccess,
    in_params: bool,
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
        let next = self.scanner.next()?;
        self.end = self.look.end;
        Ok(std::mem::replace(&mut self.look, next))
    }

    fn eat(&mut self, text: &str) -> Result<bool> {
        if self.look.text() != text {
            return Ok(false);
        }
        self.bump()?;
        Ok(true)
    }

    fn expect(&mut self, text: &str) -> Result<()> {
        if self.eat(text)? { Ok(()) } else { Err(self.invalid()) }
    }

    fn semicolon(&mut self) -> Result<()> {
        if self.eat(";")? || self.look.newline || matches!(self.look.text(), "}" | "<end>") {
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
        self.program.nodes.push(Node { start, end: self.end, scope: self.scope, kind, proto_setter: false });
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

    fn check_name(&self, name: &str, binding: bool) -> Result<()> {
        let strict = self.program.strict;
        if matches!(name, "break" | "case" | "catch" | "class" | "const" | "continue" | "debugger" |
            "default" | "delete" | "do" | "else" | "enum" | "export" | "extends" | "false" | "finally" |
            "for" | "function" | "if" | "import" | "in" | "instanceof" | "new" | "null" | "return" |
            "super" | "switch" | "this" | "throw" | "true" | "try" | "typeof" | "var" | "void" | "while" | "with")
            || (strict && matches!(name, "implements" | "interface" | "let" | "package" | "private" |
                "protected" | "public" | "static" | "yield"))
            || (binding && strict && matches!(name, "eval" | "arguments"))
            || ((self.goal == Goal::Module || self.flavor.is_async()) && name == "await")
            || (self.flavor.is_generator() && name == "yield")
        {
            return Err(self.invalid());
        }
        Ok(())
    }

    fn name(&mut self) -> Result<String> {
        self.check_name(self.look.text(), true)?;
        match self.bump()?.value {
            Value::Word(s) => Ok(s),
            _ => Err(self.invalid()),
        }
    }

    fn body(&mut self, until: &str, simple_parameters: bool) -> Result<Vec<Id>> {
        let mut directives = true;
        let mut body = Vec::new();
        while self.look.text() != until {
            directives &= matches!(self.look.value, Value::String(_));
            let end = self.look.end;
            let strict = directives && self.scanner.source[self.look.start + 1..end - 1]
                .iter().copied().eq("use strict".encode_utf16());
            let id = self.statement(true)?;
            if directives {
                directives = matches!(self.program.node(id).kind, Kind::Expression(e) if self.program.node(e).end == end);
                if strict && directives {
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
        self.expect("{")?;
        let parent = self.scope();
        if let Some(param) = catch {
            self.declare(param, Binding::Catch)?;
        }
        let mut body = Vec::new();
        while !self.eat("}")? {
            body.push(self.statement(true)?);
        }
        let id = self.node(start, Kind::Block(body))?;
        self.scope = parent;
        Ok(id)
    }

    fn statement(&mut self, list: bool) -> Result<Id> {
        self.nested(|p| p.statement_inner(list))
    }

    fn statement_inner(&mut self, list: bool) -> Result<Id> {
        let start = self.look.start;
        if list && self.async_function()? {
            return self.function(true);
        }
        let kind = match self.look.text() {
            "{" => return self.block(None),
            ";" => { self.bump()?; Kind::Empty }
            "function" if list => return self.function(true),
            "function" | "let" | "const" if !list => return Err(self.invalid()),
            "var" | "let" | "const" => {
                let declaration = self.declaration(false)?;
                self.semicolon()?;
                declaration
            }
            "return" => {
                if self.function_scope == 0 {
                    return Err(self.error(ErrorKind::Syntax("Illegal return statement")));
                }
                self.bump()?;
                let value = if self.look.newline || matches!(self.look.text(), ";" | "}" | "<end>") {
                    None
                } else { Some(self.expr(1)?) };
                self.semicolon()?;
                Kind::Return(value)
            }
            "throw" => {
                self.bump()?;
                if self.look.newline {
                    return Err(self.error(ErrorKind::Syntax("Illegal newline after throw")));
                }
                let value = self.expr(1)?;
                self.semicolon()?;
                Kind::Throw(value)
            }
            "try" => {
                self.bump()?;
                let body = self.block(None)?;
                let catch = if self.eat("catch")? {
                    let name = if self.eat("(")? {
                        let param = self.name()?;
                        self.expect(")")?;
                        Some(param)
                    } else { None };
                    let handler = self.block(name.as_deref())?;
                    Some((name, handler))
                } else { None };
                let finally = if self.eat("finally")? { Some(self.block(None)?) } else { None };
                if catch.is_none() && finally.is_none() {
                    return Err(self.invalid());
                }
                Kind::Try { body, catch, finally }
            }
            "if" => {
                self.bump()?;
                let test = self.condition()?;
                let then = self.statement(false)?;
                let otherwise = if self.eat("else")? { Some(self.statement(false)?) } else { None };
                Kind::If { test, then, otherwise }
            }
            "switch" => return self.switch(),
            "for" => return self.for_loop(),
            "while" => {
                self.bump()?;
                Kind::While(self.condition()?, self.loop_body()?)
            }
            "do" => {
                self.bump()?;
                let body = self.loop_body()?;
                self.expect("while")?;
                let test = self.condition()?;
                self.eat(";")?;
                Kind::DoWhile(body, test)
            }
            "break" | "continue" => {
                let exit = self.look.text() == "break";
                if self.loops == 0 && !(exit && self.switches > 0) {
                    return Err(self.invalid());
                }
                self.bump()?;
                self.semicolon()?;
                if exit { Kind::Break } else { Kind::Continue }
            }
            "import" | "export" if self.goal == Goal::Module && self.scope == 0 => {
                return Err(self.error(ErrorKind::Unsupported("module declaration")));
            }
            "class" if list => return self.class(true),
            "class" => return Err(self.invalid()),
            "debugger" | "with" if self.look.text() != "with" || !self.program.strict => {
                return Err(self.error(ErrorKind::Unsupported("statement")));
            }
            _ => {
                let expr = self.expr(1)?;
                self.semicolon()?;
                Kind::Expression(expr)
            }
        };
        self.node(start, kind)
    }

    fn declaration(&mut self, in_loop: bool) -> Result<Kind> {
        let binding = match self.bump()?.text() {
            "let" => Binding::Let,
            "const" => Binding::Const,
            _ => Binding::Var,
        };
        let mut entries = Vec::new();
        let mut patterns = Vec::new();
        loop {
            let target = if matches!(self.look.text(), "{" | "[") {
                BindingTarget::Pattern(self.pattern(binding)?)
            } else {
                let name = self.name()?;
                self.declare_variable(&name, binding)?;
                BindingTarget::Name(name)
            };
            let init = if self.eat("=")? {
                Some(self.nested(|p| p.expression(2, !in_loop))?)
            } else if (binding == Binding::Const || matches!(target, BindingTarget::Pattern(_))) &&
                !(in_loop && matches!(self.look.text(), "of" | "in")) {
                return Err(self.error(ErrorKind::Syntax("Missing initializer in declaration")));
            } else { None };
            match target {
                BindingTarget::Name(name) if patterns.is_empty() => entries.push((name, init)),
                target => {
                    patterns.extend(entries.drain(..).map(|(n, i)| (BindingTarget::Name(n), i)));
                    patterns.push((target, init));
                }
            }
            if !self.eat(",")? {
                break;
            }
        }
        if patterns.is_empty() {
            Ok(Kind::Declaration(binding, entries))
        } else {
            Ok(Kind::PatternDeclaration(binding, patterns))
        }
    }

    fn declare_variable(&mut self, name: &str, binding: Binding) -> Result<()> {
        if name == "let" && binding != Binding::Var {
            return Err(self.invalid());
        }
        self.check_name(name, true)?;
        self.declare(name, binding)
    }

    fn pattern(&mut self, binding: Binding) -> Result<Id> {
        self.nested(|p| p.pattern_inner(binding))
    }

    fn binding_default(&mut self, target: Id) -> Result<Id> {
        if !self.eat("=")? {
            return Ok(target);
        }
        let value = self.expr(2)?;
        self.node(self.program.node(target).start, Kind::BindingDefault { target, value })
    }

    fn pattern_inner(&mut self, binding: Binding) -> Result<Id> {
        let start = self.look.start;
        let mut rest = None;
        let kind = if self.eat("{")? {
            let mut properties = Vec::new();
            while !self.eat("}")? {
                if self.eat("...")? {
                    if !matches!(self.look.value, Value::Word(_)) {
                        return Err(self.invalid());
                    }
                    rest = Some(self.pattern(binding)?);
                    self.expect("}")?;
                    break;
                }
                let at = self.look.start;
                let PropertyName { id: key, computed, ident } = self.property_name()?;
                let target = if self.eat(":")? {
                    self.pattern(binding)?
                } else {
                    let name = ident.ok_or_else(|| self.invalid())?;
                    self.declare_variable(&name, binding)?;
                    self.node(at, Kind::Identifier(name))?
                };
                let target = self.binding_default(target)?;
                properties.push(BindingProperty { key, computed, target });
                if !self.eat(",")? {
                    self.expect("}")?;
                    break;
                }
            }
            Kind::ObjectPattern { properties, rest }
        } else if self.eat("[")? {
            let mut elements = Vec::new();
            while !self.eat("]")? {
                if self.eat(",")? {
                    elements.push(None);
                    continue;
                }
                if self.eat("...")? {
                    rest = Some(self.pattern(binding)?);
                    self.expect("]")?;
                    break;
                }
                let target = self.pattern(binding)?;
                elements.push(Some(self.binding_default(target)?));
                if !self.eat(",")? {
                    self.expect("]")?;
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
        self.expect("(")?;
        let test = self.expr(1)?;
        self.expect(")")?;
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
        self.expect("(")?;
        let parent = self.scope();
        let init = match self.look.text() {
            ";" => None,
            "var" | "let" | "const" => {
                let at = self.look.start;
                let decl = self.declaration(true)?;
                Some(self.node(at, decl)?)
            }
            _ => Some(self.nested(|p| p.expression(1, false))?),
        };
        if let Some(init) = init && matches!(self.look.text(), "of" | "in") {
            let of = self.bump()?.text() == "of";
            match &self.program.node(init).kind {
                Kind::Declaration(_, names) if matches!(names.as_slice(), [(_, None)]) => {}
                Kind::PatternDeclaration(_, names) if matches!(names.as_slice(), [(_, None)]) => {}
                Kind::Declaration(..) | Kind::PatternDeclaration(..) => return Err(self.invalid()),
                _ => self.reference(init)?,
            }
            let value = self.expr(if of { 2 } else { 1 })?;
            self.expect(")")?;
            let body = self.loop_body()?;
            let kind = if of {
                Kind::ForOf { init, value, body }
            } else {
                Kind::ForIn { init, value, body }
            };
            let id = self.node(start, kind)?;
            self.scope = parent;
            return Ok(id);
        }
        self.expect(";")?;
        let test = if self.look.text() == ";" { None } else { Some(self.expr(1)?) };
        self.expect(";")?;
        let update = if self.look.text() == ")" { None } else { Some(self.expr(1)?) };
        self.expect(")")?;
        let body = self.loop_body()?;
        let id = self.node(start, Kind::For { init, test, update, body })?;
        self.scope = parent;
        Ok(id)
    }

    fn switch(&mut self) -> Result<Id> {
        let start = self.bump()?.start;
        let value = self.condition()?;
        self.expect("{")?;
        let parent = self.scope();
        self.switches += 1;
        let mut cases = Vec::new();
        let mut default = false;
        while !self.eat("}")? {
            let test = if self.eat("case")? {
                Some(self.expr(1)?)
            } else if !default && self.eat("default")? {
                default = true;
                None
            } else {
                return Err(self.invalid());
            };
            self.expect(":")?;
            let mut body = Vec::new();
            while !matches!(self.look.text(), "case" | "default" | "}") {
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
        if self.look.text() != "async" {
            return Ok(false);
        }
        let pos = self.scanner.pos;
        let next = self.scanner.next()?;
        self.scanner.pos = pos;
        Ok(!next.newline && next.text() == "function")
    }

    fn function(&mut self, declaration: bool) -> Result<Id> {
        let start = self.look.start;
        let asynchronous = self.eat("async")?;
        self.expect("function")?;
        let flavor = match (asynchronous, self.eat("*")?) {
            (true, true) => Flavor::AsyncGenerator,
            (true, false) => Flavor::Async,
            (false, true) => Flavor::Generator,
            (false, false) => Flavor::Normal,
        };
        let name = if declaration || self.look.text() != "(" {
            let name = self.name()?;
            if declaration {
                self.declare(&name, Binding::Function)?;
            }
            Some(name)
        } else { None };
        let form = if declaration { Form::Declaration(flavor) } else { Form::Expression(flavor) };
        self.function_body(start, name, form)
    }

    fn params(&mut self) -> Result<Parameters> {
        self.expect("(")?;
        let mut params = Parameters::default();
        while !self.eat(")")? {
            params.rest = self.eat("...")?;
            if matches!(self.look.text(), "[" | "{") {
                return Err(self.error(ErrorKind::Unsupported("parameter binding pattern")));
            }
            params.names.push(self.name()?);
            if !params.rest && self.eat("=")? {
                params.defaults.push((params.names.len() - 1, self.expr(2)?));
            }
            if params.rest || !self.eat(",")? {
                self.expect(")")?;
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
        let arrow = matches!(form, Form::Arrow(_));
        let (flavor, method, access) = match &form {
            Form::Declaration(f) | Form::Expression(f) => (*f, None, SuperAccess::None),
            Form::Method(m) => (Flavor::Normal, Some(*m), SuperAccess::Property),
            Form::DerivedConstructor => (Flavor::Normal, Some(Method::Ordinary), SuperAccess::Constructor),
            Form::Arrow(_) => (Flavor::Normal, None, self.super_access),
        };
        let outer_context = (self.super_access, self.in_params);
        self.super_access = access;
        let saved = (self.program.strict, self.function_scope, self.loops, self.switches, self.flavor);
        self.flavor = flavor;
        let parent = self.scope();
        self.function_scope = self.scope;
        self.loops = 0;
        self.switches = 0;
        self.in_params = true;
        let Parameters { names: params, defaults, rest } = match form {
            Form::Arrow(params) => params,
            _ => self.params()?,
        };
        self.in_params = false;
        let simple = defaults.is_empty() && !rest;
        if (method == Some(Method::Get) && !params.is_empty()) ||
            (method == Some(Method::Set) && (params.len() != 1 || rest)) {
            return Err(self.invalid());
        }
        for param in &params {
            self.declare(param, Binding::Parameter)?;
        }
        let body = if arrow && self.look.text() != "{" {
            let at = self.look.start;
            let value = self.expr(2)?;
            vec![self.node(at, Kind::Return(Some(value)))?]
        } else {
            self.expect("{")?;
            let list = self.body("}", simple)?;
            self.expect("}")?;
            list
        };
        let strict = self.program.strict;
        if let Some(name) = &name {
            self.check_name(name, true)?;
        }
        let mut seen = BTreeSet::new();
        for param in &params {
            self.check_name(param, true)?;
            if (!simple || strict || arrow || method.is_some()) && !seen.insert(param) {
                return Err(self.error(ErrorKind::Syntax("Duplicate parameter name not allowed in this context")));
            }
        }
        let scope = self.scope;
        (self.program.strict, self.function_scope, self.loops, self.switches, self.flavor) = saved;
        (self.super_access, self.in_params) = outer_context;
        self.scope = parent;
        self.node(start, Kind::Function(Function { name, params, defaults, rest, body, strict, scope, declaration, arrow, method, flavor }))
    }

    fn expr(&mut self, min: u8) -> Result<Id> {
        self.nested(|p| p.expression(min, true))
    }

    fn reference(&self, id: Id) -> Result<()> {
        match &self.program.node(id).kind {
            Kind::Identifier(name) => self.check_name(name, true),
            Kind::Member(..) => Ok(()),
            Kind::Array(_) | Kind::Object(_) => Err(self.error(ErrorKind::Unsupported("destructuring assignment"))),
            _ => Err(self.error(ErrorKind::Syntax("Invalid left-hand side in assignment"))),
        }
    }

    fn op(&self) -> Option<&'static str> {
        match &self.look.value {
            Value::Op(op) => Some(op),
            Value::Word(w) => Op::from_token(w).map(Op::as_str),
            _ => None,
        }
    }

    fn expression(&mut self, min: u8, accept_in: bool) -> Result<Id> {
        let start = self.look.start;
        let mut lhs = self.primary(min)?;
        let mut nullish = None;
        loop {
            if matches!(self.look.value, Value::Template(..)) {
                lhs = self.template(start, Some(lhs))?;
                continue;
            }
            let Some(op) = self.op() else { break };
            let prec = match op {
                "," => 1,
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "&=" | "|=" | "^=" |
                    "<<=" | ">>=" | ">>>=" | "&&=" | "||=" | "??=" => 2,
                "?" => 3,
                "||" | "??" => 4,
                "&&" => 5,
                "|" => 6,
                "^" => 7,
                "&" => 8,
                "==" | "!=" | "===" | "!==" => 9,
                "<" | ">" | "<=" | ">=" | "in" | "instanceof" => 10,
                "<<" | ">>" | ">>>" => 11,
                "+" | "-" => 12,
                "*" | "/" | "%" => 13,
                "**" => 15,
                "++" | "--" if !self.look.newline => 17,
                "(" => 18,
                "[" | "." => 19,
                "?." => return Err(self.error(ErrorKind::Unsupported("optional chain"))),
                _ => break,
            };
            if prec < min || (op == "in" && !accept_in) {
                break;
            }
            if prec == 15 && self.program.node(lhs).start == start && matches!(self.program.node(lhs).kind, Kind::Unary(..) | Kind::Await(_)) {
                return Err(self.invalid());
            }
            if prec <= 3 {
                nullish = None;
            } else if prec <= 5 && nullish.replace(op == "??").is_some_and(|prev| prev != (op == "??")) {
                return Err(self.invalid());
            }
            self.bump()?;
            let kind = match op {
                "." => {
                    let at = self.look.start;
                    let Value::Word(key) = self.bump()?.value else { return Err(self.invalid()) };
                    Kind::Member(lhs, self.node(at, Kind::String(key.encode_utf16().collect()))?)
                }
                "[" => {
                    let key = self.expr(1)?;
                    self.expect("]")?;
                    Kind::Member(lhs, key)
                }
                "(" => Kind::Call(lhs, self.arguments()?),
                "++" | "--" => {
                    self.reference(lhs)?;
                    Kind::Update { op: Op::from_token(op).ok_or_else(|| self.invalid())?, target: lhs, prefix: false }
                }
                "?" => {
                    let yes = self.expr(2)?;
                    self.expect(":")?;
                    Kind::Conditional(lhs, yes, self.nested(|p| p.expression(2, accept_in))?)
                }
                _ if prec == 2 => {
                    self.reference(lhs)?;
                    Kind::Assign(Op::from_token(op).ok_or_else(|| self.invalid())?, lhs, self.nested(|p| p.expression(2, accept_in))?)
                }
                _ => {
                    let next = if op == "**" { prec } else if op == "??" { 6 } else { prec + 1 };
                    Kind::Binary(Op::from_token(op).ok_or_else(|| self.invalid())?, lhs, self.nested(|p| p.expression(next, accept_in))?)
                }
            };
            lhs = self.node(start, kind)?;
        }
        Ok(lhs)
    }

    fn primary(&mut self, min: u8) -> Result<Id> {
        let start = self.look.start;
        if matches!(self.look.value, Value::Template(..)) {
            return self.template(start, None);
        }
        if let Some(op @ (Op::Not | Op::BitNot | Op::Add | Op::Sub | Op::TypeOf | Op::Void |
            Op::Delete | Op::Increment | Op::Decrement)) = Op::from_token(self.look.text()) {
            if min > 17 {
                return Err(self.invalid());
            }
            self.bump()?;
            let target = self.expr(16)?;
            if matches!(op, Op::Increment | Op::Decrement) {
                self.reference(target)?;
                return self.node(start, Kind::Update { op, target, prefix: true });
            }
            if op == Op::Delete && self.program.strict && matches!(self.program.node(target).kind, Kind::Identifier(_)) {
                return Err(self.invalid());
            }
            return self.node(start, Kind::Unary(op, target));
        }
        if self.async_function()? {
            return self.function(false);
        }
        match self.look.text() {
            "function" => return self.function(false),
            "new" => {
                self.bump()?;
                let ctor = self.expr(19)?;
                let args = if self.eat("(")? { self.arguments()? } else { Vec::new() };
                return self.node(start, Kind::New(ctor, args));
            }
            "/" | "/=" => {
                let (pattern, flags) = self.scanner.regexp(start)?;
                (self.check_regexp)(pattern, flags).map_err(|kind| Error { offset: start, kind })?;
                let kind = Kind::RegExp(pattern.to_vec(), flags.to_vec());
                self.look.end = self.scanner.pos;
                self.bump()?;
                return self.node(start, kind);
            }
            "(" => return self.group(start, min),
            "[" => return self.array(start),
            "{" => return self.object(start),
            "..." => return Err(self.error(ErrorKind::Unsupported("rest parameter"))),
            "class" => return self.class(false),
            "super" => {
                self.bump()?;
                match self.look.text() {
                    "(" if self.super_access == SuperAccess::Constructor && min <= 18 => {}
                    "." | "[" if self.super_access != SuperAccess::None => {}
                    _ => return Err(self.invalid()),
                }
                return self.node(start, Kind::Super);
            }
            "await" if self.flavor.is_async() || (self.goal == Goal::Module && self.function_scope == 0) => {
                if min > 16 || self.in_params {
                    return Err(self.invalid());
                }
                self.bump()?;
                let value = self.expr(16)?;
                return self.node(start, Kind::Await(value));
            }
            "yield" if self.flavor.is_generator() => {
                if min > 2 || self.in_params {
                    return Err(self.invalid());
                }
                self.bump()?;
                let delegate = !self.look.newline && self.eat("*")?;
                let value = if !delegate && (self.look.newline ||
                    matches!(self.look.text(), ";" | "}" | ")" | "]" | "," | ":" | "<end>")) {
                    None
                } else {
                    Some(self.expr(2)?)
                };
                return self.node(start, Kind::Yield { value, delegate });
            }
            _ => {}
        }
        let kind = match self.bump()?.value {
            Value::Number(n) => Kind::Number(n),
            Value::BigInt(n) => Kind::BigInt(n),
            Value::String(s) => Kind::String(s),
            Value::Word(s) => match s.as_str() {
                "this" => Kind::This,
                "true" => Kind::Bool(true),
                "false" => Kind::Bool(false),
                "null" => Kind::Null,
                _ => {
                    self.check_name(&s, false)?;
                    if min <= 2 && !self.look.newline && self.eat("=>")? {
                        let params = Parameters { names: vec![s], ..Parameters::default() };
                        return self.function_body(start, None, Form::Arrow(params));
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
            if self.look.text() != "}" {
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
        if self.eat("...")? {
            let value = self.expr(2)?;
            self.node(at, Kind::Spread(value))
        } else {
            self.expr(2)
        }
    }

    fn arguments(&mut self) -> Result<Vec<Id>> {
        let mut args = Vec::new();
        while !self.eat(")")? {
            args.push(self.element()?);
            if !self.eat(",")? {
                self.expect(")")?;
                break;
            }
        }
        Ok(args)
    }

    fn group(&mut self, start: usize, min: u8) -> Result<Id> {
        self.expect("(")?;
        let mut elements = Vec::new();
        let mut trailing = false;
        let mut simple = true;
        while !self.eat(")")? {
            simple &= matches!(self.look.value, Value::Word(_));
            elements.push(self.expr(2)?);
            trailing = self.eat(",")?;
            if !trailing {
                self.expect(")")?;
                break;
            }
        }
        if min <= 2 && !self.look.newline && self.eat("=>")? {
            let mut params = Vec::new();
            for id in elements {
                match &self.program.node(id).kind {
                    Kind::Identifier(name) if simple => params.push(name.clone()),
                    Kind::Object(_) | Kind::Array(_) | Kind::Assign(..) => {
                        return Err(self.error(ErrorKind::Unsupported("non-simple parameters")));
                    }
                    _ => return Err(self.invalid()),
                }
            }
            let params = Parameters { names: params, ..Parameters::default() };
            return self.function_body(start, None, Form::Arrow(params));
        }
        if trailing {
            return Err(self.invalid());
        }
        let mut elements = elements.into_iter();
        let mut expr = elements.next().ok_or_else(|| self.invalid())?;
        for next in elements {
            expr = self.node(start, Kind::Binary(Op::Comma, expr, next))?;
        }
        Ok(expr)
    }

    fn array(&mut self, start: usize) -> Result<Id> {
        self.expect("[")?;
        let mut values = Vec::new();
        while !self.eat("]")? {
            if self.eat(",")? {
                values.push(None);
                continue;
            }
            values.push(Some(self.element()?));
            if !self.eat(",")? {
                self.expect("]")?;
                break;
            }
        }
        self.node(start, Kind::Array(values))
    }

    fn property_name(&mut self) -> Result<PropertyName> {
        let at = self.look.start;
        if self.eat("[")? {
            let id = self.expr(2)?;
            self.expect("]")?;
            return Ok(PropertyName { id, computed: true, ident: None });
        }
        let mut ident = None;
        let kind = match self.bump()?.value {
            Value::Word(name) => {
                let key = Kind::String(name.encode_utf16().collect());
                ident = Some(name);
                key
            }
            Value::String(s) => Kind::String(s),
            Value::Number(n) => Kind::Number(n),
            Value::Op("...") => return Err(self.error(ErrorKind::Unsupported("object spread"))),
            _ => return Err(self.invalid()),
        };
        Ok(PropertyName { id: self.node(at, kind)?, computed: false, ident })
    }

    fn method_name(&mut self) -> Result<(PropertyName, Option<Method>)> {
        let key = self.property_name()?;
        if matches!(self.look.text(), "(" | ":" | "," | "}") {
            return Ok((key, None));
        }
        match key.ident.as_deref() {
            Some("get") => Ok((self.property_name()?, Some(Method::Get))),
            Some("set") => Ok((self.property_name()?, Some(Method::Set))),
            _ => Ok((key, None)),
        }
    }

    fn class(&mut self, declaration: bool) -> Result<Id> {
        let start = self.bump()?.start;
        let outer_strict = self.program.strict;
        self.program.strict = true;
        let name = if declaration || !matches!(self.look.text(), "extends" | "{") {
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
        let extends = if self.eat("extends")? { Some(self.expr(18)?) } else { None };
        self.expect("{")?;
        let mut methods = Vec::new();
        let mut constructor = false;
        while !self.eat("}")? {
            if self.eat(";")? {
                continue;
            }
            let mut at = self.look.start;
            let (mut name, mut accessor) = self.method_name()?;
            let is_static = name.ident.as_deref() == Some("static") && accessor.is_none() && self.look.text() != "(";
            if is_static {
                at = self.look.start;
                (name, accessor) = self.method_name()?;
            }
            if self.look.text() != "(" {
                return Err(self.error(ErrorKind::Unsupported("class field")));
            }
            let PropertyName { id: key, computed, .. } = name;
            let named = |text: &str| !computed && matches!(&self.program.node(key).kind,
                Kind::String(s) if s.iter().copied().eq(text.encode_utf16()));
            if is_static && named("prototype") {
                return Err(self.invalid());
            }
            let form = if !is_static && named("constructor") {
                if constructor || accessor.is_some() {
                    return Err(self.invalid());
                }
                constructor = true;
                if extends.is_some() { Form::DerivedConstructor } else { Form::Method(Method::Ordinary) }
            } else {
                Form::Method(accessor.unwrap_or(Method::Ordinary))
            };
            let function = self.function_body(at, None, form)?;
            methods.push(ClassMethod { key, computed, is_static, function });
        }
        let class = self.node(start, Kind::Class { name, extends, methods, declaration })?;
        self.scope = parent;
        self.program.strict = outer_strict;
        Ok(class)
    }

    fn object(&mut self, start: usize) -> Result<Id> {
        self.expect("{")?;
        let mut entries = Vec::new();
        let mut has_proto = false;
        while !self.eat("}")? {
            let at = self.look.start;
            let (name, accessor) = self.method_name()?;
            let PropertyName { id: key, computed, ident: shorthand } = name;
            let value = if accessor.is_some() || self.look.text() == "(" {
                self.function_body(at, None, Form::Method(accessor.unwrap_or(Method::Ordinary)))?
            } else if self.eat(":")? {
                if !computed && matches!(&self.program.node(key).kind, Kind::String(s) if s.iter().copied().eq("__proto__".encode_utf16())) {
                    if has_proto {
                        return Err(self.invalid());
                    }
                    has_proto = true;
                    self.program.nodes[key.0].proto_setter = true;
                }
                self.expr(2)?
            } else if let Some(name) = shorthand {
                self.check_name(&name, false)?;
                self.node(at, Kind::Identifier(name))?
            } else {
                return Err(self.invalid());
            };
            entries.push((key, value));
            if !self.eat(",")? {
                self.expect("}")?;
                break;
            }
        }
        self.node(start, Kind::Object(entries))
    }
}
