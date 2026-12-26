use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Index, Result};

#[derive(Debug)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attribute(String, Comparison),
    Structural(Structural),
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

fn attribute_value(input: &mut &str) -> Result<String> {
    let Some(quote @ ('\'' | '"')) = input.chars().next() else { return ident(input) };
    let mut text = String::new();
    let mut chars = input[1..].chars();
    while let Some(c) = chars.next() {
        if c == quote {
            *input = chars.as_str();
            return Ok(text);
        }
        if text.len() + c.len_utf8() > 1024 { return Err(Limit); }
        match c {
            '\\' => match chars.next() {
                Some(escaped @ ('\\' | '\'' | '"')) => text.push(escaped),
                _ => return Err(Unsupported("CSS attribute escape")),
            },
            '\0' | '\n' | '\r' | '\x0c' => return Err(Unsupported("CSS attribute string")),
            _ => text.push(c),
        }
    }
    Err(Unsupported("unterminated attribute string"))
}

impl Comparison {
    fn parse(input: &mut &str) -> Result<Test> {
        let error = Unsupported("CSS attribute selector");
        *input = input.trim_ascii_start();
        let name = ident(input)?.to_ascii_lowercase();
        *input = input.trim_ascii_start();
        if let Some(rest) = input.strip_prefix(']') {
            *input = rest;
            return Ok(Test::Attribute(name, Self::Present));
        }
        let (op, rest) = [
            ("=", Operator::Equal), ("~=", Operator::Word), ("|=", Operator::Dash),
            ("^=", Operator::Prefix), ("$=", Operator::Suffix), ("*=", Operator::Contains),
        ].into_iter().find_map(|(prefix, op)| input.strip_prefix(prefix).map(|rest| (op, rest)))
            .ok_or(error)?;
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
            _ => return Err(error),
        };
        *input = input.strip_prefix(']').ok_or(error)?;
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

    fn parse(source: &str) -> Result<Self> {
        if source.len() > 128 { return Err(Limit); }
        let error = Unsupported("CSS An+B expression");
        let text = source.trim_ascii();
        if text.eq_ignore_ascii_case("even") { return Ok(Self { a: 2, b: 0 }); }
        if text.eq_ignore_ascii_case("odd") { return Ok(Self { a: 2, b: 1 }); }
        let Some((prefix, tail)) = text.split_once(['n', 'N']) else {
            return Ok(Self { a: 0, b: text.parse().map_err(|_| error)? });
        };
        let a = match prefix {
            "" | "+" => 1,
            "-" => -1,
            _ => prefix.parse().map_err(|_| error)?,
        };
        let tail = tail.trim_ascii_start();
        if tail.is_empty() { return Ok(Self { a, b: 0 }); }
        let sign = match tail.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return Err(error),
        };
        let digits = tail[1..].trim_ascii_start();
        if !digits.bytes().all(|b| b.is_ascii_digit()) { return Err(error); }
        let magnitude = digits.parse::<i64>().map_err(|_| error)?;
        Ok(Self { a, b: i32::try_from(sign * magnitude).map_err(|_| error)? })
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
    fn parse(input: &mut &str) -> Result<Self> {
        let name = ident(input)?.to_ascii_lowercase();
        let of_type = name.ends_with("-of-type");
        match name.as_str() {
            "root" => Ok(Self::Root),
            "scope" => Ok(Self::Scope),
            "empty" => Ok(Self::Empty),
            "only-child" | "only-of-type" => Ok(Self::Only { of_type }),
            "first-child" | "last-child" | "first-of-type" | "last-of-type" => {
                Ok(Self::Nth { of_type, reverse: name.starts_with("last"), formula: Formula::FIRST })
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let (body, rest) = input.strip_prefix('(').and_then(|s| s.split_once(')'))
                    .ok_or(Unsupported("CSS positional pseudo-class"))?;
                *input = rest;
                Ok(Self::Nth { of_type, reverse: name.starts_with("nth-last"), formula: Formula::parse(body)? })
            }
            _ => Err(Unsupported("CSS pseudo-class")),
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

#[derive(Debug)]
struct Compound {
    child: bool,
    tests: Buf<Test>,
}

/// Matching runs from the candidate up to the root. Each bit identifies a
/// compound that could still match at this ancestor.
#[derive(Debug)]
pub(super) struct Selector {
    pub specificity: [u8; 3],
    chain: Buf<Compound>,
}

pub(super) fn charge(budget: &mut usize, amount: usize) -> Result<()> {
    *budget = budget.checked_sub(amount).ok_or(Limit)?;
    Ok(())
}

fn ident(input: &mut &str) -> Result<String> {
    let len = input.find(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .unwrap_or(input.len());
    if len > 128 { return Err(Limit); }
    let start = input.strip_prefix('-').unwrap_or(input);
    if len == 0 || &input[..len] == "-" || start.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(Unsupported("CSS selector identifier"));
    }
    let result = input[..len].into();
    *input = &input[len..];
    Ok(result)
}

impl Selector {
    pub fn parse(mut input: &str) -> Result<Self> {
        if input.len() > 4096 { return Err(Limit); }
        let mut chain = Buf::new();
        let mut specificity = [0; 3];
        let mut child = false;
        loop {
            if chain.as_slice().len() >= 16 { return Err(Limit); }
            let mut tests = Buf::new();
            if let Some(tail) = input.strip_prefix('*') {
                input = tail;
            } else if !input.starts_with(['.', '#', '[', ':']) {
                tests.push(Test::Tag(ident(&mut input)?.to_ascii_lowercase()));
                specificity[2] += 1;
            }
            while let Some(prefix @ ('.' | '#' | '[' | ':')) = input.chars().next() {
                if tests.as_slice().len() >= 12 { return Err(Limit); }
                input = &input[1..];
                let test = match prefix {
                    '#' => Test::Id(ident(&mut input)?),
                    '.' => Test::Class(ident(&mut input)?),
                    '[' => Comparison::parse(&mut input)?,
                    _ => Test::Structural(Structural::parse(&mut input)?),
                };
                specificity[usize::from(prefix != '#')] += 1;
                tests.push(test);
            }
            chain.push(Compound { child, tests });
            if input.is_empty() { break; }
            let tail = input.trim_ascii_start();
            child = tail.starts_with('>');
            if child {
                input = tail[1..].trim_ascii_start();
            } else if tail.len() == input.len() {
                return Err(Unsupported("CSS combinator"));
            } else {
                input = tail;
            }
        }
        Ok(Self { chain, specificity })
    }

    pub fn matches(&self, tree: &Index, mut number: usize, scope: usize, budget: &mut usize) -> Result<bool> {
        let chain = self.chain.as_slice();
        let mut active = 1u16 << (chain.len() - 1);
        while number != 0 && active != 0 {
            let node = tree.node(number)?;
            let data = node.data();
            let Data::Element(element) = &*data else { return Ok(false) };
            let mut next = 0;
            while active != 0 {
                let i = active.trailing_zeros() as usize;
                active &= active - 1;
                if i + 1 < chain.len() && !chain[i + 1].child { next |= 1 << i; }
                if chain[i].matches(tree, number, element, scope, budget)? {
                    if i == 0 { return Ok(true); }
                    next |= 1 << (i - 1);
                }
            }
            active = next;
            number = node.parent().filter(|&parent| parent < number).ok_or(Limit)?;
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
        assert!(!chain[1].child);
        assert!(chain[2].child);
        assert_eq!(Selector::parse("*:only-child").unwrap().specificity, [0, 1, 0]);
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
    fn sibling_positions_skip_text_comments_and_entire_subtrees() {
        let nodes = [
            (1, Data::Text(" ".into())), (3, element("div")), (3, element("aside")),
            (4, Data::Comment("ignored".into())), (5, element("aside")), (6, element("div")),
            (7, Data::Text("text".into())),
        ];
        for (mut name, number, tag, matched) in [
            ("first-child", 1, "div", true), ("last-child", 5, "div", true),
            ("only-child", 4, "aside", false), ("only-of-type", 4, "aside", true),
            ("nth-child(2)", 4, "aside", true), ("nth-last-child(2)", 4, "aside", true),
            ("nth-last-child(2)", 1, "div", false), ("nth-of-type(2)", 5, "div", true),
            ("nth-last-of-type(even)", 1, "div", true), ("last-of-type", 1, "div", false),
        ] {
            let pseudo = Structural::parse(&mut name).unwrap();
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
            "[]", "[a=]", "[a?=b]", "[a~=]", "[a='x]", "[a='x' t]", "[a i]", "[x='a'i i]",
            "[x='a\nb']", "[a=42]", "[a=-1]", "[x]x", "[ns|x]",
            ":not(:empty)", "::before", ":root()", ":nth-child", ":nth-child()", ":nth-child(n 3)",
            ":nth-child(2 n)", ":nth-child(n++3)", ":nth-child(n+-2)", ":nth-child(2 of .x)",
            ":nth-child(1.5n)", ":nth-child(2147483648n)", ":nth-child(n-9223372036854775808)",
        ] {
            assert!(matches!(Selector::parse(input), Err(Unsupported(_))), "{input}");
        }
    }

    #[test]
    fn allocation_and_matching_limits_are_enforced() {
        for input in [
            "[x]".repeat(13), "* ".repeat(17), "x".repeat(129),
            format!("[x='{}']", "a".repeat(1025)), format!(":nth-child({})", "1".repeat(129)),
            " ".repeat(4097),
        ] {
            assert!(matches!(Selector::parse(&input), Err(Limit)));
        }
        let comparison = Comparison::Value { op: Operator::Contains, value: "aaaaab".into(), insensitive: true };
        assert_eq!(comparison.matches(Some(&"a".repeat(128)), &mut 200), Err(Limit));
        let comment = Data::Comment("".into());
        assert_eq!(Structural::Empty.scan(0..3, 0, "", &mut 32, |i| Ok((i + 1, &comment))), Err(Limit));
        assert_eq!(Structural::Empty.scan(0..3, 0, "", &mut 100, |i| Ok((i, &comment))), Err(Limit));
    }
}
