//! The open body elements follow the tree's parent links. Cache the active
//! paragraph in button scope, the select scope and the separate form pointer.

mod formatting;
mod table;

use super::implied;
use js_engine::Context;
use std::num::NonZeroU32;
use web_dom::{Data, Result, Tree};
use web_dom::Error::{Limit, Unsupported};

fn open_tag(data: &Data) -> Result<&str> {
    let Data::Element(element) = data else { return Err(Limit) };
    Ok(&element.tag)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Block, Heading, Paragraph, Item, Description, Pre, Rule, Leaf, Formatting, Inline, Form, Button,
    Select, OptionElement, OptGroup, Datalist, TablePart,
}

impl Kind {
    fn special(self) -> bool {
        !matches!(self, Self::Inline | Self::Formatting | Self::OptionElement | Self::OptGroup | Self::Datalist)
    }

    fn implied_end(self) -> bool {
        matches!(self, Self::Paragraph | Self::Item | Self::Description | Self::OptionElement | Self::OptGroup)
    }
}

pub(super) fn formatting_tag(tag: &str) -> bool {
    matches!(tag, "a" | "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small"
        | "strike" | "strong" | "tt" | "u")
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
        "select" => Select,
        "option" => OptionElement,
        "optgroup" => OptGroup,
        "datalist" => Datalist,
        _ if table::part(tag).is_some() => TablePart,
        "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "search"
            | "nav" | "address" | "blockquote" | "figure" | "figcaption" | "hgroup"
            | "ol" | "ul" | "menu" | "dl" | "center" | "dir" => Block,
        _ if formatting_tag(tag) => Formatting,
        // Canvas fallback and picture children use ordinary body parsing.
        "canvas" | "picture" => Inline,
        // Keep document structure, other insertion modes, active content,
        // foreign content and unsupported replaced elements out of the generic case.
        "html" | "head" | "body" | "base" | "link" | "meta" | "title" | "script" | "style"
            | "noscript" | "template" | "slot" | "svg" | "math"
            | "fieldset" | "legend" | "selectedcontent"
            | "output" | "meter" | "progress" | "details"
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
    Open(NonZeroU32),
    Popped,
}

#[derive(Clone, Copy)]
struct ButtonScope {
    key: NonZeroU32,
    outer_paragraph: Option<NonZeroU32>,
}

struct SelectScope {
    key: NonZeroU32,
    outer_paragraph: Option<NonZeroU32>,
    outer_button: Option<ButtonScope>,
}

pub(super) enum Start { Insert, Ignore, InsertClosed, Foster }

pub(super) struct Flow {
    paragraph: Option<NonZeroU32>,
    button: Option<ButtonScope>,
    select: Option<SelectScope>,
    text: String,
    form: FormPointer,
    formatting: formatting::Formatting,
    tables: table::Tables,
    work: usize,
}

impl Flow {
    pub(super) fn new() -> Self {
        Self {
            paragraph: None, button: None, select: None, text: String::new(),
            form: FormPointer::Empty, formatting: formatting::Formatting::new(),
            tables: table::Tables::new(), work: 1 << 20,
        }
    }

    pub(super) fn in_select(&self) -> bool { self.select.is_some() }

    // Ignored tokens do not interrupt a text node. Publish it before any
    // change to the insertion point or a parser-blocking script.
    pub(super) fn text(&mut self, text: String) -> Result<()> {
        if self.text.is_empty() {
            self.text = text;
            return Ok(());
        }
        self.text.try_reserve(text.len()).map_err(|_| Limit)?;
        self.text.push_str(&text);
        Ok(())
    }

    pub(super) fn flush(&mut self, tree: &mut Tree<'_>) -> Result<()> {
        if !self.text.is_empty() { tree.append(Data::Text(std::mem::take(&mut self.text)))?; }
        Ok(())
    }

    fn find(&mut self, tree: &Tree<'_>, tag: &str, start: bool) -> Result<Option<usize>> {
        use Kind::*;
        let target = kind(tag)?;
        let mut i = tree.current();
        while i != 0 {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            let node = tree.node(i)?;
            let data = node.data();
            let name = open_tag(&data)?;
            if name == "body" { break; }
            let current = kind(name)?;
            if current == TablePart { break; }
            if name == tag || (target == Heading && current == Heading)
                || (start && target == Description && current == Description) {
                return Ok(Some(i));
            }
            if current == Select { break; }
            // New list items look through div, address and p, but stop at
            // other special elements. An explicit li end uses list scope.
            if start && matches!(target, Item | Description) && current.special()
                && !matches!(name, "div" | "address" | "p") { break; }
            if target == Item && matches!(name, "ol" | "ul") { break; }
            if !target.special() && current.special() {
                if tag == "label" || matches!(target, Datalist | OptionElement | OptGroup)
                    || (self.in_select() && target == Inline) { break; }
                return Err(Unsupported("misnested phrasing content"));
            }
            i = node.parent().filter(|&parent| parent < i).ok_or(Limit)?;
        }
        Ok(None)
    }

    fn close(&mut self, tree: &mut Tree<'_>, target: usize) -> Result<()> {
        self.flush(tree)?;
        while tree.current() > target { tree.close()?; }
        if tree.current() != target { return Err(Limit); }
        // Open ancestors remain in creation order even after a parser insertion.
        let target_key = tree.node(target)?.key();
        self.formatting.popped(target_key)?;
        if matches!(self.form, FormPointer::Open(i) if i >= target_key) { self.form = FormPointer::Popped; }
        if let Some(button) = self.button.take_if(|button| button.key >= target_key) {
            self.paragraph = button.outer_paragraph;
        }
        if let Some(select) = self.select.take_if(|select| select.key >= target_key) {
            self.paragraph = select.outer_paragraph;
            self.button = select.outer_button;
        }
        if self.paragraph.is_some_and(|p| p >= target_key) { self.paragraph = None; }
        tree.close()
    }

    fn implied_options(&mut self, tree: &mut Tree<'_>, incoming: Kind) -> Result<()> {
        if !self.in_select() {
            if super::current_is(tree, "option")? { self.close(tree, tree.current())?; }
            return Ok(());
        }
        loop {
            let data = tree.node(tree.current())?.data();
            let current = kind(open_tag(&data)?)?;
            if !current.implied_end() || (current == Kind::OptGroup && incoming == Kind::OptionElement) {
                return Ok(());
            }
            self.close(tree, tree.current())?;
        }
    }

    pub(super) fn remember_formatting(&mut self, tree: &Tree<'_>, token: &web_dom::Element) -> Result<()> {
        self.formatting.remember(token, tree.next_key()?)
    }

    pub(super) fn start(&mut self, cx: &Context, tree: &mut Tree<'_>, tag: &str, standards: bool) -> Result<Start> {
        use Kind::*;
        let incoming = kind(tag)?;
        if incoming == Form && !matches!(self.form, FormPointer::Empty) { return Ok(Start::Ignore); }
        self.flush(tree)?;
        if let Some(part) = table::part(tag) { return self.table_start(tree, part, standards); }
        if tag == "a" { self.adopt(tree, tag, true)?; }
        let reconstruct = matches!(incoming, Formatting | Inline | OptionElement | OptGroup | Datalist)
            || matches!(tag, "br" | "wbr" | "input" | "img");
        if self.restricted_table_parent(tree)? {
            if incoming == Form {
                // In table mode the form gets a pointer but is immediately
                // popped, so the following rows remain children of the table.
                self.form = FormPointer::Popped;
                return Ok(Start::InsertClosed);
            }
            self.prepare_foster_start(tree, tag)?;
            if reconstruct { self.reconstruct(cx, tree, true)?; }
            return Ok(Start::Foster);
        }
        if matches!(tag, "select" | "input") && let Some(select) = &self.select {
            self.close(tree, tree.parser_position(select.key)?)?;
            if incoming == Select { return Ok(Start::Ignore); }
        }
        if incoming == Select {
            self.reconstruct(cx, tree, false)?;
            self.select = Some(SelectScope {
                key: tree.next_key()?, outer_paragraph: self.paragraph.take(), outer_button: self.button.take(),
            });
            return Ok(Start::Insert);
        }
        if matches!(incoming, OptionElement | OptGroup) { self.implied_options(tree, incoming)?; }
        if incoming == Button {
            if let Some(button) = &self.button { self.close(tree, tree.parser_position(button.key)?)?; }
            self.reconstruct(cx, tree, false)?;
            self.button = Some(ButtonScope { key: tree.next_key()?, outer_paragraph: self.paragraph.take() });
        }
        if matches!(incoming, Item | Description) {
            if let Some(target) = self.find(tree, tag, true)? { self.close(tree, target)?; }
        }
        if reconstruct { self.reconstruct(cx, tree, false)?; }
        if incoming.special() && !matches!(incoming, Leaf | Button | Datalist) {
            if let Some(p) = self.paragraph { self.close(tree, tree.parser_position(p)?)?; }
            if incoming == Rule && self.in_select() { self.implied_options(tree, incoming)?; }
            if incoming == Heading {
                let data = tree.node(tree.current())?.data();
                let name = open_tag(&data)?;
                if name != "body" && kind(name)? == Heading {
                    tree.close()?;
                }
            }
            if incoming == Paragraph { self.paragraph = Some(tree.next_key()?); }
            if incoming == Form { self.form = FormPointer::Open(tree.next_key()?); }
        }
        Ok(Start::Insert)
    }

    pub(super) fn end(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<()> {
        if table::part(tag).is_some() { return self.table_end(tree, tag); }
        if formatting_tag(tag) { return self.adopt(tree, tag, false); }
        if tag == "select" {
            if let Some(select) = &self.select { self.close(tree, tree.parser_position(select.key)?)?; }
            return Ok(());
        }
        if tag == "form" {
            let FormPointer::Open(form) = std::mem::take(&mut self.form) else { return Ok(()) };
            if self.select.as_ref().is_some_and(|select| form < select.key) { return Ok(()); }
            if self.tables.contains_above(form)? { return Ok(()); }
            let form = tree.parser_position(form)?;
            while tree.current() != form {
                let data = tree.node(tree.current())?.data();
                if !kind(open_tag(&data)?)?.implied_end() {
                    return Err(Unsupported("form removal below open descendants"));
                }
                self.close(tree, tree.current())?;
            }
            return self.close(tree, form);
        }
        if self.restricted_table_parent(tree)? { return self.foster_end(tree, tag); }
        if tag == "button" {
            let Some(button) = &self.button else { return Ok(()) };
            return self.close(tree, tree.parser_position(button.key)?);
        }
        if tag == "p" {
            if let Some(p) = self.paragraph { return self.close(tree, tree.parser_position(p)?); }
            self.flush(tree)?;
            implied(tree, "p")?;
            return tree.close();
        }
        let Some(target) = self.find(tree, tag, false)? else {
            if self.in_select() || matches!(tag, "label" | "option" | "optgroup" | "datalist") { return Ok(()); }
            return Err(Unsupported("mismatched closing tag"));
        };
        self.close(tree, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, serialize};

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
    fn select_scope_rejects_the_document_without_closing_nodes() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let mut flow = Flow::new();
        flow.select = Some(SelectScope { key: NonZeroU32::MIN, outer_paragraph: None, outer_button: None });
        for incoming in [Kind::OptionElement, Kind::OptGroup, Kind::Rule] {
            assert_eq!(flow.implied_options(&mut tree, incoming), Err(Limit));
            assert_eq!(tree.current(), 0);
            assert_eq!(tree.count(), 1);
        }
    }

    #[test]
    fn select_groups_keep_options_text_and_boolean_attributes() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check(concat!("<form><SELECT id=s multiple disabled><optgroup label='X'>",
            "<option selected>A&amp;B<option value=2>B<optgroup disabled><option>C</select><input></form>"),
            concat!(r#"<form><select id="s" multiple="" disabled=""><optgroup label="X">"#,
                r#"<option selected="">A&amp;B</option><option value="2">B</option></optgroup>"#,
                r#"<optgroup disabled=""><option>C</option></optgroup></select><input></form>"#));
        check("<select> start<option>one<!--note--><hr>two<optgroup><option>three<hr>",
            "<select> start<option>one<!--note--></option><hr>two<optgroup><option>three</option></optgroup><hr></select>");
        check("<select><optgroup><option>a</optgroup><option>b",
            "<select><optgroup><option>a</option></optgroup><option>b</option></select>");
        check("<select><option>A<p>B<option>C<li>D<hr>E</select>",
            "<select><option>A<p>B</p></option><option>C<li>D</li></option><hr>E</select>");
    }

    #[test]
    fn datalist_and_outside_groups_use_ordinary_body_parsing() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<datalist><option>a<option>b<optgroup><option>c</datalist>",
            "<datalist><option>a</option><option>b</option><optgroup><option>c</option></optgroup></datalist>");
        check("<option>a<optgroup><option>b<optgroup><option>c",
            "<option>a</option><optgroup><option>b</option><optgroup><option>c</option></optgroup></optgroup>");
        check("<select><option>A<datalist><option>B<option>C</datalist>D</select>",
            "<select><option>A<datalist><option>B</option><option>C</option></datalist>D</option></select>");
    }

    #[test]
    fn unexpected_children_and_nested_controls_observe_select_scope() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<select>lead<div>box<option>a<span>b<option>c</div>tail</select>",
            "<select>lead<div>box<option>a<span>b<option>c</option></span></option></div>tail</select>");
        check("<select><option>A<select><option>B</select>C</select>D",
            "<select><option>A</option></select><option>BCD</option>");
        check("<select><option>a<input id=i>b<option>c</select>",
            r#"<select><option>a</option></select><input id="i">b<option>c</option>"#);
        check("<select><option>A<textarea>x</textarea><option>B</select>",
            "<select><option>A<textarea>x</textarea></option><option>B</option></select>");
        check("<select><button>X</button><option>Y<button>Z</button></select>",
            "<select><button>X</button><option>Y<button>Z</button></option></select>");
    }

    #[test]
    fn select_hides_then_restores_outer_scopes() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source, body| check_in(&cx, source, body);
        check("<form><select><option>x</form>y", "<form><select><option>xy</option></select></form>");
        check("<button><select><button>B</button></select>Y</button>",
            "<button><select><button>B</button></select>Y</button>");
        check("<p>A<select><div>x</div><option>B</select>Y<div>C",
            "<p>A<select><div>x</div><option>B</option></select>Y</p><div>C</div>");
        check("<select><option>a</body>b</html>c</select>", "<select><option>abc</option></select>");
    }

    #[test]
    fn an_out_of_scope_form_end_clears_the_pointer_without_popping_the_ancestor() {
        let cx = Context::new(8 << 20, true).unwrap();
        let html = b"<form><select><option>x</form>y</select><form id=new><option>Z</form>tail";
        let tree = parse(&cx, html).unwrap();
        assert_eq!(serialize(&tree).unwrap(), concat!("<html><head></head><body><form>",
            r#"<select><option>xy</option></select><form id="new"><option>Z</option></form>"#,
            "tail</form></body></html>"));
    }

    #[test]
    fn ignored_closures_coalesce_text_before_script_and_respect_cancellation() {
        let cx = Context::new(8 << 20, true).unwrap();
        let html = b"<select><option>a</optgroup>b<script>first</script><option>later<script>last</script>";
        let mut calls = 0;
        let result = crate::parse_with_scripts(&cx, html, |tree, script| -> Result<()> {
            calls += 1;
            assert_eq!(script, "first");
            cx.heap().collect();
            assert!(crate::current_is(tree, "option")?);
            let mut children = tree.nodes().children(tree.current())?;
            assert_eq!(children.len(), 2);
            assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Text(t) if t == "ab"));
            assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Element(e) if e.tag == "script"));
            Err(Unsupported("cancelled"))
        });
        assert!(matches!(result, Err(Unsupported("cancelled"))));
        assert_eq!(calls, 1);
    }

    #[test]
    fn option_closures_fit_the_node_budget_and_deep_scope_search_is_bounded() {
        let cx = Context::new(32 << 20, false).unwrap();
        let mut html = format!("<select>{}", "<option>".repeat(crate::MAX_NODES - 5));
        let tree = parse(&cx, html.as_bytes()).unwrap();
        assert_eq!(tree.count(), crate::MAX_NODES);
        assert_eq!(tree.node(crate::MAX_NODES - 1).unwrap().parent(), Some(4));
        html.push_str("<option>");
        assert!(matches!(parse(&cx, html.as_bytes()), Err(Limit)));
        let html = format!("<select>{}{}", "<span>".repeat(2048), "</option>".repeat(512));
        assert!(matches!(parse(&cx, html.as_bytes()), Err(Limit)));
    }

    #[test]
    fn adoption_without_a_furthest_block_rebuilds_only_the_pending_suffix() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source: &str, body: &str| check_in(&cx, source, body);
        // WPT html/syntax/parsing/resources/adoption01.dat and tests15.dat.
        check("<a>1<b>2</a>3</b>", "<a>1<b>2</b></a><b>3</b>");
        check("<p><b><i><u></p>\n<p>X",
            "<p><b><i><u></u></i></b></p><b><i><u>\n<p>X</p></u></i></b>");
        check("<p id=a><b>one<i>two</b>three</i>end</p>",
            "<p id=\"a\"><b>one<i>two</i></b><i>three</i>end</p>");
        check("<p><em>a<p>b</em>c", "<p><em>a</em></p><p><em>b</em>c</p>");
        check("<a href=x>one<em>two<a href=y>three</a>four",
            "<a href=\"x\">one<em>two</em></a><em><a href=\"y\">three</a>four</em>");
        check("<b><i>x</b></i>", "<b><i>x</i></b>");
        check("<p><strong>x<p>y", "<p><strong>x</strong></p><p><strong>y</strong></p>");
        check("<button><b>x<button>y", "<button><b>x</b></button><b><button>y</button></b>");
        check("<select><option><b>x</select>", "<select><option><b>x</b></option></select>");
        check("<div><i></div><option>option", "<div><i></i></div><i><option>option</option></i>");
        check("<p><i>x</p><!--c--><br>y", "<p><i>x</i></p><!--c--><i><br>y</i>");
        check("<p><b>x</p></b>y", "<p><b>x</b></p>y");
        check("<em>1<b>2<i>3</b>4</em>5", "<em>1<b>2<i>3</i></b><i>4</i></em><i>5</i>");
    }

    #[test]
    fn duplicate_eviction_keeps_the_open_stack_and_original_attribute_order() {
        let cx = Context::new(8 << 20, true).unwrap();
        let check = |source: &str, body: &str| check_in(&cx, source, body);
        // WPT adoption_agency_check_the_end_tag_name.html. The first inner
        // code is evicted from the list but still has an ordinary end.
        let balanced = "<code some-attribute=\"\"><div><code><code><code><code></code></code></code></code></div></code>";
        check(balanced, balanced);
        check("<b><b><b><b>x</b></b></b></b>y", "<b><b><b><b>x</b></b></b></b>y");
        check("<p><b><b><b><b><p>x", "<p><b><b><b><b></b></b></b></b></p><p><b><b><b>x</b></b></b></p>");
        check("<p><b a=x b=y><b b=y a=x><b a=x b=y><b b=y a=x>X</p>Y",
            concat!("<p><b a=\"x\" b=\"y\"><b b=\"y\" a=\"x\"><b a=\"x\" b=\"y\"><b b=\"y\" a=\"x\">",
                "X</b></b></b></b></p><b b=\"y\" a=\"x\"><b a=\"x\" b=\"y\"><b b=\"y\" a=\"x\">Y</b></b></b>"));
        check("<div><b><b><b><b id=d></div>X",
            "<div><b><b><b><b id=\"d\"></b></b></b></b></div><b><b><b><b id=\"d\">X</b></b></b></b>");
    }

    #[test]
    fn formatting_with_a_furthest_block_stops_before_reparenting() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<b><p>A</b>B", "<a>1<button>2</a>3</button>", "<b>1<i>2<p>3</b>4"] {
            assert!(matches!(parse(&cx, source.as_bytes()),
                Err(Unsupported("formatting adoption across a block"))), "{source}");
        }
    }

    #[test]
    fn generic_elements_cannot_bypass_active_content_or_other_insertion_modes() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<span onclick=x>", "<script>x</script>", "<img src=x>", "<iframe src=x>",
            "<select><table>", "<select><template>", "<select oninput=x>",
            "<svg></svg>", "<select><selectedcontent>", "<table><div><img src=x>", "<template>", "<fieldset>",
            "<div></aside>", "<form onsubmit=x>", "<input type=ImAgE src=x>",
            "<input onchange=x>", "<form><div></form>"] {
            assert!(matches!(parse(&cx, source.as_bytes()), Err(Unsupported(_))), "{source}");
        }
    }
}
