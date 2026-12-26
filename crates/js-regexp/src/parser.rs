//! Partial port of V8 src/regexp/regexp-parser.cc: no lookbehind, property escapes or modifiers.
//! Partial port of V8 src/strings/char-predicates-inl.h: one-byte identifier predicates.
//! Partial port of V8 src/regexp/regexp-compiler-tonode.cc: emit ordered branches and counted loops directly.
// Copyright 2011 the V8 project authors. All rights reserved.
// Copyright 2016 the V8 project authors. All rights reserved.
// Copyright 2019 the V8 project authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Error, Feature, Flags, Limit, Member, Op, Regex, SyntaxError};

struct Parser<'a, P> {
    units: &'a [u16],
    at: usize,
    regex: Regex,
    total: usize,
    has_names: bool,
    declared: BTreeMap<String, usize>,
    references: Vec<String>,
    excluded: Vec<Range<usize>>,
    poll: P,
}

enum Group {
    Root,
    Capture(usize),
    Plain,
    Look { entry: usize, reg: usize, positive: bool },
}

struct Frame {
    group: Group,
    atom: usize,
    first_capture: usize,
    branch: usize,
    exits: Vec<usize>,
    excluded_depth: usize,
}

pub(super) fn compile<E>(
    units: &[u16], flags: Flags, depth: usize, poll: impl FnMut() -> Result<(), E>,
) -> Result<Regex, Error<E>> {
    let regex = Regex { flags, code: Vec::new(), captures: 0, names: Vec::new(), temporaries: 0 };
    let mut parser = Parser {
        units, at: 0, regex, poll, total: 0, has_names: false,
        declared: BTreeMap::new(), references: Vec::new(), excluded: Vec::new(),
    };
    parser.scan_captures()?;
    parser.disjunction(depth)?;
    for chunk in parser.regex.code.chunks_mut(256) {
        (parser.poll)().map_err(Error::Stop)?;
        for op in chunk {
            if let Op::NamedBackref(id) = op {
                let name = &parser.references[*id];
                *id = *parser.declared.get(name).ok_or(Error::Syntax {
                    offset: parser.at, reason: SyntaxError::InvalidNamedCaptureReference,
                })?;
            }
        }
    }
    Ok(parser.regex)
}

impl<E, P: FnMut() -> Result<(), E>> Parser<'_, P> {
    fn scan_captures(&mut self) -> Result<(), Error<E>> {
        let mut class = false;
        while let Some(c) = self.peek() {
            (self.poll)().map_err(Error::Stop)?;
            self.at += 1;
            match c {
                '\\' => self.at += 1,
                '[' => class = true,
                ']' => class = false,
                '(' if !class => {
                    if !self.eat('?') {
                        self.total += 1;
                    } else if self.eat('<') && !matches!(self.peek(), Some('=' | '!')) {
                        self.total += 1;
                        self.has_names = true;
                    }
                }
                _ => {}
            }
        }
        self.at = 0;
        Ok(())
    }

    fn syntax(&self, reason: SyntaxError) -> Error<E> {
        Error::Syntax { offset: self.at, reason }
    }

    fn peek(&self) -> Option<char> {
        self.units.get(self.at).map(|&u| char::from_u32(u as u32).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() != Some(c) {
            return false;
        }
        self.at += 1;
        true
    }

    fn raw(&mut self) -> Result<u32, Error<E>> {
        let (value, end) = super::read(self.units, self.at, self.regex.flags.unicode)
            .ok_or_else(|| self.syntax(SyntaxError::EscapeAtEndOfPattern))?;
        self.at = end;
        Ok(value)
    }

    fn emit(&mut self, op: Op) -> usize {
        self.regex.code.push(op);
        self.regex.code.len() - 1
    }

    fn registers(&mut self, n: usize) -> usize {
        let base = self.regex.temporaries;
        self.regex.temporaries += n;
        base
    }

    fn disjunction(&mut self, depth: usize) -> Result<(), Error<E>> {
        let mut parents = Vec::new();
        let mut frame = Frame {
            group: Group::Root, atom: 0, first_capture: 1,
            branch: self.emit(Op::Skip), exits: Vec::new(), excluded_depth: 0,
        };
        loop {
            (self.poll)().map_err(Error::Stop)?;
            match self.peek() {
                Some('|') => {
                    self.at += 1;
                    self.excluded.truncate(frame.excluded_depth);
                    let first = frame.first_capture + usize::from(matches!(frame.group, Group::Capture(_)));
                    if first <= self.regex.captures {
                        self.excluded.push(first..self.regex.captures + 1);
                    }
                    frame.exits.push(self.emit(Op::Skip));
                    let next = self.emit(Op::Skip);
                    self.regex.code[frame.branch] = Op::Split(next);
                    frame.branch = next;
                }
                None | Some(')') => {
                    self.excluded.truncate(frame.excluded_depth);
                    let end = self.regex.code.len();
                    for exit in frame.exits {
                        (self.poll)().map_err(Error::Stop)?;
                        self.regex.code[exit] = Op::Jump(end);
                    }
                    if self.peek().is_none() {
                        if !parents.is_empty() {
                            return Err(self.syntax(SyntaxError::UnterminatedGroup));
                        }
                        self.emit(Op::Accept);
                        return Ok(());
                    }
                    let parent = parents.pop().ok_or_else(|| self.syntax(SyntaxError::UnmatchedParen))?;
                    self.at += 1;
                    match frame.group {
                        Group::Capture(id) => { self.emit(Op::Save(2 * id + 1)); }
                        Group::Look { entry, reg, positive } => {
                            self.emit(Op::EndLook(reg, positive));
                            let fallback = self.emit(if positive { Op::Fail } else { Op::Skip });
                            self.regex.code[entry] = Op::Look(reg, fallback);
                        }
                        Group::Plain | Group::Root => {}
                    }
                    let allowed = !matches!(frame.group, Group::Look { .. }) || !self.regex.flags.unicode;
                    self.quantify(frame.atom, frame.first_capture, allowed)?;
                    frame = parent;
                }
                Some('(') => {
                    if parents.len() >= depth {
                        return Err(Error::Limit(Limit::NestingDepth));
                    }
                    self.at += 1;
                    let first_capture = self.regex.captures + 1;
                    let atom = self.emit(Op::Skip);
                    self.emit(Op::Skip);
                    self.emit(Op::Skip);
                    let group = self.group()?;
                    parents.push(frame);
                    frame = Frame {
                        group, atom, first_capture, branch: self.emit(Op::Skip), exits: Vec::new(),
                        excluded_depth: self.excluded.len(),
                    };
                }
                Some(c) => {
                    let op = self.atom(c)?;
                    if matches!(op, Op::Start | Op::End | Op::Boundary(_))
                        || !matches!(self.peek(), Some('*' | '+' | '?' | '{'))
                    {
                        self.emit(op);
                    } else {
                        let atom = self.emit(Op::Skip);
                        self.emit(Op::Skip);
                        self.emit(Op::Skip);
                        self.emit(op);
                        self.quantify(atom, self.regex.captures + 1, true)?;
                    }
                }
            }
        }
    }

    fn capture_name(&mut self) -> Result<String, Error<E>> {
        let mut name = String::new();
        loop {
            (self.poll)().map_err(Error::Stop)?;
            let cp = if self.eat('\\') {
                if !self.eat('u') {
                    return Err(self.syntax(SyntaxError::InvalidCaptureGroupName));
                }
                self.unicode_escape(true)?
            } else {
                let (cp, next) = super::read(self.units, self.at, true)
                    .ok_or_else(|| self.syntax(SyntaxError::InvalidCaptureGroupName))?;
                self.at = next;
                cp
            };
            let Some(c) = char::from_u32(cp) else {
                return Err(self.syntax(SyntaxError::InvalidCaptureGroupName));
            };
            match c {
                '>' if !name.is_empty() => return Ok(name),
                '$' | '_' | 'A'..='Z' | 'a'..='z' | 'ª' | 'µ' | 'º' | 'À'..='Ö' | 'Ø'..='ö' | 'ø'..='ÿ' => {}
                '0'..='9' | '·' | '\u{200c}' | '\u{200d}' if !name.is_empty() => {}
                '\u{200c}' | '\u{200d}' => return Err(self.syntax(SyntaxError::InvalidCaptureGroupName)),
                _ if cp > 255 => return Err(Error::Unsupported(Feature::UnicodeCaptureIdentifier)),
                _ => return Err(self.syntax(SyntaxError::InvalidCaptureGroupName)),
            }
            name.push(c);
        }
    }

    fn capture(&mut self) -> Group {
        self.regex.captures += 1;
        self.emit(Op::Save(2 * self.regex.captures));
        Group::Capture(self.regex.captures)
    }

    fn group(&mut self) -> Result<Group, Error<E>> {
        if !self.eat('?') {
            return Ok(self.capture());
        }
        match self.peek() {
            Some(':') => {
                self.at += 1;
                Ok(Group::Plain)
            }
            Some(c @ ('=' | '!')) => {
                self.at += 1;
                Ok(Group::Look { entry: self.emit(Op::Skip), reg: self.registers(1), positive: c == '=' })
            }
            Some('<') => {
                self.at += 1;
                if matches!(self.peek(), Some('=' | '!')) {
                    return Err(Error::Unsupported(Feature::Lookbehind));
                }
                let name = self.capture_name()?;
                let next = self.regex.captures + 1;
                if let Some(&slot) = self.declared.get(&name) {
                    let indices = &mut self.regex.names[slot].1;
                    let previous = indices[indices.len() - 1];
                    let i = self.excluded.partition_point(|range| range.end <= previous);
                    if !self.excluded.get(i).is_some_and(|range| range.contains(&previous)) {
                        return Err(self.syntax(SyntaxError::DuplicateCaptureGroupName));
                    }
                    indices.push(next);
                } else {
                    self.declared.insert(name.clone(), self.regex.names.len());
                    self.regex.names.push((name, vec![next]));
                }
                Ok(self.capture())
            }
            Some('i' | 'm' | 's' | '-') => Err(Error::Unsupported(Feature::Modifiers)),
            _ => Err(self.syntax(SyntaxError::InvalidGroup)),
        }
    }

    fn atom(&mut self, c: char) -> Result<Op, Error<E>> {
        self.at += 1;
        Ok(match c {
            '^' => Op::Start,
            '$' => Op::End,
            '.' => Op::Dot,
            '[' => self.class()?,
            '?' | '*' | '+' => return Err(self.syntax(SyntaxError::NothingToRepeat)),
            '{' if self.interval()?.is_some() => return Err(self.syntax(SyntaxError::NothingToRepeat)),
            '{' | '}' | ']' if self.regex.flags.unicode => return Err(self.syntax(SyntaxError::LoneQuantifierBrackets)),
            '\\' => match self.peek() {
                Some(c @ ('b' | 'B')) => {
                    self.at += 1;
                    Op::Boundary(c == 'b')
                }
                Some('k') if self.regex.flags.unicode || self.has_names => {
                    self.at += 1;
                    if !self.eat('<') {
                        return Err(self.syntax(SyntaxError::InvalidNamedReference));
                    }
                    let name = self.capture_name()?;
                    self.references.push(name);
                    Op::NamedBackref(self.references.len() - 1)
                }
                Some('1'..='9') => {
                    let saved = self.at;
                    let id = self.decimal()?.expect("decimal digit");
                    if id <= self.total {
                        Op::Backref(id)
                    } else if self.regex.flags.unicode {
                        return Err(self.syntax(SyntaxError::InvalidEscape));
                    } else {
                        self.at = saved;
                        Op::One(self.escape(false)?)
                    }
                }
                _ => Op::One(self.escape(false)?),
            },
            _ => {
                self.at -= 1;
                Op::One(Member::literal(self.raw()?))
            }
        })
    }

    fn decimal(&mut self) -> Result<Option<usize>, Error<E>> {
        let mut number = None;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            (self.poll)().map_err(Error::Stop)?;
            number = Some(number.unwrap_or(0usize).saturating_mul(10).saturating_add(d as usize));
            self.at += 1;
        }
        Ok(number)
    }

    fn interval(&mut self) -> Result<Option<(usize, usize)>, Error<E>> {
        let saved = self.at;
        if let Some(min) = self.decimal()? {
            let max = if self.eat(',') { self.decimal()?.unwrap_or(usize::MAX) } else { min };
            if self.eat('}') {
                return Ok(Some((min, max)));
            }
        }
        self.at = saved;
        Ok(None)
    }

    fn quantify(&mut self, atom: usize, first_capture: usize, allowed: bool) -> Result<(), Error<E>> {
        let (min, max) = if self.eat('*') {
            (0, usize::MAX)
        } else if self.eat('+') {
            (1, usize::MAX)
        } else if self.eat('?') {
            (0, 1)
        } else if self.eat('{') {
            let Some(bounds) = self.interval()? else {
                if self.regex.flags.unicode {
                    return Err(self.syntax(SyntaxError::IncompleteQuantifier));
                }
                self.at -= 1;
                return Ok(());
            };
            bounds
        } else {
            return Ok(());
        };
        if !allowed {
            return Err(self.syntax(SyntaxError::InvalidQuantifier));
        }
        if min > max {
            return Err(self.syntax(SyntaxError::RangeOutOfOrder));
        }
        let lazy = self.eat('?');
        let reg = self.registers(2);
        let exit = self.emit(Op::Next { reg, min, target: atom + 1 }) + 1;
        let clear = first_capture * 2..(self.regex.captures + 1) * 2;
        self.regex.code[atom] = Op::Reset(reg);
        self.regex.code[atom + 1] = Op::Repeat { reg, min, max, lazy, exit };
        self.regex.code[atom + 2] = Op::Begin { reg, clear };
        Ok(())
    }

    fn class(&mut self) -> Result<Op, Error<E>> {
        let inverted = self.eat('^');
        let mut members = Vec::new();
        while !self.eat(']') {
            (self.poll)().map_err(Error::Stop)?;
            let left = self.class_member()?;
            if !self.eat('-') {
                members.push(left);
                continue;
            }
            if self.eat(']') {
                members.extend([left, Member::literal(45)]);
                break;
            }
            let right = self.class_member()?;
            if let (Member::Range(a, _), Member::Range(b, _)) = (left, right) {
                if a > b {
                    return Err(self.syntax(SyntaxError::OutOfOrderCharacterClass));
                }
                if self.regex.flags.ignore_case && a != b && b > 127 {
                    return Err(Error::Unsupported(Feature::NonAsciiCaseInsensitiveRange));
                }
                members.push(Member::Range(a, b));
            } else if self.regex.flags.unicode {
                return Err(self.syntax(SyntaxError::InvalidCharacterClass));
            } else {
                members.extend([left, Member::literal(45), right]);
            }
        }
        Ok(Op::Class(members, inverted))
    }

    fn class_member(&mut self) -> Result<Member, Error<E>> {
        if self.peek().is_none() {
            return Err(self.syntax(SyntaxError::UnterminatedCharacterClass));
        }
        if self.eat('\\') {
            self.escape(true)
        } else {
            Ok(Member::literal(self.raw()?))
        }
    }

    fn hex(&mut self, length: usize) -> Option<u32> {
        let saved = self.at;
        let mut value = 0;
        for _ in 0..length {
            let Some(d) = self.peek().and_then(|c| c.to_digit(16)) else {
                self.at = saved;
                return None;
            };
            value = value * 16 + d;
            self.at += 1;
        }
        Some(value)
    }

    fn unicode_escape(&mut self, unicode: bool) -> Result<u32, Error<E>> {
        if unicode && self.eat('{') {
            let start = self.at;
            let mut cp = 0;
            while let Some(d) = self.peek().and_then(|c| c.to_digit(16)) {
                (self.poll)().map_err(Error::Stop)?;
                cp = cp * 16 + d;
                if cp > 0x10ffff {
                    return Err(self.syntax(SyntaxError::InvalidUnicodeEscape));
                }
                self.at += 1;
            }
            if start == self.at || !self.eat('}') {
                return Err(self.syntax(SyntaxError::InvalidUnicodeEscape));
            }
            return Ok(cp);
        }
        let Some(first) = self.hex(4) else {
            return if unicode { Err(self.syntax(SyntaxError::InvalidUnicodeEscape)) } else { Ok('u' as u32) };
        };
        if unicode && (0xd800..=0xdbff).contains(&first) {
            let saved = self.at;
            if self.eat('\\') && self.eat('u') && let Some(second) = self.hex(4)
                && let Some(cp) = super::combine(first, second)
            {
                return Ok(cp);
            }
            self.at = saved;
        }
        Ok(first)
    }

    fn escape(&mut self, class: bool) -> Result<Member, Error<E>> {
        let unicode = self.regex.flags.unicode;
        let c = self.peek().ok_or_else(|| self.syntax(SyntaxError::EscapeAtEndOfPattern))?;
        self.at += 1;
        let value = match c {
            'd' | 'D' => return Ok(Member::Digit(c == 'd')),
            'w' | 'W' => return Ok(Member::Word(c == 'w')),
            's' | 'S' => return Ok(Member::Space(c == 's')),
            'b' if class => 8,
            't' => 9,
            'n' => 10,
            'v' => 11,
            'f' => 12,
            'r' => 13,
            '0' if !matches!(self.peek(), Some('0'..='9')) => 0,
            '0'..='7' if unicode => return Err(self.syntax(SyntaxError::InvalidDecimalEscape)),
            '0'..='7' => {
                let mut value = c as u32 - '0' as u32;
                for _ in 0..2 {
                    let Some(d) = self.peek().and_then(|ch| ch.to_digit(8)) else { break };
                    if value >= 32 {
                        break;
                    }
                    value = value * 8 + d;
                    self.at += 1;
                }
                value
            }
            'k' if self.has_names => return Err(self.syntax(SyntaxError::InvalidEscape)),
            'p' | 'P' if unicode => return Err(Error::Unsupported(Feature::UnicodePropertyEscape)),
            'c' => match self.peek() {
                Some(letter) if letter.is_ascii_alphabetic()
                    || (!unicode && class && (letter.is_ascii_digit() || letter == '_')) =>
                {
                    self.at += 1;
                    letter as u32 % 32
                }
                _ if unicode => return Err(self.syntax(SyntaxError::InvalidEscape)),
                _ => {
                    self.at -= 1;
                    '\\' as u32
                }
            },
            'x' => match self.hex(2) {
                Some(n) => n,
                None if unicode => return Err(self.syntax(SyntaxError::InvalidEscape)),
                None => 'x' as u32,
            },
            'u' => self.unicode_escape(unicode)?,
            '-' if class => '-' as u32,
            _ if unicode && !r"^$\.*+?()[]{}|/".contains(c) => return Err(self.syntax(SyntaxError::InvalidEscape)),
            _ => self.units[self.at - 1] as u32,
        };
        Ok(Member::literal(value))
    }
}
