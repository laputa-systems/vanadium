//! Author style sheets and inline declarations for normal-flow blocks.
//! Every accepted declaration participates in the cascade, including shorthand sides.
//!
//! ```
//! let mut rules = web_css::Styles::default();
//! rules.add(b"body {margin:0} .panel {width:50%}")?;
//! # Ok::<(), web_dom::Error>(())
//! ```

mod color;
mod selector;
mod values;

use selector::{Selector, charge};
pub use values::{Color, Length};
use values::{LengthKind, length};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Result, Tree};

/// Edges are ordered clockwise starting at the top.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub visible: bool,
    pub width: Length,
    pub height: Length,
    pub margin: [Length; 4],
    pub padding: [Length; 4],
    pub background: Color,
    pub border_box: bool,
}

#[derive(Debug)]
enum Property {
    Background(Color),
    Width(Length),
    Height(Length),
    Margin(usize, Length),
    Padding(usize, Length),
    Display(bool),
    BorderBox(bool),
}

#[derive(Debug)]
struct Declaration {
    property: Property,
    important: bool,
}

#[derive(Debug)]
struct Rule {
    selectors: Buf<Selector>,
    declarations: Buf<Declaration>,
}

fn uncomment(mut input: &str) -> Result<String> {
    let mut out = String::new();
    while let Some((left, after)) = input.split_once("/*") {
        out.push_str(left);
        let (_, right) = after.split_once("*/").ok_or(Unsupported("CSS comment"))?;
        if !out.ends_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', '('])
            && !out.is_empty() && !right.starts_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', ')'])
            && !right.is_empty() {
            return Err(Unsupported("comment within CSS token sequence"));
        }
        out.push(' ');
        input = right;
    }
    out.push_str(input);
    Ok(out)
}

fn edge_values(value: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    value.split(move |c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && c.is_ascii_whitespace()
    }).filter(|part| !part.is_empty())
}

fn declarations(input: &str) -> Result<Buf<Declaration>> {
    let mut out = Buf::new();
    let lower = input.to_ascii_lowercase();
    for text in lower.split(';').map(str::trim_ascii).filter(|s| !s.is_empty()) {
        if out.as_slice().len() >= 256 { return Err(Limit); }
        let (name, value) = text.split_once(':').ok_or(Unsupported("CSS declaration"))?;
        let name = name.trim_ascii();
        let (value, important) = match value.rsplit_once('!') {
            Some((value, priority)) if priority.trim_ascii() == "important" => (value.trim_ascii(), true),
            _ => (value.trim_ascii(), false),
        };
        let property = match name {
            "background-color" | "background" => Property::Background(color::parse(value)?),
            "width" => Property::Width(length(value, LengthKind::Size)?),
            "height" => Property::Height(length(value, LengthKind::Size)?),
            "display" if matches!(value, "block" | "none") => Property::Display(value == "block"),
            "box-sizing" if matches!(value, "border-box" | "content-box") => Property::BorderBox(value == "border-box"),
            "margin" | "padding" => {
                let kind = if name == "margin" { LengthKind::Margin } else { LengthKind::Padding };
                let mut sides = [Length::Auto; 4];
                let mut count = 0;
                for part in edge_values(value) {
                    if count == 4 { return Err(Unsupported("CSS edge shorthand")); }
                    sides[count] = length(part, kind)?;
                    count += 1;
                }
                if count == 0 { return Err(Unsupported("empty CSS shorthand")); }
                if count == 1 { sides[1] = sides[0]; }
                if count < 3 { sides[2] = sides[0]; }
                if count < 4 { sides[3] = sides[1]; }
                for (i, n) in sides.into_iter().enumerate() {
                    let property = if matches!(kind, LengthKind::Margin) {
                        Property::Margin(i, n)
                    } else {
                        Property::Padding(i, n)
                    };
                    out.push(Declaration { property, important });
                }
                continue;
            }
            _ => {
                let (group, side) = name.split_once('-').ok_or(Unsupported("CSS property"))?;
                let i = ["top", "right", "bottom", "left"].iter().position(|s| *s == side)
                    .ok_or(Unsupported("CSS property"))?;
                match group {
                    "margin" => Property::Margin(i, length(value, LengthKind::Margin)?),
                    "padding" => Property::Padding(i, length(value, LengthKind::Padding)?),
                    _ => return Err(Unsupported("CSS property")),
                }
            }
        };
        out.push(Declaration { property, important });
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Sheet([u8; 3]),
    Inline,
}

type Rank = (bool, Source);

struct Cascade {
    style: Style,
    ranks: [Rank; 13],
}

impl Cascade {
    fn user_agent(element: &Element) -> Self {
        let margin = match element.tag.as_str() {
            "body" => [Length::Px(8.); 4],
            "p" => [Length::Px(16.), Length::Px(0.), Length::Px(16.), Length::Px(0.)],
            _ => [Length::Px(0.); 4],
        };
        let style = Style {
            visible: !matches!(element.tag.as_str(), "head" | "title" | "style" | "link" | "meta")
                && element.attr("hidden").is_none(),
            width: Length::Auto,
            height: Length::Auto,
            margin,
            padding: [Length::Px(0.); 4],
            background: Color::default(),
            border_box: false,
        };
        Self { style, ranks: [(false, Source::Sheet([0; 3])); 13] }
    }

    fn apply(&mut self, declarations: &[Declaration], source: Source) {
        for declaration in declarations {
            let rank = (declaration.important, source);
            let mut wins = |slot: usize| {
                if rank < self.ranks[slot] { return false; }
                self.ranks[slot] = rank;
                true
            };
            match declaration.property {
                Property::Background(value) if wins(0) => self.style.background = value,
                Property::Width(value) if wins(1) => self.style.width = value,
                Property::Height(value) if wins(2) => self.style.height = value,
                Property::Display(value) if wins(3) => self.style.visible = value,
                Property::BorderBox(value) if wins(4) => self.style.border_box = value,
                Property::Margin(i, value) if wins(5 + i) => self.style.margin[i] = value,
                Property::Padding(i, value) if wins(9 + i) => self.style.padding[i] = value,
                _ => {}
            }
        }
    }
}

/// A bounded set of rules in document order. Matching shares one work budget.
#[derive(Debug)]
pub struct Styles {
    rules: Buf<Rule>,
    bytes: usize,
    work: usize,
}

impl Default for Styles {
    fn default() -> Self { Self { rules: Buf::new(), bytes: 512 << 10, work: 32 << 20 } }
}

impl Styles {
    /// Parse a UTF-8 author sheet before resolving any elements.
    ///
    /// # Errors
    /// Rejects unsupported syntax and sheets beyond the aggregate size and rule limits.
    pub fn add(&mut self, bytes: &[u8]) -> Result<()> {
        charge(&mut self.bytes, bytes.len())?;
        let source = std::str::from_utf8(bytes).map_err(|_| Unsupported("CSS encoding"))?;
        let source = uncomment(source.strip_prefix('\u{feff}').unwrap_or(source))?;
        let mut input = source.trim_ascii();
        while !input.is_empty() {
            if self.rules.as_slice().len() >= 1024 { return Err(Limit); }
            let (list, rest) = input.split_once('{').ok_or(Unsupported("CSS rule"))?;
            let (body, tail) = rest.split_once('}').ok_or(Unsupported("unterminated CSS rule"))?;
            let mut selectors = Buf::new();
            for selector in list.split(',') {
                if selectors.as_slice().len() >= 64 { return Err(Limit); }
                selectors.push(Selector::parse(selector.trim_ascii())?);
            }
            self.rules.push(Rule { selectors, declarations: declarations(body)? });
            input = tail.trim_ascii_start();
        }
        Ok(())
    }

    /// Resolve the element at a document index. Non-elements produce no style.
    ///
    /// # Errors
    /// Rejects unsupported styles, invalid indices and excessive matching work.
    pub fn resolve(&mut self, tree: &Tree<'_>, i: usize) -> Result<Option<Style>> {
        let data = tree.node(i)?.data();
        let Data::Element(element) = &*data else { return Ok(None) };
        if ["dir", "align", "bgcolor", "background", "text", "popover", "inert", "leftmargin", "topmargin",
            "marginwidth", "marginheight"].iter().any(|name| element.attr(name).is_some()) {
            return Err(Unsupported("HTML presentation attribute"));
        }
        let mut cascade = Cascade::user_agent(element);
        for rule in self.rules.as_slice() {
            let mut best = None;
            for selector in rule.selectors.as_slice() {
                if selector.matches(tree, i, &mut self.work)? {
                    best = best.max(Some(selector.specificity));
                }
            }
            if let Some(specificity) = best {
                charge(&mut self.work, rule.declarations.as_slice().len())?;
                cascade.apply(rule.declarations.as_slice(), Source::Sheet(specificity));
            }
        }
        if let Some(text) = element.attr("style") {
            charge(&mut self.bytes, text.len())?;
            cascade.apply(declarations(&uncomment(text)?)?.as_slice(), Source::Inline);
        }
        Ok(Some(cascade.style))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculated_edges_expand_and_compete_with_longhands() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"div {
            margin: calc(10% - 40px) auto CALC(1IN / 4) 2Q;
            margin-left: calc(1pc + 2pt * 3);
            padding: calc(10% - 40px) calc(10% + 40px);
            padding-bottom: calc(30px - (10px * 4));
            height: calc(25px + 50%);
        }")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element);
        cascade.apply(styles.rules.as_slice()[0].declarations.as_slice(), Source::Sheet([0, 0, 1]));
        let used = |value: Length| value.resolve(Some(200.0));
        assert_eq!(cascade.style.margin.map(used), [Some(-20.0), None, Some(24.0), Some(24.0)]);
        assert_eq!(cascade.style.padding.map(used), [Some(0.0), Some(60.0), Some(0.0), Some(60.0)]);
        assert_eq!(cascade.style.height.resolve(None), None);
        assert_eq!(cascade.style.height.resolve(Some(100.0)), Some(75.0));
        for invalid in [
            "padding:calc(1px + 2px) 0 0 0 0", "margin:calc(1px + 2px", "padding:calc(1px)2px",
            "margin:calc(10px) auto)", "padding:calc(1px + 2px) -2px",
        ] {
            assert!(declarations(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn dimensions_and_edges_enforce_their_own_length_rules() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element);
        let valid = declarations("width:auto;height:25%;margin:-2px auto;margin-left:-5%;padding:1px 2%;padding-top:0")?;
        cascade.apply(valid.as_slice(), Source::Inline);
        assert_eq!(cascade.style.width, Length::Auto);
        assert_eq!(cascade.style.height, Length::Percent(25.0));
        assert_eq!(cascade.style.margin, [Length::Px(-2.0), Length::Auto, Length::Px(-2.0), Length::Percent(-5.0)]);
        assert_eq!(cascade.style.padding, [Length::Px(0.0), Length::Percent(2.0), Length::Px(1.0), Length::Percent(2.0)]);
        for invalid in ["width:-1px", "height:-10%", "padding:auto", "padding:1px -1%", "padding-left:auto", "padding-top:-1px"] {
            assert!(matches!(declarations(invalid), Err(Unsupported("CSS length"))), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn cascade_ranks_importance_before_source_and_specificity() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element);
        let high = Source::Sheet([1, 0, 0]);
        let low = Source::Sheet([0, 2, 0]);
        cascade.apply(declarations("width:1px")?.as_slice(), high);
        cascade.apply(declarations("width:2px")?.as_slice(), low);
        assert_eq!(cascade.style.width, Length::Px(1.0));
        cascade.apply(declarations("width:3px")?.as_slice(), Source::Inline);
        assert_eq!(cascade.style.width, Length::Px(3.0));
        cascade.apply(declarations("width:4px!important")?.as_slice(), low);
        assert_eq!(cascade.style.width, Length::Px(4.0));
        cascade.apply(declarations("width:5px!important;width:6px!important")?.as_slice(), low);
        assert_eq!(cascade.style.width, Length::Px(6.0));
        Ok(())
    }
}
