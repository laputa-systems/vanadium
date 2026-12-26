//! The open body elements follow the tree's parent links. Cache the active
//! paragraph in button scope and track the parser's separate form pointer.

use super::implied;
use web_dom::{Data, Result, Tree};
use web_dom::Error::{Limit, Unsupported};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Block, Heading, Paragraph, Item, Description, Pre, Rule, Leaf, Formatting, Inline, Form, Button,
}

fn kind(tag: &str) -> Result<Kind> {
    use Kind::*;
    Ok(match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Heading,
        "p" => Paragraph,
        "li" => Item,
        "dt" | "dd" => Description,
        "pre" | "listing" => Pre,
        "hr" => Rule,
        "br" | "wbr" | "input" | "textarea" | "img" | "source" | "iframe" => Leaf,
        "form" => Form,
        "button" => Button,
        "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "search"
            | "nav" | "address" | "blockquote" | "figure" | "figcaption" | "hgroup"
            | "ol" | "ul" | "menu" | "dl" | "center" | "dir" => Block,
        "a" | "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small" | "strike"
            | "strong" | "tt" | "u" => Formatting,
        // Canvas fallback and picture children use ordinary body parsing.
        "canvas" | "picture" => Inline,
        // Keep document structure, other insertion modes, active content,
        // foreign content and unsupported replaced elements out of the generic case.
        "html" | "head" | "body" | "base" | "link" | "meta" | "title" | "script" | "style"
            | "noscript" | "template" | "slot" | "svg" | "math" | "table" | "caption" | "col"
            | "colgroup" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th"
            | "fieldset" | "legend" | "select" | "selectedcontent"
            | "option" | "optgroup" | "datalist" | "output" | "meter" | "progress" | "details"
            | "summary" | "dialog" | "track" | "audio"
            | "video" | "map" | "area" | "object" | "embed" | "param"
            | "ruby" | "rb" | "rt" | "rp" | "rtc" | "nobr" | "xmp" | "plaintext" | "noembed"
            | "frameset" | "frame" | "noframes" | "marquee" | "applet" | "basefont" | "bgsound"
            | "keygen" | "isindex" | "fencedframe" => return Err(Unsupported("HTML element or insertion mode")),
        // Ordinary phrasing elements and unknown HTML elements share the
        // "any other start tag" rule. Layout separately gates their boxes.
        _ if tag.starts_with(|c: char| c.is_ascii_alphabetic()) => Inline,
        _ => return Err(Unsupported("HTML tag name")),
    })
}

// Popping an ancestor removes the form from the stack but leaves the
// form element pointer set until a form end tag clears it.
#[derive(Default)]
enum FormPointer {
    #[default]
    Empty,
    Open(usize),
    Popped,
}

struct ButtonScope {
    number: usize,
    outer_paragraph: Option<usize>,
}

pub(super) enum Start { Insert, Ignore }

pub(super) struct Flow {
    paragraph: Option<usize>,
    button: Option<ButtonScope>,
    form: FormPointer,
    anchor: bool,
    work: usize,
}

impl Flow {
    pub(super) fn new() -> Self {
        Self { paragraph: None, button: None, form: FormPointer::Empty, anchor: false, work: 1 << 20 }
    }

    fn find(&mut self, tree: &Tree<'_>, tag: &str, start: bool) -> Result<Option<usize>> {
        use Kind::*;
        let target = kind(tag)?;
        let mut i = tree.current();
        while i != 0 {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            let node = tree.node(i)?;
            let data = node.data();
            let Data::Element(element) = &*data else { return Err(Limit) };
            let name = element.tag.as_str();
            if name == "body" { break; }
            let current = kind(name)?;
            if name == tag || (target == Heading && current == Heading)
                || (start && target == Description && current == Description) {
                return Ok(Some(i));
            }
            // New list items look through div, address and p, but stop at
            // other special elements. An explicit li end uses list scope.
            let special = !matches!(current, Inline | Formatting);
            if start && matches!(target, Item | Description) && special
                && !matches!(name, "div" | "address" | "p") { break; }
            if target == Item && matches!(name, "ol" | "ul") { break; }
            if matches!(target, Inline | Formatting) && special {
                if tag == "label" { break; }
                return Err(Unsupported("misnested phrasing content"));
            }
            i = node.parent().filter(|&parent| parent < i).ok_or(Limit)?;
        }
        Ok(None)
    }

    fn close(&mut self, tree: &mut Tree<'_>, target: usize) -> Result<()> {
        while tree.current() > target {
            let node = tree.node(tree.current())?;
            let data = node.data();
            let Data::Element(element) = &*data else { return Err(Limit) };
            if kind(&element.tag)? == Kind::Formatting {
                return Err(Unsupported("active formatting reconstruction"));
            }
            tree.close()?;
        }
        if tree.current() != target { return Err(Limit); }
        if matches!(self.form, FormPointer::Open(i) if i >= target) { self.form = FormPointer::Popped; }
        if let Some(button) = self.button.take_if(|button| button.number >= target) {
            self.paragraph = button.outer_paragraph;
        }
        if self.paragraph.is_some_and(|p| p >= target) { self.paragraph = None; }
        tree.close()
    }

    pub(super) fn start(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<Start> {
        use Kind::*;
        let incoming = kind(tag)?;
        if incoming == Form && !matches!(self.form, FormPointer::Empty) { return Ok(Start::Ignore); }
        if incoming == Button {
            if let Some(button) = &self.button { self.close(tree, button.number)?; }
            self.button = Some(ButtonScope { number: tree.count(), outer_paragraph: self.paragraph.take() });
        }
        if matches!(incoming, Item | Description) || (tag == "a" && self.anchor) {
            if let Some(target) = self.find(tree, tag, true)? { self.close(tree, target)?; }
        }
        if tag == "a" { self.anchor = true; }
        if !matches!(incoming, Formatting | Inline | Leaf | Button) {
            if let Some(p) = self.paragraph { self.close(tree, p)?; }
            if incoming == Heading {
                let data = tree.node(tree.current())?.data();
                if let Data::Element(element) = &*data
                    && element.tag != "body" && kind(&element.tag)? == Heading {
                    tree.close()?;
                }
            }
            if incoming == Paragraph { self.paragraph = Some(tree.count()); }
            if incoming == Form { self.form = FormPointer::Open(tree.count()); }
        }
        Ok(Start::Insert)
    }

    pub(super) fn end(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<()> {
        if tag == "form" {
            let FormPointer::Open(form) = std::mem::take(&mut self.form) else { return Ok(()) };
            while tree.current() != form {
                let data = tree.node(tree.current())?.data();
                let Data::Element(element) = &*data else { return Err(Limit) };
                if !matches!(kind(&element.tag)?, Kind::Paragraph | Kind::Item | Kind::Description) {
                    return Err(Unsupported("form removal below open descendants"));
                }
                self.close(tree, tree.current())?;
            }
            return self.close(tree, form);
        }
        if tag == "button" {
            let Some(button) = &self.button else { return Ok(()) };
            return self.close(tree, button.number);
        }
        if tag == "p" {
            if let Some(p) = self.paragraph { return self.close(tree, p); }
            implied(tree, "p")?;
            return tree.close();
        }
        let Some(target) = self.find(tree, tag, false)? else {
            if tag == "label" { return Ok(()); }
            return Err(Unsupported("mismatched closing tag"));
        };
        if tag == "a" { self.anchor = false; }
        self.close(tree, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, serialize};
    use js_engine::Context;

    fn check(source: &str, body: &str) {
        let cx = Context::new(8 << 20, true).unwrap();
        check_in(&cx, source, body);
    }

    fn check_in(cx: &Context, source: &str, body: &str) {
        let tree = parse(cx, source.as_bytes()).unwrap();
        let expected = format!("<html><head></head><body>{body}</body></html>");
        assert_eq!(serialize(&tree).unwrap(), expected);
        let again = parse(cx, expected.as_bytes()).unwrap();
        assert_eq!(serialize(&again).unwrap(), expected);
    }

    #[test]
    fn headings_and_breaks_close_only_the_expected_ancestors() {
        check("<p>one <span>two<h1>A<h2>b</h3>c</p><p>a<br/>b<WBR>c<hr/>d</br>",
            "<p>one <span>two</span></p><h1>A</h1><h2>b</h2>c<p></p><p>a<br>b<wbr>c</p><hr>d<br>");
    }

    #[test]
    fn list_scope_stops_at_nested_lists_and_closes_intervening_blocks() {
        check("<ol start=3><li>A<li><p>B<ul><li><div>C<li>D</ul><li>E</ol><dl><dt>A<dd><p>B<dt>C<dd>D</dl>",
            concat!("<ol start=\"3\"><li>A</li><li><p>B</p><ul><li><div>C</div></li><li>D</li></ul>",
                "</li><li>E</li></ol><dl><dt>A</dt><dd><p>B</p></dd><dt>C</dt><dd>D</dd></dl>"));
    }

    #[test]
    fn inline_data_anchors_and_unknown_elements_keep_attributes_and_text() {
        check(concat!("<p><a href='?x=1&amp;y=2'>A<a href=b>B</a> <strong><em>&copy;</em></strong>",
                "<data value=42>42</data><time datetime=2026-05-22>May</time>",
                "<custom-box><item>&lt;x&gt;</item></custom-box>"),
            concat!("<p><a href=\"?x=1&amp;y=2\">A</a><a href=\"b\">B</a> <strong><em>©</em></strong>",
                "<data value=\"42\">42</data><time datetime=\"2026-05-22\">May</time>",
                "<custom-box><item>&lt;x&gt;</item></custom-box></p>"));
    }

    #[test]
    fn pre_ignores_one_initial_line_feed_only_on_an_immediate_text_token() {
        check("<pre>&#10;a  b\r\n<code>x &amp; y</code></pre><pre><!--note-->\nz</pre><p>abc</body> </html> ",
            "<pre>a  b\n<code>x &amp; y</code></pre><pre><!--note-->\nz</pre><p>abc  </p>");
    }

    #[test]
    fn controls_keep_their_attributes_and_input_is_void() {
        check(concat!("<p>before<FORM action='/find?a&amp;b' METHOD=post><label for=q>Find</label>",
            "<input id=q name=query value='&quot;&amp;&lt;' disabled /></input>",
            "<label><input type=checkbox checked>Include</label><button type=submit>Go</button></form>after"),
            concat!(r#"<p>before</p><form action="/find?a&amp;b" method="post"><label for="q">Find</label>"#,
                r#"<input id="q" name="query" value="&quot;&amp;&lt;" disabled="">"#,
                r#"<label><input type="checkbox" checked="">Include</label><button type="submit">Go</button></form>after"#));
    }

    #[test]
    fn form_pointer_outlives_pops_and_ignored_tags_do_not_close_paragraphs() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<form>", "<form></form>");
        check("<form><p>A<form id=ignored>B</form>C</form><form>D", "<form><p>AB</p></form>C<form>D</form>");
        check("<div><form id=old></div><form id=ignored>A</form><form>B",
            "<div><form id=\"old\"></form></div>A<form>B</form>");
        check("<form><ul><li>A</ul><dl><dt>B</dl><p>C</form>",
            "<form><ul><li>A</li></ul><dl><dt>B</dt></dl><p>C</p></form>");
    }

    #[test]
    fn button_scope_hides_then_restores_the_outer_paragraph() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<label><button></label>go</button>x</label></label>", "<label><button>go</button>x</label>");
        check("<p>a<button>b<div>c</div><button>d</button>e</button><div>f",
            "<p>a<button>b<div>c</div></button><button>d</button>e</p><div>f</div>");
        check("<p>one<button><p>two</button>three</p>", "<p>one<button><p>two</p></button>three</p>");
        check("<p>one<button></p>two</button>three</p>", "<p>one<button><p></p>two</button>three</p>");
    }

    #[test]
    fn textarea_uses_rcdata_through_the_appropriate_end_tag_or_eof() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<textarea>", "<textarea></textarea>");
        check("<textarea>&#10;a&amp;b\r\n<script>x</script></textareaX></TEXTAREA ><input>",
            "<textarea>a&amp;b\n&lt;script&gt;x&lt;/script&gt;&lt;/textareaX&gt;</textarea><input>");
        check("<textarea>\r\n</textarea><textarea>&amp;copy;&lt;x&gt;",
            "<textarea></textarea><textarea>&amp;copy;&lt;x&gt;</textarea>");
        let tree = parse(&cx, b"<textarea>\r\n\nvalue").unwrap();
        assert_eq!(serialize(&tree).unwrap(), "<html><head></head><body><textarea>\nvalue</textarea></body></html>");
    }

    #[test]
    fn picture_source_and_img_keep_paragraph_scope_and_ignore_void_end_tags() {
        check(concat!("<p>first<picture><SOURCE type='image/avif' media='(width &gt; 10px)' /></source>",
            "<Img ALT='&quot;&amp;&lt;&gt;' alt=ignored width=24></img></picture>",
            "<IMAGE alt=alias>last</image><div>next"),
            concat!(r#"<p>first<picture><source type="image/avif" media="(width &gt; 10px)">"#,
                r#"<img alt="&quot;&amp;&lt;&gt;" width="24"></picture><img alt="alias">last</p><div>next</div>"#));
    }

    #[test]
    fn canvas_fallback_is_markup_and_iframe_fallback_is_raw_even_at_eof() {
        let cx = Context::new(8 << 20, true).unwrap();
        check_in(&cx, "<p><canvas width=40><b>a &amp; b</b><!--x--><img alt=photo></canvas>tail",
            r#"<p><canvas width="40"><b>a &amp; b</b><!--x--><img alt="photo"></canvas>tail</p>"#);
        check_in(&cx, "<iframe sandbox>\r\n&amp;<p onclick=x>é</p></iframeX></IFrAmE ><img>",
            "<iframe sandbox=\"\">\n&amp;<p onclick=x>é</p></iframeX></iframe><img>");
        check_in(&cx, "<iframe/><script src=x></script><img src=y>&copy;",
            "<iframe><script src=x></script><img src=y>&copy;</iframe>");
    }

    #[test]
    fn generic_elements_cannot_bypass_active_content_or_other_insertion_modes() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<span onclick=x>", "<script>x</script>", "<img src=x>", "<iframe src=x>",
            "<svg></svg>", "<select>", "<table>", "<template>", "<fieldset>", "<b><i>x</b></i>",
            "<p><strong>x<p>y", "<div></aside>", "<form onsubmit=x>", "<input type=ImAgE src=x>",
            "<input onchange=x>", "<form><div></form>", "<button><b>x<button>y"] {
            assert!(matches!(parse(&cx, source.as_bytes()), Err(Unsupported(_))), "{source}");
        }
    }
}
