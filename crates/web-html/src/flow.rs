//! The open body elements follow the tree's parent links. Scope searches
//! are iterative, and only the paragraph needs a shortcut on the block path.

use super::implied;
use web_dom::{Data, Result, Tree};
use web_dom::Error::{Limit, Unsupported};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Block, Heading, Paragraph, Item, Description, Pre, Rule, Break, Formatting, Inline,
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
        "br" | "wbr" => Break,
        "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "search"
            | "nav" | "address" | "blockquote" | "figure" | "figcaption" | "hgroup"
            | "ol" | "ul" | "menu" | "dl" | "center" | "dir" => Block,
        "a" | "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small" | "strike"
            | "strong" | "tt" | "u" => Formatting,
        // Keep document structure, other insertion modes, active content,
        // foreign content and replaced elements out of the generic case.
        "html" | "head" | "body" | "base" | "link" | "meta" | "title" | "script" | "style"
            | "noscript" | "template" | "slot" | "svg" | "math" | "table" | "caption" | "col"
            | "colgroup" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" | "form" | "button"
            | "input" | "textarea" | "fieldset" | "legend" | "select" | "selectedcontent"
            | "option" | "optgroup" | "datalist" | "output" | "meter" | "progress" | "details"
            | "summary" | "dialog" | "img" | "image" | "picture" | "source" | "track" | "audio"
            | "video" | "canvas" | "map" | "area" | "object" | "embed" | "iframe" | "param"
            | "ruby" | "rb" | "rt" | "rp" | "rtc" | "nobr" | "xmp" | "plaintext" | "noembed"
            | "frameset" | "frame" | "noframes" | "marquee" | "applet" | "basefont" | "bgsound"
            | "keygen" | "isindex" | "fencedframe" => return Err(Unsupported("HTML element or insertion mode")),
        // Ordinary phrasing elements and unknown HTML elements share the
        // "any other start tag" rule. Layout separately gates their boxes.
        _ if tag.starts_with(|c: char| c.is_ascii_alphabetic()) => Inline,
        _ => return Err(Unsupported("HTML tag name")),
    })
}

pub(super) struct Flow {
    paragraph: Option<usize>,
    anchor: bool,
    work: usize,
}

impl Flow {
    pub(super) fn new() -> Self { Self { paragraph: None, anchor: false, work: 1 << 20 } }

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
        if self.paragraph.is_some_and(|p| p >= target) { self.paragraph = None; }
        tree.close()
    }

    pub(super) fn start(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<()> {
        use Kind::*;
        let incoming = kind(tag)?;
        if matches!(incoming, Item | Description) || (tag == "a" && self.anchor) {
            if let Some(target) = self.find(tree, tag, true)? { self.close(tree, target)?; }
        }
        if tag == "a" { self.anchor = true; }
        if !matches!(incoming, Formatting | Inline | Break) {
            if let Some(p) = self.paragraph { self.close(tree, p)?; }
            if incoming == Heading {
                let data = tree.node(tree.current())?.data();
                if let Data::Element(element) = &*data
                    && element.tag != "body" && kind(&element.tag)? == Heading {
                    tree.close()?;
                }
            }
            if incoming == Paragraph { self.paragraph = Some(tree.count()); }
        }
        Ok(())
    }

    pub(super) fn end(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<()> {
        if tag == "p" {
            if let Some(p) = self.paragraph { return self.close(tree, p); }
            implied(tree, "p")?;
            return tree.close();
        }
        let target = self.find(tree, tag, false)?.ok_or(Unsupported("mismatched closing tag"))?;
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
        let tree = parse(&cx, source.as_bytes()).unwrap();
        let expected = format!("<html><head></head><body>{body}</body></html>");
        assert_eq!(serialize(&tree).unwrap(), expected);
        let again = parse(&cx, expected.as_bytes()).unwrap();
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
    fn generic_elements_cannot_bypass_active_content_or_other_insertion_modes() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<span onclick=x>", "<script>x</script>", "<img src=x>", "<iframe src=x>",
            "<svg></svg>", "<textarea>", "<table>", "<template>", "<form>", "<b><i>x</b></i>",
            "<p><strong>x<p>y", "<div></aside>"] {
            assert!(matches!(parse(&cx, source.as_bytes()), Err(Unsupported(_))), "{source}");
        }
    }
}
