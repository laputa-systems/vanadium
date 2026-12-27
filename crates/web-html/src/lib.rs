//! UTF-8 HTML tree construction and document serialization for static documents.
//!
//! Picture, source, img, canvas and iframe retain their markup. The parser
//! rejects image resource attributes and frame navigation, including srcdoc.
//! It creates neither image data, canvas graphics nor child browsing contexts.
//!
//! ```
//! let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
//! let tree = web_html::parse(&cx, b"<div>hello</div>")?;
//! assert_eq!(web_html::serialize(&tree)?, "<html><head></head><body><div>hello</div></body></html>");
//! # Ok::<(), web_dom::Error>(())
//! ```

mod entities;
mod flow;
mod script;
mod token;

use js_engine::Context;
use token::Token;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, MAX_NODES, Result, Tree};

fn space(c: char) -> bool { matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') }
fn void(tag: &str) -> bool { matches!(tag, "meta" | "link" | "br" | "hr" | "wbr" | "input" | "img" | "source" | "col") }
fn raw_text(tag: &str) -> bool { matches!(tag, "style" | "script" | "iframe") }
fn metadata(tag: &str) -> bool { matches!(tag, "title" | "style" | "meta" | "link" | "script") }

#[derive(Clone, Copy, PartialEq)]
enum Mode { BeforeHtml, BeforeHead, Head, AfterHead, Body, AfterBody, AfterHtml }

fn implied(tree: &mut Tree<'_>, tag: &str) -> Result<()> {
    tree.append(Data::Element(Element { tag: tag.into(), attributes: Buf::new() }))
}

fn current_is(tree: &Tree<'_>, tag: &str) -> Result<bool> {
    Ok(matches!(&*tree.node(tree.current())?.data(), Data::Element(element) if element.tag == tag))
}

// Outside tables we append in preorder. A late stylesheet can still be inserted
// in head, and trailing whitespace still belongs to body. Buffer their siblings
// until no more children can arrive.
#[derive(Default)]
struct Siblings(Buf<std::cell::Cell<Option<Data>>>);

impl Siblings {
    fn push(&mut self, node: Data) -> Result<()> {
        if self.0.as_slice().len() >= MAX_NODES { return Err(Limit); }
        self.0.push(std::cell::Cell::new(Some(node)));
        Ok(())
    }

    fn flush(&mut self, tree: &mut Tree<'_>) -> Result<()> {
        for entry in self.0.as_slice() { tree.append(entry.take().ok_or(Limit)?)?; }
        self.0 = Buf::new();
        Ok(())
    }
}

// https://encoding.spec.whatwg.org/#names-and-labels
fn utf8_label(label: &str) -> bool {
    let label = label.trim_matches(space);
    ["utf-8", "utf8", "unicode-1-1-utf-8", "unicode11utf8", "unicode20utf8", "x-unicode20utf8"]
        .iter().any(|name| label.eq_ignore_ascii_case(name))
}

fn utf8_content_type(content: &str) -> bool {
    let Some((mime, mut rest)) = content.split_once(';') else { return false };
    if !mime.trim_matches(space).eq_ignore_ascii_case("text/html") { return false; }
    // HTML's meta encoding extraction uses the first charset assignment.
    // A matching ASCII word always ends on a UTF-8 character boundary.
    const NAME: &[u8] = b"charset";
    while let Some(i) = rest.as_bytes().windows(NAME.len()).position(|s| s.eq_ignore_ascii_case(NAME)) {
        rest = rest[i + NAME.len()..].trim_start_matches(space);
        let Some(value) = rest.strip_prefix('=') else { continue };
        let value = value.trim_start_matches(space);
        if let Some(quote @ ('\'' | '"')) = value.chars().next() {
            return value[1..].split_once(quote).is_some_and(|(label, _)| utf8_label(label));
        }
        let end = value.find(|c| space(c) || c == ';').unwrap_or(value.len());
        return utf8_label(&value[..end]);
    }
    false
}

fn supported_metadata(element: &Element) -> bool {
    let pragma = element.attr("http-equiv");
    // Charset takes precedence only for encoding declarations. It must
    // never suppress an unsupported directive such as refresh or CSP.
    if pragma.is_some_and(|name| !name.eq_ignore_ascii_case("content-type")) { return false; }
    if let Some(label) = element.attr("charset") { return utf8_label(label); }
    pragma.is_none() || element.attr("content").is_some_and(utf8_content_type)
}

fn ensure_body(tree: &mut Tree<'_>, mode: &mut Mode, siblings: &mut Siblings) -> Result<()> {
    use Mode::*;
    if *mode == BeforeHtml {
        implied(tree, "html")?;
        *mode = BeforeHead;
    }
    if *mode == BeforeHead {
        implied(tree, "head")?;
        *mode = Head;
    }
    if matches!(*mode, Head | AfterHead) {
        tree.close()?;
        siblings.flush(tree)?;
        implied(tree, "body")?;
        *mode = Body;
    }
    Ok(())
}

/// Parse a complete document. Reject markup requiring scripting or unsupported
/// insertion modes before exposing the tree to the rendering stages.
///
/// # Errors
/// Returns an unsupported markup error or a limit on input, nodes or heap use.
pub fn parse<'a>(cx: &'a Context, bytes: &[u8]) -> Result<Tree<'a>> {
    parse_with_scripts(cx, bytes, |_, _| Err(Unsupported("page scripts")))
}

/// Parse a document and pause after each executable inline classic script.
/// The callback sees its text in the tree and no subsequent tokens. Scripts
/// that reach end of input without a closing tag do not execute.
///
/// ```
/// # let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
/// let mut seen = 0;
/// let tree = web_html::parse_with_scripts(&cx, b"<script>1</script><div></div>", |tree, text| {
///     assert_eq!(text, "1");
///     seen = tree.count();
///     Ok::<(), web_dom::Error>(())
/// })?;
/// assert_eq!(tree.count(), seen + 2); // implied body and div
/// # Ok::<(), web_dom::Error>(())
/// ```
///
/// # Errors
/// Returns markup and resource errors or the first callback failure.
pub fn parse_with_scripts<'a, E: From<web_dom::Error>>(
    cx: &'a Context,
    bytes: &[u8],
    mut run: impl FnMut(&Tree<'a>, &str) -> std::result::Result<(), E>,
) -> std::result::Result<Tree<'a>, E> {
    parse_with_script_sources(cx, bytes, |tree, source| match source {
        Script::Inline(text) => run(tree, text),
        Script::External(_) => Err(Unsupported("external script").into()),
    })
}

/// Source of a parser-blocking classic script.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Script<'a> {
    /// Literal script data in the document.
    Inline(&'a str),
    /// A decoded src attribute, relative to the document URL.
    External(&'a str),
}

/// Pause parsing for each complete classic script.
/// The caller resolves external references against the document. When src is
/// present, child text remains in the tree but never supplies executable code.
///
/// ```
/// # let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
/// let html = b"<script src='a.js'>ignored</script><script>1</script>";
/// let mut expected = [web_html::Script::External("a.js"), web_html::Script::Inline("1")].into_iter();
/// web_html::parse_with_script_sources(&cx, html, |_, source| {
///     assert_eq!(expected.next(), Some(source));
///     Ok::<(), web_dom::Error>(())
/// })?;
/// assert_eq!(expected.len(), 0);
/// # Ok::<(), web_dom::Error>(())
/// ```
///
/// # Errors
/// Returns markup and resource errors or the first callback failure.
pub fn parse_with_script_sources<'a, E: From<web_dom::Error>>(
    cx: &'a Context,
    bytes: &[u8],
    mut run: impl FnMut(&Tree<'a>, Script<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<Tree<'a>, E> {
    parse_with_events(cx, bytes, |tree, event| match event {
        ParseEvent::DocumentStart => Ok(()),
        ParseEvent::Script(source) => run(tree, source),
    })
}

/// Points at which the parser exposes the live document to its caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseEvent<'a> {
    /// The empty document, before the first token or implied element.
    DocumentStart,
    /// A complete parser-blocking classic script.
    Script(Script<'a>),
}

/// Parse HTML, pausing once at document start and then at each executable script.
/// Input size and encoding are checked before creating the document. Every
/// callback sees the same tree, including only nodes inserted so far.
///
/// # Errors
/// Returns markup and resource errors or the first callback failure.
pub fn parse_with_events<'a, E: From<web_dom::Error>>(
    cx: &'a Context,
    bytes: &[u8],
    mut run: impl FnMut(&Tree<'a>, ParseEvent<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<Tree<'a>, E> {
    use Mode::*;
    if bytes.len() > 1 << 20 { return Err(Limit.into()); }
    let source = std::str::from_utf8(bytes).map_err(|_| Unsupported("document encoding"))?;
    if source.contains('\0') { return Err(Unsupported("null in HTML").into()); }
    let normalized = source.strip_prefix('\u{feff}').unwrap_or(source).replace("\r\n", "\n").replace('\r', "\n");
    let mut input = normalized.as_str();
    let mut tree = Tree::new(cx)?;
    run(&tree, ParseEvent::DocumentStart)?;
    let mut mode = BeforeHtml;
    let mut siblings = Siblings::default();
    let mut trailing = Siblings::default();
    let mut doctype = false;
    let mut scripts = script::Budget::new();
    let mut flow = flow::Flow::new();
    let mut skip_newline = false;
    while !input.is_empty() {
        let token = match token::next(&mut input)? {
            Token::End(tag) if tag == "br" => Token::Start(Element { tag, attributes: Buf::new() }),
            other => other,
        };
        let after_pre = std::mem::take(&mut skip_newline);
        if flow.in_table() {
            cx.poll().map_err(|_| Limit)?;
            flow.prepare_table_token(&mut tree, &token)?;
        }
        match token {
            Token::Doctype if mode == BeforeHtml && !doctype => {
                tree.append(Data::Doctype)?;
                doctype = true;
            }
            Token::Doctype => return Err(Unsupported("misplaced doctype").into()),
            Token::Comment(comment) => {
                flow.flush(&mut tree)?;
                match mode {
                    AfterHead | AfterBody => siblings.push(Data::Comment(comment))?,
                    AfterHtml => trailing.push(Data::Comment(comment))?,
                    _ => flow.append_content(&mut tree, Data::Comment(comment))?,
                }
            }
            Token::Text(mut text) => {
                if after_pre && text.starts_with('\n') {
                    text.remove(0);
                    if text.is_empty() { continue; }
                }
                if matches!(mode, BeforeHtml | BeforeHead) {
                    text = text.trim_start_matches(space).into();
                    if text.is_empty() { continue; }
                }
                if mode != Body && !text.chars().all(space) {
                    if matches!(mode, AfterBody | AfterHtml) { return Err(Unsupported("trailing text").into()); }
                    let prefix = text.len() - text.trim_start_matches(space).len();
                    if prefix > 0 {
                        let spaces = Data::Text(text[..prefix].into());
                        if mode == AfterHead { siblings.push(spaces)?; } else { tree.append(spaces)?; }
                    }
                    text = text[prefix..].into();
                    ensure_body(&mut tree, &mut mode, &mut siblings)?;
                }
                match mode {
                    Body => flow.body_text(cx, &mut tree, text)?,
                    AfterHead => siblings.push(Data::Text(text))?,
                    _ => tree.append(Data::Text(text))?,
                }
            }
            Token::End(tag) => {
                match tag.as_str() {
                    "head" if mode == Head => mode = AfterHead,
                    "body" | "html" if flow.in_select() || flow.in_table() => {}
                    "body" | "html" => {
                        flow.flush(&mut tree)?;
                        ensure_body(&mut tree, &mut mode, &mut siblings)?;
                        // These end tags switch insertion mode without popping
                        // the stack. Following whitespace uses the current node.
                        mode = if tag == "body" { AfterBody } else { AfterHtml };
                    }
                    "wbr" | "hr" | "input" | "textarea" if mode == Body => {}
                    "img" | "image" | "source" | "iframe" if !matches!(mode, AfterBody | AfterHtml) => {}
                    "form" | "button" | "input" | "textarea" | "label" | "select" | "option" | "optgroup" | "datalist"
                        if matches!(mode, BeforeHtml | BeforeHead | Head | AfterHead) => {}
                    _ if mode == Body => flow.end(&mut tree, &tag)?,
                    _ => return Err(Unsupported("HTML closing tag").into()),
                }
            }
            Token::Start(mut element) => {
                // In the HTML body the obsolete image start tag is reprocessed as img.
                if element.tag == "image" { element.tag = "img".into(); }
                let tag = element.tag.clone();
                if mode == BeforeHtml && tag != "html" {
                    implied(&mut tree, "html")?;
                    mode = BeforeHead;
                }
                if mode == BeforeHead && tag != "head" {
                    implied(&mut tree, "head")?;
                    mode = Head;
                }
                if mode == Head && !metadata(&tag) {
                    mode = AfterHead;
                }
                if mode == AfterHead && tag != "body" && !metadata(&tag) {
                    ensure_body(&mut tree, &mut mode, &mut siblings)?;
                }
                let mut external = None;
                let mut start = flow::Start::Insert;
                match tag.as_str() {
                    "html" if mode == BeforeHtml => mode = BeforeHead,
                    "head" if mode == BeforeHead => mode = Head,
                    "body" if mode == AfterHead => {
                        tree.close()?;
                        siblings.flush(&mut tree)?;
                        mode = Body;
                    }
                    "meta" if matches!(mode, Head | AfterHead | Body) => {
                        if !supported_metadata(&element) { return Err(Unsupported("document metadata").into()); }
                    }
                    "script" if matches!(mode, Head | AfterHead | Body) => external = script::classic(&element)?,
                    "title" | "style" | "link" if matches!(mode, Head | AfterHead | Body) => {}
                    "img" | "source" if element.attr("src").is_some() || element.attr("srcset").is_some()
                        || element.attr("attributionsrc").is_some() => {
                        return Err(Unsupported("image resource").into());
                    }
                    "iframe" if element.attr("src").is_some() || element.attr("srcdoc").is_some() => {
                        return Err(Unsupported("iframe navigation").into());
                    }
                    "input" if element.attr("type").is_some_and(|value| value.eq_ignore_ascii_case("image")) => {
                        return Err(Unsupported("image input").into());
                    }
                    "input" if element.attr("type").is_some_and(|value| value.eq_ignore_ascii_case("hidden"))
                        && flow.restricted_table_parent(&tree)? => {}
                    _ if mode == Body => {
                        start = flow.start(cx, &mut tree, &tag, doctype)?;
                        if matches!(start, flow::Start::Ignore) { continue; }
                    }
                    _ => return Err(Unsupported("HTML element or insertion mode").into()),
                }
                flow.flush(&mut tree)?;
                if flow::formatting_tag(&tag) { flow.remember_formatting(&tree, &element)?; }
                if matches!(start, flow::Start::Foster) || flow.fostering() {
                    flow.insert_foster(&mut tree, Data::Element(element))?;
                } else {
                    tree.append(Data::Element(element))?;
                }
                skip_newline = matches!(tag.as_str(), "pre" | "listing");
                if void(&tag) || matches!(start, flow::Start::InsertClosed) {
                    flow.close_content(&mut tree)?;
                } else if tag == "script" {
                    let data = token::script(&mut input)?;
                    let text = match data {
                        token::ScriptData::Closed(text) | token::ScriptData::Eof(text) => text,
                    };
                    if !text.is_empty() { flow.append_content(&mut tree, Data::Text(text.into()))?; }
                    flow.close_content(&mut tree)?;
                    let source = match (data, external.as_deref()) {
                        (token::ScriptData::Eof(_), _) => None,
                        (_, Some(reference)) => Some(Script::External(reference)),
                        (_, None) if text.is_empty() => None,
                        (_, None) => Some(Script::Inline(text)),
                    };
                    scripts.charge(if source.is_some() { tree.count() } else { 0 })?;
                    if let Some(source) = source {
                        tree.checkpoint()?;
                        run(&tree, ParseEvent::Script(source))?;
                    }
                } else if raw_text(&tag) || matches!(tag.as_str(), "title" | "textarea") {
                    let text = token::raw(&mut input, &tag)?;
                    if !text.is_empty() { flow.append_content(&mut tree, Data::Text(text))?; }
                    flow.close_content(&mut tree)?;
                }
            }
        }
    }
    flow.flush(&mut tree)?;
    ensure_body(&mut tree, &mut mode, &mut siblings)?;
    if matches!(mode, AfterBody | AfterHtml) {
        while !current_is(&tree, "body")? {
            if tree.current() == 0 { return Err(Limit.into()); }
            tree.close()?;
        }
        tree.close()?;
        siblings.flush(&mut tree)?;
    }
    while tree.current() != 0 { tree.close()?; }
    trailing.flush(&mut tree)?;
    tree.close()?;
    Ok(tree)
}

#[derive(Default)]
struct Output(String);

enum TextMode { Raw, Text, Attribute }

impl Output {
    fn write(&mut self, text: &str) -> Result<()> {
        if text.len() > (8 << 20) - self.0.len() { return Err(Limit); }
        self.0.try_reserve(text.len()).map_err(|_| Limit)?;
        self.0.push_str(text);
        Ok(())
    }

    fn text<E: From<web_dom::Error>>(&mut self, mut text: &str, mode: TextMode,
        poll: &mut impl FnMut() -> std::result::Result<(), E>) -> std::result::Result<(), E> {
        while !text.is_empty() {
            let (chunk, rest) = text.split_at(text.floor_char_boundary(4096));
            match mode {
                TextMode::Raw => self.write(chunk)?,
                TextMode::Text | TextMode::Attribute => self.escape(chunk, matches!(mode, TextMode::Attribute))?,
            }
            text = rest;
            if !text.is_empty() { poll()?; }
        }
        Ok(())
    }

    fn escape(&mut self, text: &str, attr: bool) -> Result<()> {
        let mut start = 0;
        for (i, c) in text.char_indices() {
            let replacement = match c {
                '&' => "&amp;",
                '\u{a0}' => "&nbsp;",
                '"' if attr => "&quot;",
                '<' => "&lt;",
                '>' => "&gt;",
                _ => continue,
            };
            self.write(&text[start..i])?;
            self.write(replacement)?;
            start = i + c.len_utf8();
        }
        self.write(&text[start..])
    }
}

/// Serialize the constructed tree, including implied elements and normalized attributes.
///
/// # Errors
/// Returns a limit if the tree is unavailable or the output exceeds 8 MiB.
pub fn serialize(tree: &Tree<'_>) -> Result<String> {
    outer_html(tree, 0, || Ok(()))
}

/// Serialize one complete subtree in its original parent context. Node zero
/// selects the document. The poll callback may cancel but must not mutate the tree.
///
/// # Errors
/// Returns a limit for invalid node numbers or ranges and output over 8 MiB.
/// Propagates the first callback failure without publishing partial markup.
pub fn outer_html<E: From<web_dom::Error>>(tree: &Tree<'_>, number: usize,
    mut poll: impl FnMut() -> std::result::Result<(), E>) -> std::result::Result<String, E> {
    poll()?;
    let mut out = Output::default();
    let count = tree.count();
    if tree.current() != 0 || tree.node(0)?.end() != count { return Err(Limit.into()); }
    let root = tree.node(number)?;
    let end = root.end();
    if end <= number || end > count { return Err(Limit.into()); }
    let base = if number == 0 { 0 } else { root.parent().filter(|&p| p < number).ok_or(Limit)? };
    let mut open = base;
    for i in number.max(1)..end {
        poll()?;
        let node = tree.node(i)?;
        if node.parent() != Some(open) || node.end() <= i || node.end() > end
            || node.end() > tree.node(open)?.end() { return Err(Limit.into()); }
        match &*node.data() {
            Data::Document => return Err(Limit.into()),
            Data::Doctype => out.write("<!DOCTYPE html>")?,
            Data::Comment(text) => {
                out.write("<!--")?;
                out.text(text, TextMode::Raw, &mut poll)?;
                out.write("-->")?;
            }
            Data::Text(text) => {
                if matches!(&*tree.node(open)?.data(), Data::Element(e) if raw_text(&e.tag)) {
                    out.text(text, TextMode::Raw, &mut poll)?;
                } else {
                    out.text(text, TextMode::Text, &mut poll)?;
                }
            }
            Data::Element(element) => {
                out.write("<")?;
                out.write(&element.tag)?;
                for (name, value) in element.attributes.as_slice() {
                    out.write(" ")?;
                    out.write(name)?;
                    out.write("=\"")?;
                    out.text(value, TextMode::Attribute, &mut poll)?;
                    out.write("\"")?;
                }
                out.write(">")?;
                if !void(&element.tag) { open = i; }
            }
        }
        if open != i && node.end() != i + 1 { return Err(Limit.into()); }
        while open != base {
            let parent = tree.node(open)?;
            if parent.end() != i + 1 { break; }
            poll()?;
            let Data::Element(element) = &*parent.data() else { return Err(Limit.into()) };
            out.write("</")?;
            out.write(&element.tag)?;
            out.write(">")?;
            open = parent.parent().filter(|&p| p < open).ok_or(Limit)?;
        }
    }
    if open != base { return Err(Limit.into()); }
    poll()?;
    Ok(out.0)
}

#[test]
fn utf8_metadata_preserves_labels_and_attributes() {
    let cx = Context::new(8 << 20, true).unwrap();
    for label in ["utf8", "UTF-8", "uNIcode-1-1-Utf-8", "UNICODE11UTF8", "unicode20utf8", "x-Unicode20Utf8"] {
        let source = format!("<meta charset=\"{label}\"><p>Résumé");
        let tree = parse(&cx, source.as_bytes()).unwrap();
        assert_eq!(serialize(&tree).unwrap(),
            format!("<html><head><meta charset=\"{label}\"></head><body><p>Résumé</p></body></html>"));
        for quoted in [label.to_owned(), format!("' {label}\t'"), format!("&quot;{label}&quot;")] {
            let source = format!("<meta content=\"TEXT/HTML; x=y; ChArSeT = {quoted}; z=w\" http-equiv=Content-Type>");
            parse(&cx, source.as_bytes()).unwrap();
        }
    }
    let tree = parse(&cx, b"<meta charset=' \t\n\x0c&#13;UTF8 ' CHARSET=latin1>").unwrap();
    assert_eq!(serialize(&tree).unwrap(), "<html><head><meta charset=\" \t\n\x0c\rUTF8 \"></head><body></body></html>");
}

#[test]
fn charset_precedes_the_encoding_pragma_and_first_duplicate_wins() {
    let cx = Context::new(8 << 20, false).unwrap();
    let source = concat!("<meta http-equiv=content-type content='text/html;charset=latin1' charset=utf8>",
        "<meta content='text/html; charsetHint=x; charset=utf8; charset=latin1' content=x http-equiv=Content-Type>");
    let tree = parse(&cx, source.as_bytes()).unwrap();
    assert_eq!(serialize(&tree).unwrap(), concat!("<html><head>",
        "<meta http-equiv=\"content-type\" content=\"text/html;charset=latin1\" charset=\"utf8\">",
        "<meta content=\"text/html; charsetHint=x; charset=utf8; charset=latin1\" http-equiv=\"Content-Type\">",
        "</head><body></body></html>"));
}

#[test]
fn unsupported_metadata_cannot_be_hidden_by_an_encoding_label() {
    let cx = Context::new(8 << 20, false).unwrap();
    for source in [
        "<meta charset=''>", "<meta charset=utf_8>", "<meta charset='utf 8'>", "<meta charset='utf8\u{b}'>",
        "<meta charset='\u{a0}utf-8'>", "<meta charset=utf-16 charset=utf8>",
        "<meta charset=latin1 http-equiv=content-type content='text/html;charset=utf8'>",
        "<meta http-equiv=content-type content='text/html;charset=latin1; charset=utf8'>",
        "<meta http-equiv=content-type content='text/html;charset=\"utf8'>",
        "<meta http-equiv=content-type content='text/html'>", "<meta http-equiv=content-type>",
        "<meta http-equiv=refresh content='0;url=next' charset=utf8>",
        "<meta charset=utf8 http-equiv=Content-Security-Policy content='default-src none'>",
    ] {
        assert!(matches!(parse(&cx, source.as_bytes()), Err(Unsupported("document metadata"))), "{source}");
    }
    assert!(matches!(parse(&cx, b"<meta charset=utf8>\xff"), Err(Unsupported("document encoding"))));
}

#[test]
fn implied_closures_reach_the_node_budget_without_truncation() {
    let cx = Context::new(32 << 20, false).unwrap();
    let depth = MAX_NODES - 4; // document, html, head, body
    let mut source = "<div>".repeat(depth);
    {
        let tree = parse(&cx, source.as_bytes()).unwrap();
        cx.heap().collect();
        assert_eq!(tree.count(), MAX_NODES);
        assert_eq!(tree.current(), 0);
        for i in 4..MAX_NODES {
            let node = tree.node(i).unwrap();
            assert_eq!(node.parent(), Some(i - 1));
            assert_eq!(node.end(), MAX_NODES);
        }
        assert_eq!(serialize(&tree).unwrap(),
            format!("<html><head></head><body>{source}{}</body></html>", "</div>".repeat(depth)));
    }
    source.push_str("x");
    assert!(matches!(parse(&cx, source.as_bytes()), Err(Limit)));
}

#[test]
fn scripts_see_only_controls_inserted_so_far() {
    let cx = Context::new(8 << 20, true).unwrap();
    let html = concat!("<form><input name=q value='a&amp;b'><textarea>&#10;<script>text</script></textarea>",
        "<script>first</script><button>Go</button><script>second</script></form>");
    let mut calls = 0;
    let tree = parse_with_scripts(&cx, html.as_bytes(), |tree, script| -> Result<()> {
        cx.heap().collect();
        let form = tree.current();
        assert!(current_is(tree, "form")?);
        assert_eq!(tree.node(form)?.end(), tree.count());
        let mut children = tree.nodes().children(form)?;
        let (number, input) = children.next().unwrap()?;
        assert_eq!(input.end(), number + 1);
        let Data::Element(element) = &*input.data() else { unreachable!() };
        assert_eq!(element.tag, "input");
        if calls == 0 {
            assert_eq!(script, "first");
            assert_eq!(element.attr("value"), Some("a&b"));
            input.update_attribute("value", Some("changed"), web_dom::ATTRIBUTE_BUDGET)?;
        } else {
            assert_eq!(script, "second");
            assert_eq!(element.attr("value"), Some("changed"));
        }
        let (number, area) = children.next().unwrap()?;
        assert!(matches!(&*area.data(), Data::Element(e) if e.tag == "textarea"));
        assert_eq!(area.end(), number + 2);
        assert!(matches!(&*tree.node(number + 1)?.data(), Data::Text(t) if t == "<script>text</script>"));
        assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Element(e) if e.tag == "script"));
        if calls == 1 {
            assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Element(e) if e.tag == "button"));
            assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Element(e) if e.tag == "script"));
        }
        assert!(children.next().is_none());
        calls += 1;
        Ok(())
    }).unwrap();
    assert_eq!(calls, 2);
    assert!(serialize(&tree).unwrap().contains("<input name=\"q\" value=\"changed\"><textarea>&lt;script&gt;text&lt;/script&gt;</textarea>"));
}

#[test]
fn inputs_consume_exactly_one_node_each() {
    let cx = Context::new(32 << 20, false).unwrap();
    let mut html = format!("<form>{}", "<input>".repeat(MAX_NODES - 5));
    assert_eq!(parse(&cx, html.as_bytes()).unwrap().count(), MAX_NODES);
    html.push_str("<input>");
    assert!(matches!(parse(&cx, html.as_bytes()), Err(Limit)));
}

#[test]
fn subtree_cancellation_can_interrupt_a_single_long_text_node() {
    let cx = Context::new(8 << 20, false).unwrap();
    let html = format!("<p>{}</p>", "&".repeat(20_000));
    let tree = parse(&cx, html.as_bytes()).unwrap();
    let mut polls = 0;
    let result = outer_html(&tree, 5, || {
        polls += 1;
        if polls == 4 { return Err(Unsupported("cancelled")); }
        Ok(())
    });
    assert_eq!(result, Err(Unsupported("cancelled")));
    assert_eq!(polls, 4);
    assert_eq!(outer_html(&tree, 5, || Ok::<_, web_dom::Error>(())).unwrap(), "&amp;".repeat(20_000));
    assert_eq!(outer_html(&tree, tree.count(), || Ok(())), Err(Limit));
}

#[test]
fn raw_runs_poll_inside_comments_and_raw_text_elements() {
    let cx = Context::new(8 << 20, false).unwrap();
    let text = format!("{}😀{}", "x".repeat(4095), "🐚<&>".repeat(2000));
    for (html, number, expected) in [
        (format!("<!--{text}-->"), 1, format!("<!--{text}-->")),
        (format!("<style>{text}</style>"), 4, text.clone()),
        (format!("<script>{text}</script>"), 4, text.clone()),
        (format!("<iframe>{text}</iframe>"), 5, text.clone()),
    ] {
        let tree = parse_with_scripts(&cx, html.as_bytes(), |_, _| Ok::<_, web_dom::Error>(())).unwrap();
        let mut polls = 0;
        let result = outer_html(&tree, number, || {
            polls += 1;
            if polls == 4 { return Err(Unsupported("cancelled")); }
            Ok(())
        });
        assert_eq!(result, Err(Unsupported("cancelled")));
        assert_eq!(polls, 4);
        assert_eq!(outer_html(&tree, number, || Ok::<_, web_dom::Error>(())).unwrap(), expected);
    }
}

#[test]
fn serialization_requires_complete_subtree_ranges() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut tree = Tree::new(&cx).unwrap();
    implied(&mut tree, "html").unwrap();
    assert_eq!(serialize(&tree), Err(Limit));
    tree.close().unwrap();
    assert_eq!(serialize(&tree), Err(Limit));
    tree.close().unwrap();
    assert_eq!(serialize(&tree).unwrap(), "<html></html>");
}

#[test]
fn document_start_precedes_all_tokens_and_can_abort_parsing() {
    let cx = Context::new(8 << 20, false).unwrap();
    let html = b"<!doctype html><!--first--><script>1</script>";
    let mut events = 0;
    let tree = parse_with_events(&cx, html, |tree, event| -> Result<()> {
        match events {
            0 => {
                assert_eq!(event, ParseEvent::DocumentStart);
                assert_eq!(tree.count(), 1);
                assert_eq!(tree.node(0)?.end(), 1);
                assert_eq!(serialize(tree)?, "");
            }
            1 => {
                assert_eq!(event, ParseEvent::Script(Script::Inline("1")));
                assert!(matches!(&*tree.node(1)?.data(), Data::Doctype));
            }
            _ => panic!("unexpected parser callback"),
        }
        events += 1;
        Ok(())
    }).unwrap();
    assert_eq!(events, 2);
    assert!(serialize(&tree).unwrap().contains("<body></body>"));
    let failed = parse_with_events(&cx, b"<unrecognized>", |_, event| {
        assert_eq!(event, ParseEvent::DocumentStart);
        Err(Limit)
    });
    assert!(matches!(failed, Err(Limit)));
    let malformed: Result<_> = parse_with_events(&cx, b"\xff", |_, _| panic!("invalid encoding"));
    assert!(matches!(malformed, Err(Unsupported("document encoding"))));
}
