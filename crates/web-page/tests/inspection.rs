use js_engine::{Buf, Context};
use web_page::{Answer, Error, FormResponse, Host, Page, Resource};

struct Inline;

impl Host for Inline {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: web_page::Destination) -> Result<Resource<Self::Bytes>, Error> {
        panic!("unexpected resource")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("unexpected answer")
    }
}

fn source(script: &str) -> Buf<u16> {
    let mut units = Buf::new();
    for unit in script.encode_utf16() { units.push(unit); }
    units
}

fn check(page: &Page<'_>, script: &str) {
    assert_eq!(page.evaluate(source(script).as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

fn query(page: &Page<'_>, scope: u32, selector: &str) -> Option<u32> {
    page.query_selector(scope, source(selector).as_slice()).unwrap().map(|node| node.get())
}

#[test]
fn snapshot_and_outer_html_preserve_preorder_parent_context_and_escaping() {
    use web_protocol::NodeKind::*;
    let cx = Context::new(16 << 20, false).unwrap();
    let html = concat!("<!doctype html><!--top--><script>1 < 2 && 3</script>",
        "<body><form><input ID=x value='&quot;&lt;&amp;'><textarea>A&amp;B</textarea></form><p>end</p>");
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let snapshot = page.snapshot().unwrap();
    let nodes = snapshot.as_slice();
    assert_eq!(nodes.len(), 14);
    assert!(nodes.iter().map(|node| node.key.get()).eq(1..=14));
    for (node, parent) in nodes.iter().zip([0, 0, 0, 0, 3, 4, 5, 3, 7, 8, 8, 10, 7, 12]) {
        assert_eq!(node.parent, parent);
    }
    assert_eq!(nodes[0].kind, Document);
    assert_eq!(nodes[1].kind, Doctype);
    assert_eq!(nodes[2].kind, Comment("top".into()));
    assert_eq!(nodes[11].kind, Text("A&B".into()));
    let Element { tag, attributes } = &nodes[9].kind else { unreachable!() };
    assert_eq!(tag, "input");
    assert_eq!(attributes.as_slice(), &[("id".into(), "x".into()), ("value".into(), "\"<&".into())]);
    assert_eq!(page.outer_html(0).unwrap(), page.serialize().unwrap());
    assert_eq!(page.outer_html(1).unwrap(), "<!DOCTYPE html>");
    assert_eq!(page.outer_html(2).unwrap(), "<!--top-->");
    assert_eq!(page.outer_html(6).unwrap(), "1 < 2 && 3");
    assert_eq!(page.outer_html(8).unwrap(), "<form><input id=\"x\" value=\"&quot;&lt;&amp;\"><textarea>A&amp;B</textarea></form>");
    assert_eq!(page.outer_html(9).unwrap(), "<input id=\"x\" value=\"&quot;&lt;&amp;\">");
    assert_eq!(page.outer_html(11).unwrap(), "A&amp;B");
    assert_eq!(page.outer_html(13).unwrap(), "end");
    assert_eq!(query(&page, 0, ":scope"), Some(3));
    assert_eq!(query(&page, 8, ":scope"), None);
    assert_eq!(query(&page, 8, "textarea, :scope > input"), Some(9));
    assert_eq!(query(&page, 8, "body textarea"), Some(10));
    assert_eq!(query(&page, 8, "p"), None);
    assert_eq!(query(&page, 9, "*"), None);
    drop(page);
    cx.heap().collect();
    let encoded = web_protocol::encode_snapshot(nodes).unwrap();
    assert_eq!(web_protocol::decode_snapshot(&encoded).unwrap().as_slice(), nodes);
}

#[test]
fn inspection_tracks_mutations_without_entering_the_page_realm() {
    let cx = Context::new(16 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"<div id=old class=a>text</div>", &mut Inline).unwrap();
    let earlier = page.snapshot().unwrap();
    check(&page, "let hits = 0; let el = document.getElementById('old'); \
        el.id = 'new'; el.removeAttribute('class'); el.setAttribute('data-x', '<&'); \
        let trap = {get() { hits++; throw 1 }}; \
        Object.defineProperty(el, 'id', trap); Object.defineProperty(el, 'outerHTML', trap); \
        Object.defineProperty(el, 'attributes', trap); Object.defineProperty(el, 'matches', trap); \
        Object.defineProperty(document, 'querySelector', trap); Object.defineProperty(document, 'documentElement', trap); true");
    cx.heap().collect();
    assert_eq!(query(&page, 0, "#old"), None);
    assert_eq!(query(&page, 0, "#new[data-x]"), Some(4));
    let current = page.snapshot().unwrap();
    assert_ne!(current.as_slice(), earlier.as_slice());
    assert!(current.as_slice().iter().map(|node| node.key)
        .eq(earlier.as_slice().iter().map(|node| node.key)));
    assert_eq!(current.as_slice()[4].key.get(), 5);
    let web_protocol::NodeKind::Element { attributes, .. } = &current.as_slice()[4].kind else { unreachable!() };
    assert_eq!(attributes.as_slice(), &[("id".into(), "new".into()), ("data-x".into(), "<&".into())]);
    assert_eq!(page.outer_html(4).unwrap(), "<div id=\"new\" data-x=\"&lt;&amp;\">text</div>");
    check(&page, "hits === 0");
}

#[test]
fn invalid_scopes_limits_and_cancellation_do_not_leave_pending_stops() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<!doctype html><!--top--><body>text", &mut Inline).unwrap();
    for scope in [1, 2, 6, 7, u32::MAX] {
        assert!(matches!(page.query_selector(scope, &[42]), Err(Error::Failed(_))));
    }
    for node in [7, u32::MAX] {
        assert!(matches!(page.outer_html(node), Err(Error::Failed(_))));
    }
    for selector in ["", "*,", "body)", ":not(p,)", "[x"] {
        assert!(matches!(page.query_selector(0, source(selector).as_slice()), Err(Error::Failed(_))));
    }
    assert!(matches!(page.query_selector(0, &[0xd800]), Err(Error::Unsupported(_))));
    assert!(matches!(page.query_selector(0, source(":hover").as_slice()), Err(Error::Unsupported(_))));
    let oversized = source(&" ".repeat(web_protocol::MAX_SELECTOR / 2 + 1));
    assert_eq!(page.query_selector(0, oversized.as_slice()), Err(Error::Limit));
    cx.termination_flag().request();
    assert_eq!(page.snapshot().unwrap_err(), Error::Interrupted);
    assert_eq!(cx.take_stop(), None);
    cx.termination_flag().request();
    assert_eq!(page.query_selector(0, &[42]), Err(Error::Interrupted));
    assert_eq!(cx.take_stop(), None);
    cx.termination_flag().request();
    assert_eq!(page.outer_html(0), Err(Error::Interrupted));
    assert_eq!(cx.take_stop(), None);
    assert_eq!(query(&page, 0, "body"), Some(5));
    assert_eq!(page.outer_html(5).unwrap(), "<body>text</body>");
}

#[test]
fn textarea_serialization_retains_the_single_remaining_leading_newline() {
    let cx = Context::new(16 << 20, false).unwrap();
    for prefix in ["\n\n", "\r\n\n"] {
        let html = format!("<textarea>{prefix}value</textarea>");
        let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
        let node = query(&page, 0, "textarea").unwrap();
        let markup = page.outer_html(node).unwrap();
        assert_eq!(markup, "<textarea>\nvalue</textarea>");
        assert!(page.serialize().unwrap().contains(&markup));
        let snapshot = page.snapshot().unwrap();
        assert_eq!(snapshot.as_slice()[node as usize + 1].kind, web_protocol::NodeKind::Text("\nvalue".into()));
        let reparsed = Page::load(&cx, "/", markup.as_bytes(), &mut Inline).unwrap();
        assert_eq!(reparsed.outer_html(node).unwrap(), "<textarea>value</textarea>");
    }
}

#[test]
fn deep_subtrees_unwind_to_the_next_sibling_at_the_node_limit() {
    let cx = Context::new(32 << 20, false).unwrap();
    let depth = web_protocol::MAX_NODES - 5;
    let html = format!("{}{}<input>", "<div>".repeat(depth), "</div>".repeat(depth));
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let snapshot = page.snapshot().unwrap();
    assert_eq!(snapshot.as_slice().len(), web_protocol::MAX_NODES);
    let last = web_protocol::MAX_NODES - 1;
    assert_eq!(snapshot.as_slice()[last].parent, 3);
    assert_eq!(snapshot.as_slice()[last].key.get(), web_protocol::MAX_NODES as u32);
    let bytes = web_protocol::encode_snapshot(snapshot.as_slice()).unwrap();
    let decoded = web_protocol::decode_snapshot(&bytes).unwrap();
    assert_eq!(decoded[0].key, std::num::NonZeroU32::MIN);
    assert_eq!(decoded[last].key, snapshot.as_slice()[last].key);
    assert_eq!(query(&page, 4, "input"), None);
    assert_eq!(query(&page, 3, "input"), Some(last as u32));
    assert_eq!(page.outer_html(4).unwrap(), html.strip_suffix("<input>").unwrap());
    assert_eq!(page.outer_html(last as u32).unwrap(), "<input>");
}

#[test]
fn expanding_attributes_can_exceed_the_serialization_budget_independently_of_snapshot_size() {
    let cx = Context::new(32 << 20, false).unwrap();
    let quotes = "\"".repeat(720_000);
    let html = format!("<body data-a='{quotes}'><input>");
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let body = page.evaluate(source("document.body").as_slice()).unwrap();
    cx.define(body, cx.key("large").unwrap(), cx.string(&quotes).unwrap()).unwrap();
    check(&page, "document.body.setAttribute('data-b', document.body.large); true");
    assert_eq!(page.outer_html(3), Err(Error::Limit));
    assert_eq!(page.serialize(), Err(Error::Limit));
    assert_eq!(page.outer_html(4).unwrap(), "<input>");
    let snapshot = page.snapshot().unwrap();
    assert!(web_protocol::encode_snapshot(snapshot.as_slice()).unwrap().len() < web_protocol::MAX_DOM);
}
