//! Partial port of V8 src/regexp/regexp-interpreter.cc: forward matching with an explicit backtrack stack.
//! Partial port of V8 src/regexp/regexp-macro-assembler.cc: non-Unicode case canonicalization.
//! Partial port of V8 src/regexp/regexp-compiler.cc: Unicode backreference boundary check.
// Copyright 2011 the V8 project authors. All rights reserved.
// Copyright 2012 the V8 project authors. All rights reserved.
// Copyright 2019 the V8 project authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::{Error, Limit, Match, Member, Op, Regex};

fn line(c: u32) -> bool {
    matches!(c, 10 | 13 | 0x2028 | 0x2029)
}

fn word(c: u32) -> bool {
    matches!(c, 48..=57 | 65..=90 | 95 | 97..=122)
}

fn space(c: u32) -> bool {
    matches!(c, 9..=13 | 32 | 160 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 |
        0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn canonical(c: u32) -> u32 {
    if let Some(ch) = char::from_u32(c) {
        let mut upper = ch.to_uppercase();
        if let Some(first) = upper.next() && upper.next().is_none() && (ch.is_ascii() || !first.is_ascii()) {
            return first as u32;
        }
    }
    c
}

fn same(a: u32, b: u32, insensitive: bool) -> bool {
    a == b || (insensitive && canonical(a) == canonical(b))
}

impl Member {
    fn matches(self, c: u32, insensitive: bool) -> bool {
        match self {
            Self::Digit(positive) => (48..=57).contains(&c) == positive,
            Self::Space(positive) => space(c) == positive,
            Self::Word(positive) => word(c) == positive,
            Self::Range(lo, hi) if lo == hi => same(lo, c, insensitive),
            Self::Range(lo, hi) => {
                let range = lo..=hi;
                range.contains(&c) || (insensitive && c <= 127 && (c as u8).is_ascii_alphabetic()
                    && range.contains(&(c ^ 32)))
            }
        }
    }
}

struct Choice {
    pc: usize,
    pos: usize,
    saved: usize,
}

struct Machine<P> {
    poll: P,
    remaining: usize,
    registers: Vec<Option<usize>>,
    undo: Vec<(usize, Option<usize>)>,
    choices: Vec<Choice>,
}

impl<E, P: FnMut() -> Result<(), E>> Machine<P> {
    fn step(&mut self) -> Result<(), Error<E>> {
        if self.remaining.is_multiple_of(256) {
            (self.poll)().map_err(Error::Stop)?;
        }
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::Limit(Limit::ExecutionSteps))?;
        Ok(())
    }

    fn save(&mut self, slot: usize, value: Option<usize>) -> Result<(), Error<E>> {
        let old = &mut self.registers[slot];
        if *old != value {
            if self.undo.len() >= 262_144 {
                return Err(Error::Limit(Limit::SavedRegisters));
            }
            self.undo.push((slot, *old));
            *old = value;
        }
        Ok(())
    }

    fn split(&mut self, pc: usize, pos: usize) -> Result<(), Error<E>> {
        if self.choices.len() >= 131_072 {
            return Err(Error::Limit(Limit::BacktrackStack));
        }
        self.choices.push(Choice { pc, pos, saved: self.undo.len() });
        Ok(())
    }

    fn restore(&mut self, saved: usize) -> Result<(), Error<E>> {
        while self.undo.len() > saved {
            self.step()?;
            if let Some((slot, old)) = self.undo.pop() {
                self.registers[slot] = old;
            }
        }
        Ok(())
    }

    fn run<T: Copy + Into<u16>>(
        &mut self, regex: &Regex, input: &[T], mut pos: usize, base: usize,
    ) -> Result<Option<usize>, Error<E>> {
        let flags = &regex.flags;
        let unit = |at| input.get(at).copied().map(|u: T| u.into() as u32);
        let mut pc = 0;
        loop {
            self.step()?;
            let op = &regex.code[pc];
            pc += 1;
            let matched = match *op {
                Op::Accept => return Ok(Some(pos)),
                Op::Skip => continue,
                Op::Fail => false,
                Op::Jump(target) => {
                    pc = target;
                    continue;
                }
                Op::Split(target) => {
                    self.split(target, pos)?;
                    continue;
                }
                Op::Save(slot) => {
                    self.save(slot, Some(pos))?;
                    continue;
                }
                Op::Look(reg, fallback) => {
                    self.save(base + reg, Some(self.choices.len()))?;
                    self.split(fallback, pos)?;
                    continue;
                }
                Op::EndLook(reg, positive) => {
                    let depth = self.registers[base + reg].expect("lookahead entry");
                    pos = self.choices[depth].pos;
                    self.choices.truncate(depth);
                    if positive {
                        pc += 1;
                        continue;
                    }
                    false
                }
                Op::Reset(reg) => {
                    self.save(base + reg, Some(0))?;
                    continue;
                }
                Op::Repeat { reg, min, max, lazy, exit } => {
                    let count = self.registers[base + reg].expect("repeat counter");
                    if count >= max {
                        pc = exit;
                    } else if count >= min {
                        if lazy {
                            self.split(pc, pos)?;
                            pc = exit;
                        } else {
                            self.split(exit, pos)?;
                        }
                    }
                    continue;
                }
                Op::Begin { reg, ref clear } => {
                    self.save(base + reg + 1, Some(pos))?;
                    for slot in clear.clone() {
                        self.step()?;
                        self.save(slot, None)?;
                    }
                    continue;
                }
                Op::Next { reg, min, target } => {
                    let count = self.registers[base + reg].expect("repeat counter");
                    if count < min || self.registers[base + reg + 1] != Some(pos) {
                        self.save(base + reg, Some(count + 1))?;
                        pc = target;
                        continue;
                    }
                    false
                }
                Op::Backref(ref id) | Op::NamedBackref(ref id) => {
                    let ids = if matches!(op, Op::NamedBackref(_)) {
                        regex.names[*id].1.as_slice()
                    } else {
                        std::slice::from_ref(id)
                    };
                    let mut equal = true;
                    for &group in ids {
                        self.step()?;
                        let (Some(start), Some(end)) = (self.registers[group * 2], self.registers[group * 2 + 1]) else {
                            continue;
                        };
                        for &u in &input[start..end] {
                            self.step()?;
                            if !unit(pos).is_some_and(|v| same(u.into() as u32, v, flags.ignore_case)) {
                                equal = false;
                                break;
                            }
                            pos += 1;
                        }
                        break;
                    }
                    equal && !(flags.unicode && inside_surrogate_pair(input, pos))
                }
                Op::Start => pos == 0 || (flags.multiline && unit(pos - 1).is_some_and(line)),
                Op::End => pos == input.len() || (flags.multiline && unit(pos).is_some_and(line)),
                Op::Boundary(positive) => {
                    let left = pos > 0 && unit(pos - 1).is_some_and(word);
                    (left != unit(pos).is_some_and(word)) == positive
                }
                Op::Dot | Op::One(_) | Op::Class(..) => {
                    if let Some((c, next)) = super::read(input, pos, flags.unicode) {
                        pos = next;
                        match op {
                            Op::Dot => flags.dot_all || !line(c),
                            Op::One(member) => member.matches(c, flags.ignore_case),
                            Op::Class(members, inverted) => {
                                let mut found = false;
                                for &member in members {
                                    self.step()?;
                                    if member.matches(c, flags.ignore_case) {
                                        found = true;
                                        break;
                                    }
                                }
                                found != *inverted
                            }
                            _ => unreachable!(),
                        }
                    } else {
                        false
                    }
                }
            };
            if !matched {
                let Some(choice) = self.choices.pop() else {
                    self.restore(0)?;
                    return Ok(None);
                };
                self.restore(choice.saved)?;
                pc = choice.pc;
                pos = choice.pos;
            }
        }
    }
}

fn inside_surrogate_pair<T: Copy + Into<u16>>(input: &[T], pos: usize) -> bool {
    pos > 0 && super::read(input, pos - 1, true).is_some_and(|(_, end)| end > pos)
}

pub(super) fn search<T: Copy + Into<u16>, E>(
    regex: &Regex, input: &[T], mut start: usize, mut poll: impl FnMut() -> Result<(), E>,
) -> Result<Option<Match>, Error<E>> {
    poll().map_err(Error::Stop)?;
    if start > input.len() {
        return Ok(None);
    }
    let base = 2 * (regex.captures + 1);
    let mut machine = Machine {
        poll,
        remaining: 8_388_608,
        registers: vec![None; base + regex.temporaries],
        undo: Vec::new(),
        choices: Vec::new(),
    };
    if regex.flags.unicode && inside_surrogate_pair(input, start) {
        start -= 1;
    }
    loop {
        if let Some(end) = machine.run(regex, input, start, base)? {
            machine.registers.truncate(base);
            machine.registers[0] = Some(start);
            machine.registers[1] = Some(end);
            return Ok(Some(Match { registers: machine.registers }));
        }
        if regex.flags.sticky || start == input.len() {
            return Ok(None);
        }
        start = super::read(input, start, regex.flags.unicode).expect("position before end").1;
    }
}
