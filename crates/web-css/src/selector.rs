use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Result, Tree};

#[derive(Debug)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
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
    let len = input.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').unwrap_or(input.len());
    if len == 0 || len > 128 || input.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(Unsupported("CSS selector identifier"));
    }
    let result = input[..len].into();
    *input = &input[len..];
    Ok(result)
}

impl Selector {
    pub fn parse(mut input: &str) -> Result<Self> {
        let mut chain = Buf::new();
        let mut specificity = [0; 3];
        let mut child = false;
        loop {
            if chain.as_slice().len() >= 16 { return Err(Limit); }
            let mut tests = Buf::new();
            if let Some(tail) = input.strip_prefix('*') {
                input = tail;
            } else if !input.starts_with(['.', '#']) {
                tests.push(Test::Tag(ident(&mut input)?.to_ascii_lowercase()));
                specificity[2] += 1;
            }
            while input.starts_with(['.', '#']) {
                if tests.as_slice().len() >= 12 { return Err(Limit); }
                let id = input.starts_with('#');
                input = &input[1..];
                let value = ident(&mut input)?;
                specificity[usize::from(!id)] += 1;
                tests.push(if id { Test::Id(value) } else { Test::Class(value) });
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

    pub fn matches(&self, tree: &Tree<'_>, mut number: usize, budget: &mut usize) -> Result<bool> {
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
                if chain[i].matches(element, budget)? {
                    if i == 0 { return Ok(true); }
                    next |= 1 << (i - 1);
                }
            }
            active = next;
            number = node.parent().ok_or(Limit)?;
        }
        Ok(false)
    }
}

impl Compound {
    fn matches(&self, element: &Element, budget: &mut usize) -> Result<bool> {
        charge(budget, 16)?;
        for test in self.tests.as_slice() {
            charge(budget, element.attributes.as_slice().len() + element.tag.len())?;
            let matched = match test {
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
