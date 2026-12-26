//! Partial port of V8 src/regexp/regexp-flags.h: no Unicode sets or experimental engine.
//! Partial port of V8 src/regexp/regexp-bytecodes.h: interpreted instructions only.
//! Patterns and subjects are Latin-1 or UTF-16. All offsets count code units.
// Copyright 2021 the V8 project authors. All rights reserved.
// Copyright 2011 the V8 project authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
//!
//! When matching, supply the starting index and a callback to check for termination.
//! ```
//! use js_regexp::Regex;
//! # fn main() -> Result<(), js_regexp::Error<std::convert::Infallible>> {
//! let re = Regex::compile(b"(a+)b", b"y", 32, || Ok(()))?;
//! let result = re.exec(&[32u16, 97, 97, 98], 1, || Ok(()))?;
//! assert_eq!(result.and_then(|m| m.capture(1)), Some(1..3));
//! # Ok(())
//! # }
//! ```

use std::ops::Range;

mod parser;
mod interpreter;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxError {
    InvalidFlags,
    InvalidEscape,
    EscapeAtEndOfPattern,
    UnterminatedGroup,
    UnmatchedParen,
    InvalidGroup,
    NothingToRepeat,
    LoneQuantifierBrackets,
    IncompleteQuantifier,
    InvalidQuantifier,
    RangeOutOfOrder,
    OutOfOrderCharacterClass,
    InvalidCharacterClass,
    UnterminatedCharacterClass,
    InvalidUnicodeEscape,
    InvalidDecimalEscape,
    InvalidCaptureGroupName,
    DuplicateCaptureGroupName,
    InvalidNamedReference,
    InvalidNamedCaptureReference,
}

impl SyntaxError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidFlags => "Invalid regular expression flags",
            Self::InvalidEscape => "Invalid escape",
            Self::EscapeAtEndOfPattern => "\\ at end of pattern",
            Self::UnterminatedGroup => "Unterminated group",
            Self::UnmatchedParen => "Unmatched ')'",
            Self::InvalidGroup => "Invalid group",
            Self::NothingToRepeat => "Nothing to repeat",
            Self::LoneQuantifierBrackets => "Lone quantifier brackets",
            Self::IncompleteQuantifier => "Incomplete quantifier",
            Self::InvalidQuantifier => "Invalid quantifier",
            Self::RangeOutOfOrder => "numbers out of order in {} quantifier",
            Self::OutOfOrderCharacterClass => "Range out of order in character class",
            Self::InvalidCharacterClass => "Invalid character class",
            Self::UnterminatedCharacterClass => "Unterminated character class",
            Self::InvalidUnicodeEscape => "Invalid Unicode escape",
            Self::InvalidDecimalEscape => "Invalid decimal escape",
            Self::InvalidCaptureGroupName => "Invalid capture group name",
            Self::DuplicateCaptureGroupName => "Duplicate capture group name",
            Self::InvalidNamedReference => "Invalid named reference",
            Self::InvalidNamedCaptureReference => "Invalid named capture referenced",
        }
    }
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    UnicodeSets,
    UnicodeCaseFolding,
    Lookbehind,
    UnicodeCaptureIdentifier,
    Modifiers,
    NonAsciiCaseInsensitiveRange,
    UnicodePropertyEscape,
}

impl Feature {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnicodeSets => "RegExp Unicode sets",
            Self::UnicodeCaseFolding => "RegExp Unicode case folding",
            Self::Lookbehind => "RegExp lookbehind",
            Self::UnicodeCaptureIdentifier => "RegExp Unicode capture identifier",
            Self::Modifiers => "RegExp modifiers",
            Self::NonAsciiCaseInsensitiveRange => "RegExp non-ASCII case insensitive range",
            Self::UnicodePropertyEscape => "RegExp Unicode property escape",
        }
    }
}

impl std::fmt::Display for Feature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    PatternLength,
    NestingDepth,
    ExecutionSteps,
    SavedRegisters,
    BacktrackStack,
}

impl Limit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PatternLength => "RegExp pattern length",
            Self::NestingDepth => "RegExp nesting depth",
            Self::ExecutionSteps => "RegExp execution steps",
            Self::SavedRegisters => "RegExp saved registers",
            Self::BacktrackStack => "RegExp backtrack stack",
        }
    }
}

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Syntax { offset: usize, reason: SyntaxError },
    Unsupported(Feature),
    Limit(Limit),
    Stop(E),
}

impl<E: std::fmt::Display> std::fmt::Display for Error<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax { offset, reason } => write!(f, "{reason} at offset {offset}"),
            Self::Unsupported(feature) => write!(f, "unsupported {feature}"),
            Self::Limit(limit) => write!(f, "{limit} exceeded"),
            Self::Stop(error) => write!(f, "RegExp stopped by embedder ({error})"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stop(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Default, Debug)]
struct Flags {
    unicode: bool,
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
    sticky: bool,
}

impl Flags {
    fn parse<T: Copy + Into<u16>, E>(flags: &[T]) -> Result<Self, Error<E>> {
        let mut seen = [false; 128];
        for (offset, &unit) in flags.iter().enumerate() {
            let u = unit.into() as usize;
            if u >= seen.len() || !b"dgimsuvy".contains(&(u as u8)) || seen[u]
                || (u == b'u' as usize && seen[b'v' as usize])
                || (u == b'v' as usize && seen[b'u' as usize])
            {
                return Err(Error::Syntax { offset, reason: SyntaxError::InvalidFlags });
            }
            seen[u] = true;
        }
        let has = |c: u8| seen[c as usize];
        if has(b'v') {
            return Err(Error::Unsupported(Feature::UnicodeSets));
        }
        if has(b'u') && has(b'i') {
            return Err(Error::Unsupported(Feature::UnicodeCaseFolding));
        }
        Ok(Self {
            unicode: has(b'u'),
            ignore_case: has(b'i'),
            multiline: has(b'm'),
            dot_all: has(b's'),
            sticky: has(b'y'),
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum Member {
    Range(u32, u32),
    Digit(bool),
    Space(bool),
    Word(bool),
}

impl Member {
    fn literal(c: u32) -> Self {
        Self::Range(c, c)
    }
}

#[derive(Debug)]
enum Op {
    Skip,
    Split(usize),
    Jump(usize),
    Save(usize),
    Backref(usize),
    NamedBackref(usize),
    Look(usize, usize),
    EndLook(usize, bool),
    Fail,
    Reset(usize),
    Repeat { reg: usize, min: usize, max: usize, lazy: bool, exit: usize },
    Begin { reg: usize, clear: Range<usize> },
    Next { reg: usize, min: usize, target: usize },
    Start,
    End,
    Boundary(bool),
    Dot,
    One(Member),
    Class(Vec<Member>, bool),
    Accept,
}

#[derive(Debug)]
pub struct Regex {
    flags: Flags,
    code: Vec<Op>,
    captures: usize,
    names: Vec<(String, Vec<usize>)>,
    temporaries: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    registers: Vec<Option<usize>>,
}

impl Match {
    /// Zero is the entire match. Absent groups and invalid indices return None.
    pub fn capture(&self, index: usize) -> Option<Range<usize>> {
        let slot = index.checked_mul(2)?;
        Some((*self.registers.get(slot)?)?..(*self.registers.get(slot + 1)?)?)
    }
}

impl Regex {
    /// Names in declaration order and their one-based capture indices.
    /// Only one alternative can participate for each name in a match.
    pub fn named_captures(&self) -> impl Iterator<Item = (&str, &[usize])> {
        self.names.iter().map(|(name, ids)| (name.as_str(), ids.as_slice()))
    }

    /// Number of capturing groups, excluding the whole match.
    pub fn capture_count(&self) -> usize {
        self.captures
    }

    /// The depth limit counts nested parentheses. Poll errors propagate as Stop.
    ///
    /// # Errors
    /// Reports invalid syntax, unsupported features, patterns over 65,536 units,
    /// excessive nesting, or a stop from the callback.
    pub fn compile<T: Copy + Into<u16>, F: Copy + Into<u16>, E>(
        pattern: &[T], flags: &[F], depth_limit: usize, mut poll: impl FnMut() -> Result<(), E>,
    ) -> Result<Self, Error<E>> {
        poll().map_err(Error::Stop)?;
        let flags = Flags::parse(flags)?;
        if pattern.len() > 65_536 {
            return Err(Error::Limit(Limit::PatternLength));
        }
        let mut units = Vec::with_capacity(pattern.len());
        for chunk in pattern.chunks(256) {
            poll().map_err(Error::Stop)?;
            units.extend(chunk.iter().copied().map(Into::into));
        }
        parser::compile(&units, flags, depth_limit, poll)
    }

    /// Search from start, trying only that position for sticky regexps.
    /// Callers manage lastIndex and advancement after an empty global match.
    ///
    /// # Errors
    /// Returns a callback stop or a limit on steps, backtracking or saved registers.
    pub fn exec<T: Copy + Into<u16>, E>(
        &self, input: &[T], start: usize, poll: impl FnMut() -> Result<(), E>,
    ) -> Result<Option<Match>, Error<E>> {
        interpreter::search(self, input, start, poll)
    }
}

fn read<T: Copy + Into<u16>>(units: &[T], at: usize, unicode: bool) -> Option<(u32, usize)> {
    let lead = units.get(at).copied()?.into() as u32;
    if unicode && (0xd800..=0xdbff).contains(&lead)
        && let Some(&trail) = units.get(at + 1)
        && let Some(cp) = combine(lead, trail.into() as u32)
    {
        return Some((cp, at + 2));
    }
    Some((lead, at + 1))
}

fn combine(lead: u32, trail: u32) -> Option<u32> {
    if (0xd800..=0xdbff).contains(&lead) && (0xdc00..=0xdfff).contains(&trail) {
        Some(0x10000 + ((lead - 0xd800) << 10) + trail - 0xdc00)
    } else {
        None
    }
}
