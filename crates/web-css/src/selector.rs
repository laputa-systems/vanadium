use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Error, Index, Result};

use crate::syntax;
use SelectorError::Invalid;

/// A syntax error or a failure to process a selector within the supported bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectorError {
    /// The selector is invalid in this grammar.
    Invalid,
    /// A feature is unsupported or a resource limit was reached.
    Failed(Error),
}

impl std::fmt::Display for SelectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Invalid => f.write_str("invalid CSS selector"),
            Self::Failed(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SelectorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Invalid => None,
            Self::Failed(error) => Some(error),
        }
    }
}

impl From<Error> for SelectorError {
    fn from(error: Error) -> Self { Self::Failed(error) }
}

pub(super) type Parsed<T> = std::result::Result<T, SelectorError>;

#[derive(Debug)]
enum Logical { Is, Where, Not }

#[derive(Debug)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attribute(String, Comparison),
    Structural(Structural),
    Alternatives(Logical, Buf<Selector>),
}

#[derive(Debug)]
enum Operator { Equal, Word, Dash, Prefix, Suffix, Contains }

#[derive(Debug)]
enum Comparison {
    Present,
    Value { op: Operator, value: String, insensitive: bool },
}

// HTML §4.16.2 defines the default independently of whether an attribute
// affects this element. Explicit selector flags take priority.
fn html_insensitive(name: &str) -> bool {
    matches!(name,
        "accept" | "accept-charset" | "align" | "alink" | "axis" | "bgcolor" | "charset"
        | "checked" | "clear" | "codetype" | "color" | "compact" | "declare" | "defer"
        | "dir" | "direction" | "disabled" | "enctype" | "face" | "frame" | "hreflang"
        | "http-equiv" | "lang" | "language" | "link" | "media" | "method" | "multiple"
        | "nohref" | "noresize" | "noshade" | "nowrap" | "readonly" | "rel" | "rev"
        | "rules" | "scope" | "scrolling" | "selected" | "shape" | "target" | "text"
        | "type" | "valign" | "valuetype" | "vlink")
}

fn attribute_value(input: &mut &str) -> Parsed<String> {
    let Some(quote @ ('\'' | '"')) = input.chars().next() else { return ident(input) };
    let mut text = String::new();
    let mut chars = input[1..].chars();
    while let Some(c) = chars.next() {
        if c == quote {
            *input = chars.as_str();
            return Ok(text);
        }
        if text.len() + c.len_utf8() > 1024 { return Err(Limit.into()); }
        match c {
            '\\' => match chars.next() {
                Some(escaped @ ('\\' | '\'' | '"')) => text.push(escaped),
                _ => return Err(Unsupported("CSS attribute escape").into()),
            },
            '\0' => return Err(Unsupported("CSS attribute string").into()),
            '\n' | '\r' | '\x0c' => return Err(Invalid),
            _ => text.push(c),
        }
    }
    Err(Invalid)
}

impl Comparison {
    fn parse(input: &mut &str) -> Parsed<Test> {
        *input = input.trim_ascii_start();
        if input.starts_with(['|', '*']) { return Err(Unsupported("CSS attribute namespace").into()); }
        let name = ident(input)?.to_ascii_lowercase();
        if input.starts_with('|') && !input.starts_with("|=") {
            return Err(Unsupported("CSS attribute namespace").into());
        }
        *input = input.trim_ascii_start();
        if let Some(rest) = input.strip_prefix(']') {
            *input = rest;
            return Ok(Test::Attribute(name, Self::Present));
        }
        let (op, rest) = [
            ("=", Operator::Equal), ("~=", Operator::Word), ("|=", Operator::Dash),
            ("^=", Operator::Prefix), ("$=", Operator::Suffix), ("*=", Operator::Contains),
        ].into_iter().find_map(|(prefix, op)| input.strip_prefix(prefix).map(|rest| (op, rest)))
            .ok_or(Invalid)?;
        *input = rest.trim_ascii_start();
        let value = attribute_value(input)?;
        *input = input.trim_ascii_start();
        let insensitive = match input.as_bytes().first() {
            Some(b']') => html_insensitive(&name),
            Some(flag @ (b'i' | b'I' | b's' | b'S')) => {
                let insensitive = flag.eq_ignore_ascii_case(&b'i');
                *input = input[1..].trim_ascii_start();
                insensitive
            }
            _ => return Err(Invalid),
        };
        *input = input.strip_prefix(']').ok_or(Invalid)?;
        Ok(Test::Attribute(name, Self::Value { op, value, insensitive }))
    }

    fn matches(&self, actual: Option<&str>, budget: &mut usize) -> Result<bool> {
        let Some(actual) = actual else { return Ok(false) };
        let Self::Value { op, value, insensitive } = self else { return Ok(true) };
        charge(budget, actual.len() + value.len())?;
        let text = actual.as_bytes();
        let needle = value.as_bytes();
        let equal = |part: &[u8]| {
            if *insensitive { part.eq_ignore_ascii_case(needle) } else { part == needle }
        };
        Ok(match op {
            Operator::Equal => equal(text),
            Operator::Word => actual.split_ascii_whitespace().any(|word| equal(word.as_bytes())),
            Operator::Dash => equal(text) || (text.get(needle.len()) == Some(&b'-') && equal(&text[..needle.len()])),
            _ if needle.is_empty() || needle.len() > text.len() => false,
            Operator::Prefix => equal(&text[..needle.len()]),
            Operator::Suffix => equal(&text[text.len() - needle.len()..]),
            Operator::Contains => {
                for part in text.windows(needle.len()) {
                    charge(budget, needle.len())?;
                    if equal(part) { return Ok(true); }
                }
                false
            }
        })
    }
}

/// An+B uses a non-negative n. Widen before subtracting so negative offsets
/// and the most negative supported coefficient remain ordinary arithmetic.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Formula { a: i32, b: i32 }

impl Formula {
    const FIRST: Self = Self { a: 0, b: 1 };

    fn parse(source: &str) -> Parsed<Self> {
        if source.len() > 128 { return Err(Limit.into()); }
        if source.split_ascii_whitespace().skip(1).any(|word| word.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("of"))) {
            return Err(Unsupported("CSS filtered sibling position").into());
        }
        let integer_error = |error: std::num::ParseIntError| match error.kind() {
            std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow => {
                Unsupported("CSS An+B coefficient").into()
            }
            _ => Invalid,
        };
        let text = source.trim_ascii();
        if text.eq_ignore_ascii_case("even") { return Ok(Self { a: 2, b: 0 }); }
        if text.eq_ignore_ascii_case("odd") { return Ok(Self { a: 2, b: 1 }); }
        let Some((prefix, tail)) = text.split_once(['n', 'N']) else {
            return Ok(Self { a: 0, b: text.parse().map_err(integer_error)? });
        };
        let a = match prefix {
            "" | "+" => 1,
            "-" => -1,
            _ => prefix.parse().map_err(integer_error)?,
        };
        let tail = tail.trim_ascii_start();
        if tail.is_empty() { return Ok(Self { a, b: 0 }); }
        let sign = match tail.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return Err(Invalid),
        };
        let digits = tail[1..].trim_ascii_start();
        if !digits.bytes().all(|b| b.is_ascii_digit()) { return Err(Invalid); }
        let magnitude = digits.parse::<i64>().map_err(integer_error)?;
        Ok(Self { a, b: i32::try_from(sign * magnitude).map_err(|_| Unsupported("CSS An+B coefficient"))? })
    }

    fn matches(self, position: usize) -> bool {
        let offset = position as i64 - i64::from(self.b);
        let step = i64::from(self.a);
        offset == 0 || (step != 0 && offset % step == 0 && offset / step > 0)
    }
}

#[derive(Debug)]
enum Structural {
    Root,
    Scope,
    Empty,
    Only { of_type: bool },
    Nth { of_type: bool, reverse: bool, formula: Formula },
}

impl Structural {
    fn parse(name: &str, input: &mut &str) -> Parsed<Self> {
        let of_type = name.ends_with("-of-type");
        match name {
            "root" => Ok(Self::Root),
            "scope" => Ok(Self::Scope),
            "empty" => Ok(Self::Empty),
            "only-child" | "only-of-type" => Ok(Self::Only { of_type }),
            "first-child" | "last-child" | "first-of-type" | "last-of-type" => {
                Ok(Self::Nth { of_type, reverse: name.starts_with("last"), formula: Formula::FIRST })
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let (body, rest) = input.strip_prefix('(').and_then(|s| s.split_once(')'))
                    .ok_or(Invalid)?;
                *input = rest;
                Ok(Self::Nth { of_type, reverse: name.starts_with("nth-last"), formula: Formula::parse(body)? })
            }
            "active-view-transition" | "active-view-transition-type" | "has-slotted" | "heading"
            | "interest-source" | "interest-target" | "target-current" | "target-before" | "target-after"
            | "active" | "any-link" | "autofill" | "blank" | "buffering" | "checked" | "current"
            | "default" | "defined" | "dir" | "disabled" | "enabled" | "focus" | "focus-visible"
            | "focus-within" | "fullscreen" | "future" | "has" | "host" | "host-context" | "hover"
            | "in-range" | "indeterminate" | "invalid" | "lang" | "link" | "local-link" | "modal"
            | "muted" | "open" | "optional" | "out-of-range" | "past" | "paused" | "picture-in-picture"
            | "placeholder-shown" | "playing" | "popover-open" | "read-only" | "read-write" | "required"
            | "seeking" | "stalled" | "state" | "target" | "target-within" | "user-invalid" | "user-valid"
            | "valid" | "visited" | "volume-locked" => Err(Unsupported("CSS pseudo-class").into()),
            _ if name.starts_with('-') => Err(Unsupported("vendor CSS pseudo-class").into()),
            _ => Err(Invalid),
        }
    }

    fn matches(&self, tree: &Index, number: usize, tag: &str, scope: usize, budget: &mut usize) -> Result<bool> {
        let parent = tree.node(number)?.parent().filter(|&p| p < number).ok_or(Limit)?;
        if matches!(self, Self::Root) { return Ok(parent == 0); }
        if matches!(self, Self::Scope) { return Ok(if scope == 0 { parent == 0 } else { number == scope }); }
        let container = if matches!(self, Self::Empty) { number } else { parent };
        let end = tree.node(container)?.end();
        if end <= number || end > tree.count() { return Err(Limit); }
        self.scan(container + 1..end, number, tag, budget, |i| {
            let node = tree.node(i)?;
            Ok((node.end(), node.data()))
        })
    }

    // The DOM index is preorder. Skip entire subtrees in one step. For
    // positional tests count only element siblings on the needed side.
    fn scan<D: std::ops::Deref<Target = Data>>(
        &self,
        mut children: std::ops::Range<usize>,
        number: usize,
        tag: &str,
        budget: &mut usize,
        mut child: impl FnMut(usize) -> Result<(usize, D)>,
    ) -> Result<bool> {
        if matches!(self, Self::Nth { reverse: true, .. }) { children.start = number; }
        let mut count = 0;
        while children.start < children.end {
            charge(budget, 16)?;
            let i = children.start;
            let (next, data) = child(i)?;
            if next <= i || next > children.end { return Err(Limit); }
            children.start = next;
            if matches!(self, Self::Empty) {
                if matches!(&*data, Data::Element(_)) || matches!(&*data, Data::Text(t) if !t.is_empty()) {
                    return Ok(false);
                }
                continue;
            }
            let Data::Element(element) = &*data else { continue };
            if matches!(self, Self::Nth { of_type: true, .. } | Self::Only { of_type: true }) {
                charge(budget, tag.len())?;
                if element.tag != tag { continue; }
            }
            count += 1;
            match self {
                Self::Only { .. } if i != number => return Ok(false),
                Self::Nth { reverse: false, formula, .. } if i == number => return Ok(formula.matches(count)),
                Self::Nth { formula, .. } if *formula == Formula::FIRST && count > 1 => return Ok(false),
                _ => {}
            }
        }
        match self {
            Self::Empty => Ok(true),
            Self::Only { .. } => Ok(count == 1),
            Self::Nth { reverse: true, formula, .. } => Ok(formula.matches(count)),
            _ => Err(Limit),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    Descendant,
    Child,
    Adjacent,
    Subsequent,
}

#[derive(Debug)]
struct Compound {
    relation: Relation,
    tests: Buf<Test>,
}

#[derive(Debug)]
pub(super) struct Selector {
    pub specificity: [u8; 3],
    chain: Buf<Compound>,
}

pub(super) fn charge(budget: &mut usize, amount: usize) -> Result<()> {
    *budget = budget.checked_sub(amount).ok_or(Limit)?;
    Ok(())
}

fn ident(input: &mut &str) -> Parsed<String> {
    let len = input.find(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .unwrap_or(input.len());
    if len > 128 { return Err(Limit.into()); }
    let start = input.strip_prefix('-').unwrap_or(input);
    if len == 0 || &input[..len] == "-" || start.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(Invalid);
    }
    let result = input[..len].into();
    *input = &input[len..];
    Ok(result)
}

// The parser appends in preorder. The node just before a sibling may be
// deep in its predecessor's subtree, even while their parent is still open.
fn previous_element(
    number: usize,
    parent: usize,
    budget: &mut usize,
    mut lookup: impl FnMut(usize) -> Result<(usize, bool)>,
) -> Result<Option<usize>> {
    let mut cursor = number.checked_sub(1).ok_or(Limit)?;
    while cursor > parent {
        charge(budget, 16)?;
        let (above, element) = lookup(cursor)?;
        if above < parent || above >= cursor { return Err(Limit); }
        if above > parent {
            cursor = above;
        } else if element {
            return Ok(Some(cursor));
        } else {
            cursor -= 1;
        }
    }
    Ok(None)
}

impl Selector {
    pub fn parse(input: &str) -> Parsed<Self> {
        if input.len() > 4096 { return Err(Limit.into()); }
        Self::parse_nested(input, 0, &mut 64)
    }

    fn parse_nested(mut input: &str, depth: usize, remaining: &mut usize) -> Parsed<Self> {
        let mut chain = Buf::new();
        let mut specificity = [0u8; 3];
        let mut relation = Relation::Descendant;
        loop {
            if chain.as_slice().len() >= 16 { return Err(Limit.into()); }
            let mut tests = Buf::new();
            if input.starts_with(['&', '|']) { return Err(Unsupported("CSS nesting or namespace").into()); }
            if let Some(tail) = input.strip_prefix('*') {
                input = tail;
            } else if !input.starts_with(['.', '#', '[', ':']) {
                tests.push(Test::Tag(ident(&mut input)?.to_ascii_lowercase()));
                specificity[2] = specificity[2].checked_add(1).ok_or(Limit)?;
            }
            while let Some(prefix @ ('.' | '#' | '[' | ':')) = input.chars().next() {
                if tests.as_slice().len() >= 12 { return Err(Limit.into()); }
                input = &input[1..];
                let (test, weight) = match prefix {
                    '#' => (Test::Id(ident(&mut input)?), [1, 0, 0]),
                    '.' => (Test::Class(ident(&mut input)?), [0, 1, 0]),
                    '[' => (Comparison::parse(&mut input)?, [0, 1, 0]),
                    _ => Self::pseudo(&mut input, depth, remaining)?,
                };
                for (total, increment) in specificity.iter_mut().zip(weight) {
                    *total = total.checked_add(increment).ok_or(Limit)?;
                }
                tests.push(test);
            }
            chain.push(Compound { relation, tests });
            if input.is_empty() { break; }
            let tail = input.trim_ascii_start();
            relation = match tail.as_bytes().first() {
                Some(b'>') => Relation::Child,
                Some(b'+') => Relation::Adjacent,
                Some(b'~') => Relation::Subsequent,
                Some(b'|' | b'&') => return Err(Unsupported("CSS combinator").into()),
                _ if tail.len() == input.len() => return Err(Invalid),
                _ => Relation::Descendant,
            };
            input = if relation == Relation::Descendant { tail } else { tail[1..].trim_ascii_start() };
        }
        Ok(Self { chain, specificity })
    }

    fn pseudo(input: &mut &str, depth: usize, remaining: &mut usize) -> Parsed<(Test, [u8; 3])> {
        let double = input.starts_with(':');
        if double { *input = &input[1..]; }
        let name = ident(input)?.to_ascii_lowercase();
        let legacy = matches!(name.as_str(), "before" | "after" | "first-line" | "first-letter");
        if double || legacy {
            if depth != 0 { return Err(Invalid); }
            if legacy || name.starts_with('-') || matches!(name.as_str(),
                "backdrop" | "checkmark" | "column" | "cue" | "cue-region" | "details-content"
                | "file-selector-button" | "grammar-error" | "highlight" | "marker" | "part"
                | "picker" | "picker-icon" | "placeholder" | "scroll-button" | "scroll-marker"
                | "scroll-marker-group" | "search-text" | "selection" | "slotted" | "spelling-error"
                | "target-text" | "view-transition" | "view-transition-group" | "view-transition-group-children"
                | "view-transition-image-pair" | "view-transition-new" | "view-transition-old"
            ) {
                return Err(Unsupported("CSS pseudo-element").into());
            }
            return Err(Invalid);
        }
        let function = match name.as_str() {
            "is" => Logical::Is,
            "where" => Logical::Where,
            "not" => Logical::Not,
            _ => return Ok((Test::Structural(Structural::parse(&name, input)?), [0, 1, 0])),
        };
        if depth >= 16 { return Err(Limit.into()); }
        let mut list = input.strip_prefix('(').ok_or(Invalid)?;
        let mut selectors = Buf::new();
        let mut weight = [0; 3];
        loop {
            charge(remaining, 1)?;
            let (part, tail) = syntax::selector_part(list)?;
            match Self::parse_nested(part, depth + 1, remaining) {
                Ok(selector) => {
                    weight = weight.max(selector.specificity);
                    selectors.push(selector);
                }
                Err(Invalid) if !matches!(function, Logical::Not) => {}
                Err(error) => return Err(error),
            }
            if let Some(rest) = tail.strip_prefix(')') {
                *input = rest;
                break;
            }
            list = tail.strip_prefix(',').ok_or(Invalid)?;
        }
        if matches!(function, Logical::Where) { weight = [0; 3]; }
        Ok((Test::Alternatives(function, selectors), weight))
    }

    pub fn matches(&self, tree: &Index, mut number: usize, scope: usize, budget: &mut usize) -> Result<bool> {
        let chain = self.chain.as_slice();
        // Each bit identifies a compound to test. All preceding siblings
        // share a parent, so their pending ancestor searches can be merged.
        let mut active = 1u16 << (chain.len() - 1);
        let mut up = 0;
        while number != 0 && active != 0 {
            let node = tree.node(number)?;
            let parent = node.parent().filter(|&p| p < number).ok_or(Limit)?;
            let data = node.data();
            let Data::Element(element) = &*data else { return Ok(false) };
            let mut left = 0;
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                active &= active - 1;
                if let Some(right) = chain.get(i + 1) {
                    match right.relation {
                        Relation::Descendant => up |= 1 << i,
                        Relation::Subsequent => left |= 1 << i,
                        Relation::Child | Relation::Adjacent => {}
                    }
                }
                if chain[i].matches(tree, number, element, scope, budget)? {
                    if i == 0 { return Ok(true); }
                    match chain[i].relation {
                        Relation::Child | Relation::Descendant => up |= 1 << (i - 1),
                        Relation::Adjacent | Relation::Subsequent => left |= 1 << (i - 1),
                    }
                }
            }
            if left != 0 && let Some(previous) = previous_element(number, parent, budget, |i| {
                let node = tree.node(i)?;
                Ok((node.parent().ok_or(Limit)?, matches!(&*node.data(), Data::Element(_))))
            })? {
                number = previous;
                active = left;
            } else {
                number = parent;
                active = up;
                up = 0;
            }
        }
        Ok(false)
    }
}

impl Compound {
    fn matches(&self, tree: &Index, number: usize, element: &Element, scope: usize, budget: &mut usize) -> Result<bool> {
        charge(budget, 16)?;
        for test in self.tests.as_slice() {
            charge(budget, element.attributes.as_slice().len() + element.tag.len())?;
            let matched = match test {
                Test::Attribute(name, comparison) => {
                    charge(budget, name.len() * element.attributes.as_slice().len())?;
                    comparison.matches(element.attr(name), budget)?
                }
                Test::Structural(pseudo) => pseudo.matches(tree, number, &element.tag, scope, budget)?,
                Test::Alternatives(function, selectors) => {
                    let mut found = false;
                    for selector in selectors.as_slice() {
                        if selector.matches(tree, number, scope, budget)? {
                            found = true;
                            break;
                        }
                    }
                    found != matches!(function, Logical::Not)
                }
                Test::Tag(tag) => element.tag == *tag,
                Test::Id(id) => element.attr("id") == Some(id),
                Test::Class(class) => {
                    let value = element.attr("class").unwrap_or("");
                    charge(budget, value.len())?;
                    value.split_ascii_whitespace().any(|name| name == class)
                }
            };
            if !matched { return Ok(false); }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_comparisons_preserve_quotes_and_compare_ascii_only() {
        for (selector, actual, matched) in [
            ("[DAtA-x]", "", true),
            ("[data-x = '']", "", true),
            ("[data-x=' value ] x ']", " value ] x ", true),
            (r#"[data-x="a\"b\\c"]"#, "a\"b\\c", true),
            ("[data-x='a,b']", "a,b", true),
            ("[data-x='a{b']", "a{b", true),
            (r#"[data-x="a\"b, { /* literal */ }"]"#, "a\"b, { /* literal */ }", true),
            (r#"[data-x='a\'b, { /* literal */ }']"#, "a'b, {   }", false),
            ("[data-x=blue]", "Blue", false),
            ("[data-x=blue I]", "Blue", true),
            ("[data-x='Ü'i]", "ü", false),
            ("[data-x~='B' i]", "a\tb\nc", true),
            ("[data-x~='a b']", "a b", false),
            ("[data-x|=en]", "en-US", true),
            ("[data-x|=en]", "en", true),
            ("[data-x|=en]", "english", false),
            ("[data-x ^= 'ab' I]", "aBcd", true),
            ("[data-x $= 'CD' s]", "abcd", false),
            ("[data-x *= 'Éb' i]", "aÉBc", true),
            ("[data-x *= 'bc']", "ab", false),
            ("[data-x ^= 'a']", "é", false),
            ("[data-x $= 'a']", "é", false),
            ("[data-x *= '']", "abc", false),
            ("[data-x ^= '']", "abc", false),
            ("[data-x $= '']", "abc", false),
            ("[data-x ~= '']", " ", false),
            ("[TYPE=text]", "TEXT", true),
            ("[TYPE=text S]", "TEXT", false),
        ] {
            let parsed = Selector::parse(selector).unwrap();
            let Test::Attribute(name, comparison) = &parsed.chain.as_slice()[0].tests.as_slice()[0] else {
                panic!("missing attribute comparison")
            };
            assert!(matches!(name.as_str(), "data-x" | "type"));
            assert_eq!(comparison.matches(None, &mut 500), Ok(false));
            assert_eq!(comparison.matches(Some(actual), &mut 500), Ok(matched), "{selector}");
        }
    }

    #[test]
    fn compound_specificity_counts_each_attribute_and_pseudo_class_once() {
        let selector = Selector::parse(":root main#pane > div.a[x][y=z i]:nth-child(2n + 3):empty").unwrap();
        assert_eq!(selector.specificity, [1, 6, 2]);
        let chain = selector.chain.as_slice();
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[1].relation, Relation::Descendant);
        assert_eq!(chain[2].relation, Relation::Child);
        assert_eq!(Selector::parse("*:only-child").unwrap().specificity, [0, 1, 0]);
    }

    #[test]
    fn logical_lists_take_the_maximum_valid_specificity() {
        for (input, expected) in [
            (":not(:empty)", [0, 1, 0]),
            ("main > :is(#a+p, .x~b) ~ :where(#x + p) + b.c", [1, 1, 3]),
            ("main:is(#a, b.c.d.e) > :where(#x, p)", [1, 0, 1]),
            ("#root:not(:is(a.b, main > div.x), [k])", [1, 1, 2]),
            ("div:is(#bad!, .x, #bad:not())", [0, 1, 1]),
            (":where(#x):not(:where(#a), p)", [0, 0, 1]),
            (":is(.bad[a, #b], :unknown(#x, .y), ::before)", [0, 0, 0]),
            (":IS(:Where(#a), .b)", [0, 1, 0]),
            (":is()", [0, 0, 0]),
            (":is(#x:nth-child(foo), p)", [0, 0, 1]),
        ] {
            assert_eq!(Selector::parse(input).unwrap().specificity, expected, "{input}");
        }
    }

    #[test]
    fn forgiving_lists_do_not_hide_feature_gaps_or_limits() {
        for input in [":not()", ":not(a,)", ":not(,a)", ":not(a, :unknown)", ":is", ":where(", ":not(::before)"] {
            assert!(matches!(Selector::parse(input), Err(Invalid)), "{input}");
        }
        for input in [":is(*, :hover)", ":where(.a, :has(.x))", ":not(:is(.x, :focus))"] {
            assert!(matches!(Selector::parse(input), Err(SelectorError::Failed(Unsupported("CSS pseudo-class")))), "{input}");
        }
        assert!(matches!(Selector::parse(":is(*, :nth-child(2 of p))"), Err(SelectorError::Failed(Unsupported("CSS filtered sibling position")))));
        for input in ["~p", "+b", "p+", "p~", "p++b", "p + ~ b", "p ~ > b", ":not(a+, b)"] {
            assert!(matches!(Selector::parse(input), Err(Invalid)), "{input}");
        }
        for input in [":is(*, p || b)", ":where(a~b&c)"] {
            assert!(matches!(Selector::parse(input), Err(SelectorError::Failed(Unsupported("CSS combinator")))), "{input}");
        }
        let nested = |n| format!("{}p{}", ":is(".repeat(n), ")".repeat(n));
        assert!(Selector::parse(&nested(16)).is_ok());
        let ids = format!(":is({})", "#x".repeat(12));
        for input in [
            nested(17),
            format!(":is({}p)", ",".repeat(64)),
            format!(":where(:is({}p),:not({}p))", "a,".repeat(32), "b,".repeat(32)),
            format!(":is(p, .{})", "a".repeat(129)),
            format!("{} {} {}", ids.repeat(10), ids.repeat(10), ids.repeat(10)),
        ] {
            assert!(matches!(Selector::parse(&input), Err(SelectorError::Failed(Limit))), "{input}");
        }
    }

    #[test]
    fn nth_progressions_start_at_zero_and_can_run_backwards() {
        for (expression, expected) in [
            ("odd", &[1, 3, 5][..]), ("EVEN", &[2, 4, 6]), ("+3", &[3]), ("0", &[]),
            (" -n + 3 ", &[1, 2, 3]), ("-2N+5", &[1, 3, 5]), ("3n - 2", &[1, 4]),
            ("0n+4", &[4]), ("+n", &[1, 2, 3, 4, 5, 6]), ("-2147483648n+1", &[1]),
        ] {
            let formula = Formula::parse(expression).unwrap();
            for i in 1..=6 {
                assert_eq!(formula.matches(i), expected.contains(&i), "{expression} at {i}");
            }
        }
    }

    fn element(tag: &str) -> Data {
        Data::Element(Element { tag: tag.into(), attributes: Buf::new() })
    }

    #[test]
    fn sibling_search_charges_skipped_nodes_even_when_no_element_matches() {
        let gap = |_| Ok((1, false));
        assert_eq!(previous_element(5, 1, &mut 48, gap), Ok(None));
        assert_eq!(previous_element(5, 1, &mut 47, gap), Err(Limit));
        assert_eq!(previous_element(5, 1, &mut 48, |i| Ok((i, true))), Err(Limit));
        assert_eq!(previous_element(5, 1, &mut 48, |_| Ok((0, true))), Err(Limit));
    }

    #[test]
    fn sibling_positions_skip_text_comments_and_entire_subtrees() {
        let nodes = [
            (1, Data::Text(" ".into())), (3, element("div")), (3, element("aside")),
            (4, Data::Comment("ignored".into())), (5, element("aside")), (6, element("div")),
            (7, Data::Text("text".into())),
        ];
        for (name, number, tag, matched) in [
            ("first-child", 1, "div", true), ("last-child", 5, "div", true),
            ("only-child", 4, "aside", false), ("only-of-type", 4, "aside", true),
            ("nth-child(2)", 4, "aside", true), ("nth-last-child(2)", 4, "aside", true),
            ("nth-last-child(2)", 1, "div", false), ("nth-of-type(2)", 5, "div", true),
            ("nth-last-of-type(even)", 1, "div", true), ("last-of-type", 1, "div", false),
        ] {
            let selector = Selector::parse(&format!(":{name}")).unwrap();
            let Test::Structural(pseudo) = &selector.chain.as_slice()[0].tests.as_slice()[0] else {
                panic!("expected positional test for {name}");
            };
            let result = pseudo.scan(0..nodes.len(), number, tag, &mut 500, |i| Ok((nodes[i].0, &nodes[i].1)));
            assert_eq!(result, Ok(matched), "{pseudo:?}");
        }
        let child = |i: usize| Ok((nodes[i].0, &nodes[i].1));
        assert_eq!(Structural::Empty.scan(3..4, 0, "", &mut 50, child), Ok(true));
        assert_eq!(Structural::Empty.scan(0..1, 0, "", &mut 50, child), Ok(false));
        assert_eq!(Structural::Empty.scan(1..3, 0, "", &mut 50, child), Ok(false));
        assert_eq!(Structural::Only { of_type: false }.scan(0..4, 1, "div", &mut 50, child), Ok(true));
    }

    #[test]
    fn unsupported_syntax_cannot_become_a_partial_match() {
        for input in [
            "[]", "[a=]", "[a?=b]", "[a~=]", "[a='x' t]", "[a i]", "[x='a'i i]",
            "[a=42]", "[a=-1]", "[x]x", "[a='x]", "[x='a\nb']",
            ":not(:empty,)", ":root()", ":nth-child", ":nth-child()", ":nth-child(n 3)",
            ":nth-child(2 n)", ":nth-child(n++3)", ":nth-child(n+-2)", ":nth-child(1.5n)",
        ] {
            assert!(matches!(Selector::parse(input), Err(Invalid)), "{input}");
        }
        for input in [
            "[ns|x]", "::before", ":after", ":nth-child(2 of .x)",
            ":nth-child(2147483648n)", ":nth-child(n-9223372036854775808)",
        ] {
            assert!(matches!(Selector::parse(input), Err(SelectorError::Failed(Unsupported(_)))), "{input}");
        }
    }

    #[test]
    fn allocation_and_matching_limits_are_enforced() {
        for input in [
            "[x]".repeat(13), "* ".repeat(17), "x".repeat(129),
            format!("[x='{}']", "a".repeat(1025)), format!(":nth-child({})", "1".repeat(129)),
            " ".repeat(4097),
        ] {
            assert!(matches!(Selector::parse(&input), Err(SelectorError::Failed(Limit))));
        }
        let comparison = Comparison::Value { op: Operator::Contains, value: "aaaaab".into(), insensitive: true };
        assert_eq!(comparison.matches(Some(&"a".repeat(128)), &mut 200), Err(Limit));
        let comment = Data::Comment("".into());
        assert_eq!(Structural::Empty.scan(0..3, 0, "", &mut 32, |i| Ok((i + 1, &comment))), Err(Limit));
        assert_eq!(Structural::Empty.scan(0..3, 0, "", &mut 100, |i| Ok((i, &comment))), Err(Limit));
    }
}
