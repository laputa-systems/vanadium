//! Author style sheets and inline declarations for normal flow.
//! Every accepted declaration participates in the cascade, including shorthand sides.
//!
//! ```
//! let mut rules = web_css::Styles::default();
//! rules.add(b"body {margin:0} .panel {width:50%}")?;
//! # Ok::<(), web_dom::Error>(())
//! ```

mod border;
mod color;
mod selector;
mod supports;
mod syntax;
mod values;

#[doc(inline)]
pub use border::Border;
use border::{Component, Ink, Specified};
#[doc(inline)]
pub use color::ComputedColor;
#[doc(inline)]
pub use selector::SelectorError;
use selector::{Parsed, Selector, charge};
#[doc(inline)]
pub use values::{Color, Length, Viewport};
use values::{LengthKind, SpecifiedLength, length};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Index, Result, Tree};

/// Container edges at which adjoining descendant margins are discarded.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MarginTrim {
    pub block_start: bool,
    pub block_end: bool,
}

impl MarginTrim {
    fn parse(value: &str) -> Result<Self> {
        let mut parts = value.split_ascii_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some("none"), None, None) => Ok(Self::default()),
            (Some("block-start"), None, None) => Ok(Self { block_start: true, block_end: false }),
            (Some("block-end"), None, None) => Ok(Self { block_start: false, block_end: true }),
            (Some("block"), None, None)
            | (Some("block-end"), Some("block-start"), None)
            | (Some("block-start"), Some("block-end"), None) => Ok(Self { block_start: true, block_end: true }),
            _ => Err(Unsupported("CSS margin-trim")),
        }
    }
}

/// The outer edge of a solid background.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BackgroundClip {
    #[default]
    Border,
    Padding,
    Content,
}

impl BackgroundClip {
    fn parse(token: &str) -> Option<Self> {
        match token {
            "border-box" => Some(Self::Border),
            "padding-box" => Some(Self::Padding),
            "content-box" => Some(Self::Content),
            _ => None,
        }
    }
}

/// Outer display types supported by normal flow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Display {
    None,
    Inline,
    Block,
}

impl Display {
    /// Return the normal-flow default for a lowercase HTML tag.
    ///
    /// This precedes the hidden attribute and author rules. Unrecognized
    /// tags have no UA rule, so they keep the CSS initial inline display.
    /// Layout separately checks elements requiring special formatting.
    pub fn for_tag(tag: &str) -> Self {
        match tag {
            "head" | "title" | "style" | "link" | "meta" | "script" => Self::None,
            "html" | "body" | "div" | "p" | "section" | "article" | "header" | "footer"
            | "main" | "aside" | "nav" | "address" | "search" | "figcaption" | "hgroup"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "blockquote" | "figure"
            | "pre" | "listing" | "dl" | "dt" | "dd" | "center" | "ol" | "ul" | "li"
            | "menu" | "dir" | "form" | "fieldset" | "details" | "summary" => Self::Block,
            _ => Self::Inline,
        }
    }
}

/// Edges are ordered clockwise starting at the top.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub display: Display,
    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub min_height: Length,
    /// No maximum when the value is `none`.
    pub max_width: Option<Length>,
    /// No maximum when the value is `none`.
    pub max_height: Option<Length>,
    pub margin: [Length; 4],
    pub margin_trim: MarginTrim,
    pub padding: [Length; 4],
    pub border: [Border; 4],
    /// Preserve this value when resolving children with [Styles::resolve].
    pub foreground: ComputedColor,
    /// Text paint color clipped and rounded to the byte surface.
    pub color: Color,
    pub background: Color,
    pub background_clip: BackgroundClip,
    pub border_box: bool,
}

#[derive(Debug)]
enum Property {
    Background(Ink),
    BackgroundClip(BackgroundClip),
    Foreground(Ink),
    Border(usize, Component),
    Width(SpecifiedLength),
    Height(SpecifiedLength),
    MinWidth(SpecifiedLength),
    MinHeight(SpecifiedLength),
    MaxWidth(Option<SpecifiedLength>),
    MaxHeight(Option<SpecifiedLength>),
    HorizontalLtr,
    Margin(usize, SpecifiedLength),
    MarginTrim(MarginTrim),
    Padding(usize, SpecifiedLength),
    Display(Display),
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

fn side(name: &str) -> Option<usize> {
    ["top", "right", "bottom", "left"].iter().position(|s| *s == name)
}

fn four_sides<T: Copy>(value: &str, parse: impl Fn(&str) -> Result<T>) -> Result<[T; 4]> {
    let mut parts = edge_values(value);
    let top = parse(parts.next().ok_or(Unsupported("empty CSS shorthand"))?)?;
    let right = parts.next().map(&parse).transpose()?.unwrap_or(top);
    let bottom = parts.next().map(&parse).transpose()?.unwrap_or(top);
    let left = parts.next().map(parse).transpose()?.unwrap_or(right);
    if parts.next().is_some() { return Err(Unsupported("CSS edge shorthand")); }
    Ok([top, right, bottom, left])
}

fn maximum(value: &str) -> Result<Option<SpecifiedLength>> {
    if value == "none" { return Ok(None); }
    length(value, LengthKind::Maximum).map(Some)
}

fn expand_spacing(name: &str, value: &str, important: bool, out: &mut Buf<Declaration>) -> Result<()> {
    let (group, edge) = name.split_once('-').map_or((name, None), |(group, edge)| (group, Some(edge)));
    let kind = match group {
        "margin" => LengthKind::Margin,
        "padding" => LengthKind::Padding,
        _ => return Err(Unsupported("CSS property")),
    };
    let parse = |part: &str| length(part, kind);
    let mut push = |i, n| {
        if out.as_slice().len() >= 256 { return Err(Limit); }
        let property = if matches!(kind, LengthKind::Margin) { Property::Margin(i, n) } else { Property::Padding(i, n) };
        out.push(Declaration { property, important });
        Ok(())
    };
    match edge {
        None => {
            for (i, n) in four_sides(value, parse)?.into_iter().enumerate() { push(i, n)?; }
        }
        Some(axis @ ("inline" | "block")) => {
            let [start, end] = if axis == "inline" { [3, 1] } else { [0, 2] };
            let mut parts = edge_values(value);
            let first = parse(parts.next().ok_or(Unsupported("empty CSS shorthand"))?)?;
            let second = parts.next().map(parse).transpose()?.unwrap_or(first);
            if parts.next().is_some() { return Err(Unsupported("CSS edge shorthand")); }
            push(start, first)?;
            push(end, second)?;
        }
        Some(edge) => {
            let i = match edge {
                "block-start" => 0,
                "inline-end" => 1,
                "block-end" => 2,
                "inline-start" => 3,
                _ => side(edge).ok_or(Unsupported("CSS property"))?,
            };
            push(i, parse(value)?)?;
        }
    }
    Ok(())
}

fn background(value: &str) -> Result<(Ink, BackgroundClip)> {
    let mut parts = edge_values(value).peekable();
    let mut clip = None;
    let mut color = None;
    let mut no_image = false;
    if parts.peek().is_none() { return Err(Unsupported("empty CSS background")); }
    while let Some(part) = parts.next() {
        if let Some(first) = BackgroundClip::parse(part) {
            if clip.is_some() { return Err(Unsupported("CSS background boxes")); }
            clip = Some(parts.next_if_map(|s| BackgroundClip::parse(s).ok_or(s)).unwrap_or(first));
        } else if part == "none" && !no_image {
            no_image = true;
        } else if color.is_none() {
            color = Some(Ink::parse(part)?);
        } else {
            return Err(Unsupported("CSS background"));
        }
    }
    Ok((color.unwrap_or(Ink::Literal(ComputedColor::default())), clip.unwrap_or_default()))
}

fn declaration_parts(text: &str) -> Result<(&str, &str, bool)> {
    let (name, value) = text.split_once(':').ok_or(Unsupported("CSS declaration"))?;
    let (value, important) = match value.rsplit_once('!') {
        Some((value, priority)) if priority.trim_ascii() == "important" => (value.trim_ascii(), true),
        _ => (value.trim_ascii(), false),
    };
    Ok((name.trim_ascii(), value, important))
}

fn declarations(input: &str) -> Result<Buf<Declaration>> {
    if input.contains(['\'', '"']) { return Err(Unsupported("CSS declaration string")); }
    let mut out = Buf::new();
    let lower = input.to_ascii_lowercase();
    for text in lower.split(';').map(str::trim_ascii).filter(|s| !s.is_empty()) {
        if out.as_slice().len() >= 256 { return Err(Limit); }
        let (name, value, important) = declaration_parts(text)?;
        let property = match name {
            "background-color" => Property::Background(Ink::parse(value)?),
            "background-clip" => Property::BackgroundClip(BackgroundClip::parse(value).ok_or(Unsupported("CSS background-clip"))?),
            "background" => {
                if out.as_slice().len() + 2 > 256 { return Err(Limit); }
                let (color, clip) = background(value)?;
                out.push(Declaration { property: Property::Background(color), important });
                Property::BackgroundClip(clip)
            }
            "color" => Property::Foreground(Ink::parse(value)?),
            _ if name == "border" || name.starts_with("border-") => {
                border::expand(name, value, important, &mut out)?;
                continue;
            }
            "direction" if value == "ltr" => Property::HorizontalLtr,
            "writing-mode" if value == "horizontal-tb" => Property::HorizontalLtr,
            "width" | "inline-size" => Property::Width(length(value, LengthKind::Size)?),
            "height" | "block-size" => Property::Height(length(value, LengthKind::Size)?),
            "min-width" | "min-inline-size" => Property::MinWidth(length(value, LengthKind::Size)?),
            "min-height" | "min-block-size" => Property::MinHeight(length(value, LengthKind::Size)?),
            "max-width" | "max-inline-size" => Property::MaxWidth(maximum(value)?),
            "max-height" | "max-block-size" => Property::MaxHeight(maximum(value)?),
            "display" => Property::Display(match value {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "none" => Display::None,
                _ => return Err(Unsupported("CSS display")),
            }),
            "box-sizing" if matches!(value, "border-box" | "content-box") => Property::BorderBox(value == "border-box"),
            "margin-trim" => Property::MarginTrim(MarginTrim::parse(value)?),
            _ => {
                expand_spacing(name, value, important, &mut out)?;
                continue;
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
    viewport: Viewport,
    style: Style,
    foreground: Ink,
    background: Ink,
    borders: [Specified; 4],
    ranks: [Rank; 32],
}

impl Cascade {
    fn user_agent(element: &Element, viewport: Viewport) -> Self {
        let margin = match element.tag.as_str() {
            "body" => [Length::Px(8.); 4],
            "p" => [values::DEFAULT_FONT_SIZE, 0., values::DEFAULT_FONT_SIZE, 0.].map(Length::Px),
            _ => [Length::Px(0.); 4],
        };
        let color = Color([0, 0, 0, 255]);
        let style = Style {
            display: if element.attr("hidden").is_some() { Display::None } else { Display::for_tag(&element.tag) },
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_width: None,
            max_height: None,
            margin,
            margin_trim: MarginTrim::default(),
            padding: [Length::Px(0.); 4],
            border: [Border::default(); 4],
            foreground: color.into(),
            color,
            background: Color::default(),
            background_clip: BackgroundClip::default(),
            border_box: false,
        };
        Self {
            viewport,
            style,
            foreground: Ink::Current,
            background: Ink::Literal(ComputedColor::default()),
            borders: [Specified::default(); 4],
            ranks: [(false, Source::Sheet([0; 3])); 32],
        }
    }

    fn compute(&self, inherited: Option<ComputedColor>) -> Style {
        let foreground = self.foreground.resolve(inherited.unwrap_or(self.style.foreground));
        Style {
            foreground,
            color: foreground.to_color(),
            background: self.background.resolve(foreground).to_color(),
            border: self.borders.map(|b| b.compute(foreground, self.viewport)),
            ..self.style
        }
    }

    fn apply(&mut self, declarations: &[Declaration], source: Source) {
        let size = |length: SpecifiedLength| length.compute(self.viewport, LengthKind::Size);
        for declaration in declarations {
            let rank = (declaration.important, source);
            let mut wins = |slot: usize| {
                if rank < self.ranks[slot] { return false; }
                self.ranks[slot] = rank;
                true
            };
            match declaration.property {
                Property::Background(value) if wins(0) => self.background = value,
                Property::Width(value) if wins(1) => self.style.width = size(value),
                Property::Height(value) if wins(2) => self.style.height = size(value),
                Property::Display(value) if wins(3) => self.style.display = value,
                Property::BorderBox(value) if wins(4) => self.style.border_box = value,
                Property::Margin(i, value) if wins(5 + i) => {
                    self.style.margin[i] = value.compute(self.viewport, LengthKind::Margin);
                }
                Property::Padding(i, value) if wins(9 + i) => {
                    self.style.padding[i] = value.compute(self.viewport, LengthKind::Padding);
                }
                Property::Foreground(value) if wins(13) => self.foreground = value,
                Property::Border(i, Component::Width(w)) if wins(14 + i) => self.borders[i].width = w,
                Property::Border(i, Component::Solid(s)) if wins(18 + i) => self.borders[i].solid = s,
                Property::Border(i, Component::Color(c)) if wins(22 + i) => self.borders[i].color = c,
                Property::MinWidth(value) if wins(26) => self.style.min_width = size(value),
                Property::MinHeight(value) if wins(27) => self.style.min_height = size(value),
                Property::MaxWidth(value) if wins(28) => self.style.max_width = value.map(size),
                Property::MaxHeight(value) if wins(29) => self.style.max_height = value.map(size),
                Property::MarginTrim(value) if wins(30) => self.style.margin_trim = value,
                Property::BackgroundClip(value) if wins(31) => self.style.background_clip = value,
                _ => {}
            }
        }
    }
}

const STYLE_BYTES: usize = 512 << 10;
const MATCH_WORK: usize = 32 << 20;

fn parse_list(source: &str) -> Parsed<Buf<Selector>> {
    let mut selectors = Buf::new();
    syntax::selector_list(source, |part| {
        if selectors.as_slice().len() >= 64 { return Err(Limit.into()); }
        selectors.push(Selector::parse(part)?);
        Ok(())
    })?;
    Ok(selectors)
}

/// One DOM selector call. All candidates and list members share its work budget.
#[derive(Debug)]
pub struct SelectorQuery<'a> {
    tree: &'a Index,
    scope: usize,
    selectors: Buf<Selector>,
    work: usize,
}

impl<'a> SelectorQuery<'a> {
    /// Maximum total UTF-8 bytes of selector source before comment removal.
    pub const MAX_BYTES: usize = 64 << 10;

    /// Parse the entire selector list before testing any element.
    ///
    /// Scope zero refers to the document, whose scoping element is the root element.
    ///
    /// # Errors
    /// Returns [SelectorError::Invalid] for syntax errors and [SelectorError::Failed]
    /// for unsupported features, invalid scope numbers and oversized lists.
    pub fn parse(tree: &'a Index, scope: usize, source: &str) -> std::result::Result<Self, SelectorError> {
        if scope >= tree.count() || source.len() > Self::MAX_BYTES { return Err(Limit.into()); }
        let selectors = parse_list(&syntax::selector_source(source)?)?;
        Ok(Self { tree, scope, selectors, work: MATCH_WORK })
    }

    /// Test a candidate against the fixed scope, including ancestors above it.
    ///
    /// # Errors
    /// Returns a limit for invalid nodes or exhausted matching work.
    pub fn matches(&mut self, number: usize) -> Result<bool> {
        charge(&mut self.work, 1)?;
        for selector in self.selectors.as_slice() {
            if selector.matches(self.tree, number, self.scope, &mut self.work)? { return Ok(true); }
        }
        Ok(false)
    }
}

/// A bounded set of rules in document order. Each layout shares one matching budget.
#[derive(Debug)]
pub struct Styles {
    rules: Buf<Rule>,
    remaining_sheet_bytes: usize,
    remaining_conditions: usize,
    inline_bytes: usize,
    work: usize,
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            rules: Buf::new(), remaining_sheet_bytes: STYLE_BYTES, remaining_conditions: 4096,
            inline_bytes: 0, work: MATCH_WORK,
        }
    }
}

impl Styles {
    /// Parse a UTF-8 author sheet before resolving any elements.
    ///
    /// Rules with invalid selector lists are discarded as a whole.
    ///
    /// # Errors
    /// Rejects unsupported syntax and sheets beyond the aggregate size and rule limits.
    pub fn add(&mut self, bytes: &[u8]) -> Result<()> {
        charge(&mut self.remaining_sheet_bytes, bytes.len())?;
        let source = std::str::from_utf8(bytes).map_err(|_| Unsupported("CSS encoding"))?;
        let source = syntax::uncomment(source.strip_prefix('\u{feff}').unwrap_or(source))?;
        self.append_rules(source.trim_ascii(), 0)
    }

    fn append_rules(&mut self, mut input: &str, depth: usize) -> Result<()> {
        while !input.is_empty() {
            if input.starts_with('@') {
                if depth >= 16 { return Err(Limit); }
                let (enabled, body, tail) = supports::rule(input, &mut self.remaining_conditions)?;
                if enabled { self.append_rules(body, depth + 1)?; }
                input = tail;
                continue;
            }
            if self.rules.as_slice().len() >= 1024 { return Err(Limit); }
            let Some((prelude, body, tail)) = syntax::rule(input)? else { break };
            input = tail;
            let selectors = match parse_list(prelude) {
                Ok(selectors) => selectors,
                Err(SelectorError::Invalid) => continue,
                Err(SelectorError::Failed(error)) => return Err(error),
            };
            self.rules.push(Rule { selectors, declarations: declarations(body)? });
        }
        Ok(())
    }

    /// Reset matching and inline style costs once before resolving a complete frame.
    /// Stored author sheets still count toward the frame's style byte limit.
    pub fn begin_layout(&mut self) {
        self.inline_bytes = 0;
        self.work = MATCH_WORK;
    }

    fn inline(&mut self, text: &str) -> Result<Buf<Declaration>> {
        self.inline_bytes = self.inline_bytes.checked_add(text.len())
            .filter(|&total| total <= self.remaining_sheet_bytes).ok_or(Limit)?;
        declarations(&syntax::uncomment(text)?)
    }

    /// Resolve an element for the current viewport and its parent's computed foreground color.
    /// Pass [Style::foreground] to descendants. The byte colors in the style are for painting.
    /// The root uses the default canvas text color. Non-elements produce no style.
    ///
    /// # Errors
    /// Rejects unsupported styles, invalid indices and excessive matching work.
    pub fn resolve(
        &mut self, tree: &Tree<'_>, i: usize, inherited: Option<ComputedColor>, viewport: Viewport,
    ) -> Result<Option<Style>> {
        let data = tree.node(i)?.data();
        let Data::Element(element) = &*data else { return Ok(None) };
        if ["dir", "align", "bgcolor", "background", "text", "popover", "inert", "leftmargin", "topmargin",
            "marginwidth", "marginheight"].iter().any(|name| element.attr(name).is_some()) {
            return Err(Unsupported("HTML presentation attribute"));
        }
        let mut cascade = Cascade::user_agent(element, viewport);
        for rule in self.rules.as_slice() {
            let mut best = None;
            for selector in rule.selectors.as_slice() {
                if selector.matches(tree.nodes(), i, 0, &mut self.work)? {
                    best = best.max(Some(selector.specificity));
                }
            }
            if let Some(specificity) = best {
                charge(&mut self.work, rule.declarations.as_slice().len())?;
                cascade.apply(rule.declarations.as_slice(), Source::Sheet(specificity));
            }
        }
        if let Some(text) = element.attr("style") {
            cascade.apply(self.inline(text)?.as_slice(), Source::Inline);
        }
        Ok(Some(cascade.compute(inherited)))
    }
}

#[cfg(test)]
const TEST_VIEWPORT: Viewport = Viewport { width: 800, height: 600 };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_selectors_recover_without_hiding_unsupported_features_or_limits() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"a, {unknown:value} :where(a, [x=], b) {} :not(x { p{} } q{}) {} p{}")?;
        assert_eq!(styles.rules.as_slice().len(), 2);
        styles.add(b":is(a { color:red } p{}")?;
        assert_eq!(styles.rules.as_slice().len(), 2);
        assert!(matches!(styles.add(b":is(body, :hover){}"), Err(Unsupported(_))));
        assert!(matches!(styles.add(b"::before{}"), Err(Unsupported(_))));
        let deep = format!(":where({}p{}){{}}", ":is(".repeat(16), ")".repeat(16));
        assert_eq!(styles.add(deep.as_bytes()), Err(Limit));
        Ok(())
    }

    #[test]
    fn background_resets_clip_and_color_at_independent_cascade_ranks() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        let sheet = Source::Sheet([0, 1, 0]);
        cascade.apply(declarations("background:rgb(1, 2, 3) content-box")?.as_slice(), sheet);
        assert_eq!(cascade.compute(None).background, Color([1, 2, 3, 255]));
        assert_eq!(cascade.style.background_clip, BackgroundClip::Content);
        cascade.apply(declarations("background-color:blue!important")?.as_slice(), sheet);
        assert_eq!(cascade.style.background_clip, BackgroundClip::Content);
        cascade.apply(declarations("background:red")?.as_slice(), Source::Inline);
        assert_eq!(cascade.compute(None).background, Color([0, 0, 255, 255]));
        assert_eq!(cascade.style.background_clip, BackgroundClip::Border);
        cascade.apply(declarations("background-clip:padding-box!important")?.as_slice(), sheet);
        cascade.apply(declarations("background:content-box none")?.as_slice(), Source::Inline);
        assert_eq!(cascade.style.background_clip, BackgroundClip::Padding);
        cascade.apply(declarations("background:padding-box content-box currentColor!important")?.as_slice(), Source::Inline);
        let color = Color([10, 20, 30, 80]);
        assert_eq!(cascade.compute(Some(color.into())).background, color);
        assert_eq!(cascade.style.background_clip, BackgroundClip::Content);
        cascade.apply(declarations("background:border-box!important")?.as_slice(), Source::Inline);
        assert_eq!(cascade.compute(None).background, Color::default());
        assert_eq!(cascade.style.background_clip, BackgroundClip::Border);
        Ok(())
    }

    #[test]
    fn unsupported_background_layers_do_not_fall_back_to_a_solid_fill() {
        for css in [
            "background-clip:text", "background-clip:border-area", "background-clip:border-box,padding-box",
            "background-color:red content-box", "background:red url(test)", "background:linear-gradient(red,blue)",
            "background:padding-box border-box content-box", "background:blue red", "background:none none",
            "background:none, red", "background-image:url(test)", "background:", "background:red text",
        ] {
            assert!(matches!(declarations(css), Err(Unsupported(_))), "{css}");
        }
        assert!(matches!(declarations(&format!("{}background:red", "color:red;".repeat(255))), Err(Limit)));
    }

    #[test]
    fn logical_edges_compete_with_physical_declarations_per_side() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        cascade.apply(declarations("margin:1px;margin-block:-4px 7px!important;
            margin-inline-start:3px;padding-inline:8px 5px!important;padding-block:4px;
            margin-trim:block-end!important")?.as_slice(), Source::Sheet([0, 1, 0]));
        cascade.apply(declarations("margin-inline:auto 10%;margin-right:2px;margin-top:1px;
            margin-block-end:3px!important;padding:1px;padding-block-start:calc(10px - 3px);
            padding-left:2px!important;margin-trim:none")?.as_slice(), Source::Inline);
        let style = cascade.compute(None);
        assert_eq!(style.margin, [Length::Px(-4.), Length::Px(2.), Length::Px(3.), Length::Auto]);
        assert_eq!(style.padding, [Length::Px(7.), Length::Px(5.), Length::Px(1.), Length::Px(2.)]);
        assert_eq!(style.margin_trim, MarginTrim { block_start: false, block_end: true });
        Ok(())
    }

    #[test]
    fn logical_edges_reject_unknown_sides_and_malformed_shorthands() -> Result<()> {
        for value in ["block", "block-start block-end", "block-end  block-start"] {
            assert_eq!(MarginTrim::parse(value)?, MarginTrim { block_start: true, block_end: true });
        }
        for value in ["block-start block-start", "block none", "block block-end", "inline", ""] {
            assert!(matches!(MarginTrim::parse(value), Err(Unsupported(_))), "{value}");
        }
        for invalid in [
            "margin-block:1px 2px 3px", "padding-inline:", "padding-inline:auto", "padding-block-end:-1px",
            "margin-inline-before:5px", "padding-start:5px", "margin-block-start:1px 2px",
            "direction:rtl;margin-inline:10px", "writing-mode:vertical-lr;padding-block:1px",
        ] {
            assert!(matches!(declarations(invalid), Err(Unsupported(_))), "{invalid}");
        }
        assert!(matches!(declarations(&format!("{}padding-inline:0", "margin-left:0;".repeat(255))), Err(Limit)));
        Ok(())
    }

    #[test]
    fn horizontal_logical_sizes_share_the_physical_cascade_slots() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        assert_eq!((cascade.style.min_width, cascade.style.min_height), (Length::Auto, Length::Auto));
        assert_eq!((cascade.style.max_width, cascade.style.max_height), (None, None));
        cascade.apply(declarations("width:40px;min-height:30px!important;max-inline-size:25%;
            min-inline-size:3px;max-height:50px")?.as_slice(), Source::Sheet([1, 0, 0]));
        cascade.apply(declarations("max-width:50%;min-block-size:1px!important")?.as_slice(), Source::Sheet([0, 1, 0]));
        cascade.apply(declarations("inline-size:60px;width:90px;min-width:120px;min-inline-size:10px;
            height:20px;block-size:70px;min-block-size:auto;max-block-size:none")?.as_slice(), Source::Inline);
        let style = cascade.compute(None);
        assert_eq!(style.width, Length::Px(90.));
        assert_eq!(style.height, Length::Px(70.));
        assert_eq!(style.min_width, Length::Px(10.));
        assert_eq!(style.min_height, Length::Px(30.));
        assert_eq!(style.max_width, Some(Length::Percent(25.)));
        assert_eq!(style.max_height, None);
        Ok(())
    }

    #[test]
    fn sizing_uses_only_supported_directions_and_constraints() -> Result<()> {
        declarations("writing-mode:horizontal-tb;direction:ltr;max-width:none;min-inline-size:auto;
            max-block-size:calc(40% - 4px);min-height:0")?;
        for invalid in [
            "direction:rtl", "writing-mode:vertical-rl", "min-width:none", "max-height:auto",
            "min-inline-size:-2%", "max-block-size:-1px", "min-width:min-content", "height:fit-content",
        ] {
            assert!(matches!(declarations(invalid), Err(Unsupported(_))), "{invalid}");
        }
        Ok(())
    }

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
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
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
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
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
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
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

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn one_sheet_reflows_sizes_edges_and_borders_without_reparsing() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"div {inline-size:calc(50% - 2VW); min-width:1rem; max-block-size:10dvb;
            padding:1vmin 1vmax; margin-left:calc(1vi - 5px); border:solid calc(1svh - 3px)}")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        for (viewport, width, height, padding, margin, border) in [
            (TEST_VIEWPORT, 84., 60., [6., 8., 6., 8.], 3., 3.),
            (Viewport { width: 300, height: 900 }, 94., 90., [3., 9., 3., 9.], -2., 6.),
            (Viewport { width: 400, height: 200 }, 92., 20., [2., 4., 2., 4.], -1., 0.),
        ] {
            styles.begin_layout();
            let mut cascade = Cascade::user_agent(&element, viewport);
            cascade.apply(styles.rules.as_slice()[0].declarations.as_slice(), Source::Sheet([0, 0, 1]));
            let style = cascade.compute(None);
            assert_eq!(style.width.resolve(Some(200.)), Some(width));
            assert_eq!(style.min_width, Length::Px(16.));
            assert_eq!(style.max_height, Some(Length::Px(height)));
            assert_eq!(style.padding, padding.map(Length::Px));
            assert_eq!(style.margin[3], Length::Px(margin));
            assert_eq!(style.border.map(|b| b.width), [border; 4]);
        }
        for css in ["font-size:2em", "height:1lh", "border:solid 1ch", "border-width:calc(1vw + 0%)"] {
            assert!(matches!(declarations(css), Err(Unsupported(_))), "{css}");
        }
        Ok(())
    }

    #[test]
    fn layouts_renew_only_their_inline_and_matching_allowance() -> Result<()> {
        let mut styles = Styles::default();
        let sheet = b"div{height:5px}";
        let inline = "width:2px";
        styles.add(sheet)?;
        styles.add(" ".repeat(STYLE_BYTES - sheet.len() - 2 * inline.len()).as_bytes())?;
        for _ in 0..3 {
            styles.begin_layout();
            assert_eq!(styles.rules.as_slice().len(), 1);
            assert_eq!(styles.inline(inline)?.as_slice().len(), 1);
            assert_eq!(styles.inline(inline)?.as_slice().len(), 1);
            assert!(matches!(styles.inline(" "), Err(Limit)));
            charge(&mut styles.work, MATCH_WORK)?;
            assert_eq!(charge(&mut styles.work, 1), Err(Limit));
        }
        styles.begin_layout();
        styles.add(" ".repeat(2 * inline.len()).as_bytes())?;
        assert_eq!(styles.add(b" "), Err(Limit));
        styles.begin_layout();
        assert!(matches!(styles.inline(" "), Err(Limit)));
        Ok(())
    }

    #[test]
    fn failed_layout_keeps_its_cost_until_the_next_frame() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(" ".repeat(STYLE_BYTES - 2).as_bytes())?;
        assert!(matches!(styles.inline("/*"), Err(Unsupported("CSS comment"))));
        assert!(matches!(styles.inline(" "), Err(Limit)));
        styles.begin_layout();
        assert!(styles.inline("  ")?.as_slice().is_empty());
        Ok(())
    }

    #[test]
    fn unknown_tags_start_inline_before_the_author_cascade() -> Result<()> {
        for tag in ["unlisted", "user-widget", "item", "container"] {
            let element = Element { tag: tag.into(), attributes: Buf::new() };
            let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
            assert_eq!(cascade.style.display, Display::Inline, "{tag}");
            cascade.apply(declarations("display:block")?.as_slice(), Source::Sheet([0, 0, 1]));
            assert_eq!(cascade.style.display, Display::Block);
            cascade.apply(declarations("display:none")?.as_slice(), Source::Inline);
            assert_eq!(cascade.style.display, Display::None);
        }
        Ok(())
    }

    #[test]
    fn scripts_default_to_hidden_like_metadata() -> Result<()> {
        for tag in ["head", "style", "link", "meta", "title", "script", "div"] {
            let element = Element { tag: tag.into(), attributes: Buf::new() };
            let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
            assert_eq!(cascade.style.display, if tag == "div" { Display::Block } else { Display::None }, "{tag}");
            cascade.apply(declarations("display:block")?.as_slice(), Source::Inline);
            assert_eq!(cascade.style.display, Display::Block);
        }
        Ok(())
    }
}
