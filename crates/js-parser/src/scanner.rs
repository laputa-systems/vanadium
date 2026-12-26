//! Partial port of V8 src/parsing/scanner.cc: no Unicode identifier tables
//! Partial port of V8 src/parsing/scanner-inl.h: no token cache
//! Partial port of V8 src/strings/char-predicates-inl.h: one-byte identifier predicates.

use crate::{Error, ErrorKind, Op};

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Symbol {
    End, Literal, Identifier, Operator(Op),
    LBrace, RBrace, LParen, RParen, LBracket, RBracket, Semicolon, Colon, Dot,
    Question, Optional, Arrow, Spread,
    Async, Await, Break, Case, Catch, Class, Const, Continue, Debugger, Default,
    Do, Else, Enum, Export, Extends, False, Finally, For, Function, If,
    Implements, Import, Interface, Let, New, Null, Of, Package, Private, Protected,
    Public, Return, Static, Super, Switch, This, Throw, True, Try, Using, Var,
    While, With, Yield, Eval, Arguments, Get, Set, Target, Meta,
}

impl Symbol {
    pub fn word(text: &str) -> Self {
        match text {
            "async" => Self::Async,
            "await" => Self::Await,
            "break" => Self::Break,
            "case" => Self::Case,
            "catch" => Self::Catch,
            "class" => Self::Class,
            "const" => Self::Const,
            "continue" => Self::Continue,
            "debugger" => Self::Debugger,
            "default" => Self::Default,
            "do" => Self::Do,
            "else" => Self::Else,
            "enum" => Self::Enum,
            "export" => Self::Export,
            "extends" => Self::Extends,
            "false" => Self::False,
            "finally" => Self::Finally,
            "for" => Self::For,
            "function" => Self::Function,
            "if" => Self::If,
            "implements" => Self::Implements,
            "import" => Self::Import,
            "interface" => Self::Interface,
            "let" => Self::Let,
            "new" => Self::New,
            "null" => Self::Null,
            "of" => Self::Of,
            "package" => Self::Package,
            "private" => Self::Private,
            "protected" => Self::Protected,
            "public" => Self::Public,
            "return" => Self::Return,
            "static" => Self::Static,
            "super" => Self::Super,
            "switch" => Self::Switch,
            "this" => Self::This,
            "throw" => Self::Throw,
            "true" => Self::True,
            "try" => Self::Try,
            "using" => Self::Using,
            "var" => Self::Var,
            "while" => Self::While,
            "with" => Self::With,
            "yield" => Self::Yield,
            "eval" => Self::Eval,
            "arguments" => Self::Arguments,
            "get" => Self::Get,
            "set" => Self::Set,
            "target" => Self::Target,
            "meta" => Self::Meta,
            _ => Op::from_token(text).map_or(Self::Identifier, Self::Operator),
        }
    }
}

pub(super) enum Value {
    Symbol(Symbol),
    Word(String, Symbol),
    Private(String),
    Number(f64),
    BigInt(Vec<u16>),
    String(Vec<u16>),
    LegacyString(Vec<u16>),
    Template(Option<Vec<u16>>, bool),
}

pub(super) struct Token {
    pub start: usize,
    pub end: usize,
    pub newline: bool,
    pub value: Value,
}

impl Token {
    pub fn symbol(&self) -> Symbol {
        match &self.value {
            Value::Symbol(s) | Value::Word(_, s) => *s,
            _ => Symbol::Literal,
        }
    }
}

pub(super) struct Scanner<'a> {
    pub source: &'a [u16],
    pub pos: usize,
    pub module: bool,
    pub poll: &'a mut dyn FnMut() -> std::result::Result<(), ErrorKind>,
}

fn line(c: u16) -> bool {
    matches!(c, 10 | 13 | 0x2028 | 0x2029)
}

fn space(c: u16) -> bool {
    matches!(c, 9..=13 | 32 | 160 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn first(c: u16) -> bool {
    matches!(c, 36 | 65..=90 | 95 | 97..=122 | 0xaa | 0xb5 | 0xba |
        0xc0..=0xd6 | 0xd8..=0xf6 | 0xf8..=0xff)
}

fn identifier_part(c: u16) -> bool {
    first(c) || digit(c) || c == 0xb7
}

fn digit(c: u16) -> bool {
    matches!(c, 48..=57)
}

impl Scanner<'_> {
    fn error(&self, kind: ErrorKind) -> Error {
        Error { offset: self.pos, kind }
    }

    fn invalid(&self) -> Error {
        self.error(ErrorKind::Syntax("Invalid or unexpected token"))
    }

    fn peek(&self) -> Option<u16> {
        self.source.get(self.pos).copied()
    }

    fn starts(&self, text: &str) -> bool {
        self.source[self.pos..].iter().copied().take(text.len()).eq(text.bytes().map(u16::from))
    }

    fn advance(&mut self) -> Result<u16> {
        let c = self.peek().ok_or_else(|| self.invalid())?;
        self.pos += 1;
        if self.pos.is_multiple_of(256) {
            (self.poll)().map_err(|kind| self.error(kind))?;
        }
        Ok(c)
    }

    pub fn next(&mut self) -> Result<Token> {
        let initial = self.pos == 0;
        let mut newline = false;
        while let Some(c) = self.peek() {
            if space(c) {
                newline |= line(self.advance()?);
            } else if self.starts("//") || (self.pos == 0 && self.starts("#!"))
                || (!self.module && (self.starts("<!--") || ((initial || newline) && self.starts("-->")))) {
                while self.peek().is_some_and(|x| !line(x)) {
                    self.advance()?;
                }
            } else if self.starts("/*") {
                self.advance()?;
                self.advance()?;
                while !self.starts("*/") {
                    newline |= line(self.advance()?);
                }
                self.advance()?;
                self.advance()?;
            } else {
                break;
            }
        }
        let start = self.pos;
        let value = match self.peek() {
            None => Value::Symbol(Symbol::End),
            Some(quote @ (34 | 39 | 96)) => {
                self.advance()?;
                self.string(quote)?
            }
            Some(c) if first(c) || c == 92 => self.identifier(false)?,
            Some(35) => {
                self.advance()?;
                self.identifier(true)?
            }
            Some(c) if digit(c) || (c == 46 && self.source.get(start + 1).is_some_and(|d| digit(*d))) => {
                self.number()?
            }
            Some(256..) => return Err(self.error(ErrorKind::Unsupported("Unicode identifier"))),
            _ => self.operator()?,
        };
        Ok(Token { value, start, end: self.pos, newline })
    }

    fn identifier(&mut self, private: bool) -> Result<Value> {
        let mut name = String::new();
        let mut escaped = false;
        while let Some(c) = self.peek() {
            let unit = if c == 92 {
                self.advance()?;
                if self.advance()? != 117 {
                    return Err(self.invalid());
                }
                let cp = self.escape_codepoint(117)?;
                if matches!(cp, 0xd800..=0xdfff) || (cp <= 0xffff && space(cp as u16)) {
                    return Err(self.invalid());
                }
                if cp >= 256 {
                    return Err(self.error(ErrorKind::Unsupported("Unicode identifier")));
                }
                escaped = true;
                cp as u16
            } else if identifier_part(c) {
                self.advance()?
            } else if c >= 256 && !space(c) {
                return Err(self.error(ErrorKind::Unsupported("Unicode identifier")));
            } else {
                break;
            };
            if !identifier_part(unit) || (name.is_empty() && !first(unit)) {
                return Err(self.invalid());
            }
            name.push(unit as u8 as char);
        }
        if name.is_empty() {
            return Err(self.invalid());
        }
        if private {
            return Ok(Value::Private(name));
        }
        let symbol = if escaped { Symbol::Identifier } else { Symbol::word(&name) };
        Ok(Value::Word(name, symbol))
    }

    fn operator(&mut self) -> Result<Value> {
        const fn op(operator: Op) -> (Symbol, &'static str) {
            (Symbol::Operator(operator), operator.as_str())
        }
        const PUNCTUATORS: &[(Symbol, &str)] = &[
            op(Op::UShrAssign), op(Op::UShr), op(Op::StrictEq), op(Op::StrictNe),
            op(Op::AndAssign), op(Op::OrAssign), op(Op::NullishAssign), op(Op::PowAssign),
            op(Op::ShlAssign), op(Op::ShrAssign), (Symbol::Spread, "..."),
            op(Op::Eq), op(Op::Ne), op(Op::Le), op(Op::Ge), op(Op::Increment), op(Op::Decrement),
            op(Op::And), op(Op::Or), op(Op::Nullish), op(Op::Pow), op(Op::Shl), op(Op::Shr),
            (Symbol::Arrow, "=>"), op(Op::AddAssign), op(Op::SubAssign), op(Op::MulAssign),
            op(Op::DivAssign), op(Op::RemAssign), op(Op::BitAndAssign), op(Op::BitOrAssign),
            op(Op::BitXorAssign), (Symbol::Optional, "?."),
            (Symbol::LBrace, "{"), (Symbol::RBrace, "}"), (Symbol::LParen, "("),
            (Symbol::RParen, ")"), (Symbol::LBracket, "["), (Symbol::RBracket, "]"),
            (Symbol::Semicolon, ";"), op(Op::Comma), (Symbol::Dot, "."), (Symbol::Colon, ":"),
            (Symbol::Question, "?"), op(Op::BitNot), op(Op::Not), op(Op::Assign),
            op(Op::Add), op(Op::Sub), op(Op::Mul), op(Op::Div), op(Op::Rem), op(Op::Lt),
            op(Op::Gt), op(Op::BitAnd), op(Op::BitOr), op(Op::BitXor),
        ];
        for &(symbol, spelling) in PUNCTUATORS {
            if self.starts(spelling) && !(symbol == Symbol::Optional && self.source.get(self.pos + 2).is_some_and(|d| digit(*d))) {
                for _ in spelling.bytes() {
                    self.advance()?;
                }
                return Ok(Value::Symbol(symbol));
            }
        }
        Err(self.invalid())
    }

    fn digits(&mut self, base: u32) -> Result<()> {
        loop {
            let start = self.pos;
            while self.peek().is_some_and(|c| char::from_u32(c.into()).is_some_and(|v| v.is_digit(base))) {
                self.advance()?;
            }
            if self.pos == start {
                return Err(self.invalid());
            }
            if self.peek() != Some(95) {
                return Ok(());
            }
            self.advance()?;
        }
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.pos;
        let mut integer = true;
        let radix = if self.starts("0x") || self.starts("0X") { Some(16) }
            else if self.starts("0b") || self.starts("0B") { Some(2) }
            else if self.starts("0o") || self.starts("0O") { Some(8) }
            else { None };
        if let Some(radix) = radix {
            self.advance()?;
            self.advance()?;
            self.digits(radix)?;
        } else {
            if self.peek() == Some(48) {
                self.advance()?;
                if self.peek().is_some_and(digit) {
                    return Err(self.error(ErrorKind::Unsupported("legacy leading-zero literal")));
                }
            } else if self.peek() != Some(46) {
                self.digits(10)?;
            }
            if self.peek() == Some(46) {
                integer = false;
                self.advance()?;
                if self.peek().is_some_and(digit) {
                    self.digits(10)?;
                }
            }
            if matches!(self.peek(), Some(69 | 101)) {
                integer = false;
                self.advance()?;
                if matches!(self.peek(), Some(43 | 45)) {
                    self.advance()?;
                }
                self.digits(10)?;
            }
        }
        let text: Vec<_> = self.source[start..self.pos].iter().copied().filter(|x| *x != 95).collect();
        let big = integer && self.peek() == Some(110);
        if big {
            self.advance()?;
        }
        if self.peek().is_some_and(|c| first(c) || digit(c) || c == 92) {
            return Err(self.invalid());
        }
        if big {
            return Ok(Value::BigInt(text));
        }
        let number = js_numbers::string_to_number(&text, &mut self.poll)
            .map_err(|kind| self.error(kind))?;
        if number.is_nan() {
            return Err(self.invalid());
        }
        Ok(Value::Number(number))
    }

    fn hex(&mut self, count: usize) -> Result<u32> {
        let mut n = 0;
        for _ in 0..count {
            let c = self.peek().ok_or_else(|| self.invalid())?;
            let d = char::from_u32(c.into()).and_then(|v| v.to_digit(16)).ok_or_else(|| self.invalid())?;
            self.advance()?;
            n = n * 16 + d;
        }
        Ok(n)
    }

    fn escape_codepoint(&mut self, escape: u16) -> Result<u32> {
        if escape == 120 {
            return self.hex(2);
        }
        if self.peek() != Some(123) {
            return self.hex(4);
        }
        self.advance()?;
        let mut cp = self.hex(1)?;
        while self.peek() != Some(125) {
            cp = cp * 16 + self.hex(1)?;
            if cp > 0x10ffff {
                return Err(self.invalid());
            }
        }
        self.advance()?;
        Ok(cp)
    }

    pub fn template_tail(&mut self) -> Result<Value> {
        self.string(96)
    }

    fn string(&mut self, quote: u16) -> Result<Value> {
        let mut s = Vec::new();
        let mut valid = true;
        let mut legacy = false;
        loop {
            let c = self.advance()?;
            match c {
                96 if quote == 96 => return Ok(Value::Template(valid.then_some(s), false)),
                36 if quote == 96 && self.peek() == Some(123) => {
                    self.advance()?;
                    return Ok(Value::Template(valid.then_some(s), true));
                }
                10 | 13 if quote == 96 => {
                    if c == 13 && self.peek() == Some(10) {
                        self.advance()?;
                    }
                    s.push(10);
                }
                c if c == quote => return Ok(if legacy { Value::LegacyString(s) } else { Value::String(s) }),
                10 | 13 => return Err(self.invalid()),
                92 => {
                    let e = self.advance()?;
                    let unit = match e {
                        13 if self.peek() == Some(10) => { self.advance()?; continue; }
                        c if line(c) => continue,
                        98 => 8,
                        102 => 12,
                        110 => 10,
                        114 => 13,
                        116 => 9,
                        118 => 11,
                        48 if !self.peek().is_some_and(digit) => 0,
                        48..=57 if quote == 96 => { valid = false; continue; }
                        48..=55 => {
                            legacy = true;
                            let mut octal = e - 48;
                            for _ in 0..2 {
                                if octal > 31 || !matches!(self.peek(), Some(48..=55)) {
                                    break;
                                }
                                octal = octal * 8 + (self.advance()? - 48);
                            }
                            octal
                        }
                        56 | 57 => {
                            legacy = true;
                            e
                        }
                        120 | 117 => {
                            let cp = match self.escape_codepoint(e) {
                                Ok(cp) => cp,
                                Err(Error { kind: ErrorKind::Syntax(_), .. }) if quote == 96 => {
                                    valid = false;
                                    continue;
                                }
                                Err(error) => return Err(error),
                            };
                            if cp > 0xffff {
                                s.extend_from_slice(char::from_u32(cp).ok_or_else(|| self.invalid())?.encode_utf16(&mut [0; 2]));
                                continue;
                            }
                            cp as u16
                        }
                        other => other,
                    };
                    s.push(unit);
                }
                _ => s.push(c),
            }
        }
    }

    pub fn regexp(&mut self, start: usize) -> Result<(&[u16], &[u16])> {
        self.pos = start + 1;
        let mut class = false;
        loop {
            match self.advance()? {
                47 if !class => break,
                91 => class = true,
                93 => class = false,
                92 => {
                    if line(self.advance()?) {
                        return Err(self.invalid());
                    }
                }
                c if line(c) => return Err(self.invalid()),
                _ => {}
            }
        }
        let flags = self.pos;
        while self.peek().is_some_and(identifier_part) {
            self.advance()?;
        }
        Ok((&self.source[start + 1..flags - 1], &self.source[flags..self.pos]))
    }
}
