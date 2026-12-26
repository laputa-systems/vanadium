//! UTF-8 HTML tree construction and document serialization for static block documents.
//!
//! ```
//! let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
//! let tree = web_html::parse(&cx, b"<div>hello</div>")?;
//! assert_eq!(web_html::serialize(&tree)?, "<html><head></head><body><div>hello</div></body></html>");
//! # Ok::<(), web_dom::Error>(())
//! ```

mod token;

use js_engine::Context;
use token::Token;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Result, Tree};

fn space(c: char) -> bool { matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') }
fn void(tag: &str) -> bool { matches!(tag, "meta" | "link") }
fn metadata(tag: &str) -> bool { matches!(tag, "title" | "style" | "meta" | "link") }

#[derive(Clone, Copy, PartialEq)]
enum Mode { BeforeHtml, BeforeHead, Head, AfterHead, Body, AfterBody, AfterHtml }

fn implied(tree: &mut Tree<'_>, tag: &str) -> Result<()> {
    tree.append(Data::Element(Element { tag: tag.into(), attributes: Buf::new() }))
}

fn current_is(tree: &Tree<'_>, tag: &str) -> Result<bool> {
    Ok(matches!(&*tree.node(tree.current())?.data(), Data::Element(element) if element.tag == tag))
}

fn ensure_body(tree: &mut Tree<'_>, mode: &mut Mode) -> Result<()> {
    use Mode::*;
    if *mode == BeforeHtml {
        implied(tree, "html")?;
        *mode = BeforeHead;
    }
    if *mode == BeforeHead {
        implied(tree, "head")?;
        *mode = Head;
    }
    if *mode == Head {
        tree.close()?;
        *mode = AfterHead;
    }
    if *mode == AfterHead {
        implied(tree, "body")?;
        *mode = Body;
    }
    Ok(())
}

/// Parse a complete document. Reject markup requiring scripting or unsupported
/// insertion modes before exposing the tree to the rendering stages.
///
/// # Errors
/// Returns an unsupported markup error or a limit on input, depth, nodes or heap use.
pub fn parse<'a>(cx: &'a Context, bytes: &[u8]) -> Result<Tree<'a>> {
    use Mode::*;
    if bytes.len() > 1 << 20 { return Err(Limit); }
    let source = std::str::from_utf8(bytes).map_err(|_| Unsupported("document encoding"))?;
    if source.contains('\0') { return Err(Unsupported("null in HTML")); }
    let normalized = source.strip_prefix('\u{feff}').unwrap_or(source).replace("\r\n", "\n").replace('\r', "\n");
    let mut input = normalized.as_str();
    let mut tree = Tree::new(cx)?;
    let mut mode = BeforeHtml;
    let mut doctype = false;
    while !input.is_empty() {
        let token = token::next(&mut input)?;
        match token {
            Token::Doctype if mode == BeforeHtml && !doctype => {
                tree.append(Data::Doctype)?;
                doctype = true;
            }
            Token::Doctype => return Err(Unsupported("misplaced doctype")),
            Token::Comment(comment) => {
                if matches!(mode, AfterBody | AfterHtml) { return Err(Unsupported("trailing comment")); }
                tree.append(Data::Comment(comment))?;
            }
            Token::Text(mut text) => {
                if matches!(mode, BeforeHtml | BeforeHead) {
                    text = text.trim_start_matches(space).into();
                    if text.is_empty() { continue; }
                }
                if mode != Body && !text.chars().all(space) {
                    if matches!(mode, AfterBody | AfterHtml) { return Err(Unsupported("trailing text")); }
                    let prefix = text.len() - text.trim_start_matches(space).len();
                    if prefix > 0 { tree.append(Data::Text(text[..prefix].into()))?; }
                    text = text[prefix..].into();
                    ensure_body(&mut tree, &mut mode)?;
                }
                tree.append(Data::Text(text))?;
            }
            Token::End(tag) => {
                match tag.as_str() {
                    "head" if mode == Head => {
                        tree.close()?;
                        mode = AfterHead;
                    }
                    "body" | "html" => {
                        ensure_body(&mut tree, &mut mode)?;
                        if current_is(&tree, "p")? { tree.close()?; }
                        if !current_is(&tree, "body")? { return Err(Unsupported("unclosed container")); }
                        mode = if tag == "body" { AfterBody } else { AfterHtml };
                    }
                    _ if mode == Body => {
                        if tag != "p" && current_is(&tree, "p")? { tree.close()?; }
                        if !current_is(&tree, &tag)? { return Err(Unsupported("mismatched closing tag")); }
                        tree.close()?;
                    }
                    _ => return Err(Unsupported("HTML closing tag")),
                }
            }
            Token::Start(element) => {
                let tag = element.tag.clone();
                if tag == "script" { return Err(Unsupported("page scripts")); }
                if mode == BeforeHtml && tag != "html" {
                    implied(&mut tree, "html")?;
                    mode = BeforeHead;
                }
                if mode == BeforeHead && tag != "head" {
                    implied(&mut tree, "head")?;
                    mode = Head;
                }
                if mode == Head && !metadata(&tag) {
                    tree.close()?;
                    mode = AfterHead;
                }
                if mode == AfterHead && tag != "body" {
                    if metadata(&tag) { return Err(Unsupported("metadata after head")); }
                    ensure_body(&mut tree, &mut mode)?;
                }
                match tag.as_str() {
                    "html" if mode == BeforeHtml => mode = BeforeHead,
                    "head" if mode == BeforeHead => mode = Head,
                    "body" if mode == AfterHead => mode = Body,
                    "meta" if mode == Head => {
                        if element.attr("http-equiv").is_some()
                            || element.attr("charset").is_some_and(|s| !s.eq_ignore_ascii_case("utf-8")) {
                            return Err(Unsupported("document metadata"));
                        }
                    }
                    "title" if mode == Head => {}
                    "style" | "link" if matches!(mode, Head | Body) => {}
                    "div" | "p" | "section" | "article" | "header" | "footer" | "main" | "aside"
                        | "nav" | "address" if mode == Body => {
                        if current_is(&tree, "p")? { tree.close()?; }
                    }
                    _ => return Err(Unsupported("HTML element or insertion mode")),
                }
                tree.append(Data::Element(element))?;
                if void(&tag) {
                    tree.close()?;
                } else if matches!(tag.as_str(), "style" | "title") {
                    let text = token::raw(&mut input, &tag)?;
                    if !text.is_empty() { tree.append(Data::Text(text))?; }
                    tree.close()?;
                }
            }
        }
    }
    ensure_body(&mut tree, &mut mode)?;
    while tree.current() != 0 { tree.close()?; }
    tree.close()?;
    Ok(tree)
}

fn escape(out: &mut String, text: &str, attr: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attr => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

/// Serialize the constructed tree, including implied elements and normalized attributes.
///
/// # Errors
/// Returns a limit if the tree is unavailable or the output exceeds 8 MiB.
pub fn serialize(tree: &Tree<'_>) -> Result<String> {
    let mut out = String::new();
    let mut open = 0;
    for i in 1..tree.count() {
        let node = tree.node(i)?;
        match &*node.data() {
            Data::Document => {}
            Data::Doctype => out.push_str("<!DOCTYPE html>"),
            Data::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
            Data::Text(text) => {
                if matches!(&*tree.node(open)?.data(), Data::Element(e) if e.tag == "style") {
                    out.push_str(text);
                } else {
                    escape(&mut out, text, false);
                }
            }
            Data::Element(element) => {
                out.push('<');
                out.push_str(&element.tag);
                for (name, value) in element.attributes.as_slice() {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    escape(&mut out, value, true);
                    out.push('"');
                }
                out.push('>');
                if !void(&element.tag) { open = i; }
            }
        }
        while open != 0 {
            let parent = tree.node(open)?;
            if parent.end() != i + 1 { break; }
            if let Data::Element(element) = &*parent.data() {
                out.push_str("</");
                out.push_str(&element.tag);
                out.push('>');
            }
            open = parent.parent().ok_or(Limit)?;
        }
        if out.len() > 8 << 20 { return Err(Limit); }
    }
    Ok(out)
}
