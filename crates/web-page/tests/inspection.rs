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

fn batch(page: &Page<'_>) -> Buf<web_dom::Change> {
    let web_dom::Changes::Batch(changes) = page.drain_changes() else { panic!("expected an observed page") };
    changes
}

#[test]
fn live_writes_capture_intermediate_values_coercion_and_jobs_in_order() {
    use web_dom::Change::{Attribute, CharacterData};

    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body id=a>word<!--note-->", &mut Inline).unwrap();
    check(&page, "let b = document.body, t = b.firstChild, c = b.lastChild; b.className = 'before'; true");
    assert!(matches!(page.drain_changes(), web_dom::Changes::Disabled));
    let initial = page.observe_changes().unwrap();
    let body = initial.as_slice()[3].key;
    let text = initial.as_slice()[4].key;
    let comment = initial.as_slice()[5].key;
    check(&page, "b.id = 'a'; b.setAttribute('ID','a'); b.removeAttribute('missing'); \
        b.setAttribute('X','1'); b.setAttribute('x','1'); b.setAttribute('x','2'); b.removeAttribute('X'); \
        t.data = 'word'; t.nodeValue = ' '; t.textContent = ''; t.data = 'new'; \
        b.id = {toString(){ c.data = 'nested'; return 'outer' }}; \
        queueMicrotask(function(){ b.className = 'after'; t.data = 'new' }); true");
    cx.heap().collect();
    let first = batch(&page);
    assert!(batch(&page).as_slice().is_empty());
    check(&page, "b.removeAttribute('id'); t.data = 'again'; c.nodeValue = ''; true");
    drop(page);
    cx.heap().collect();
    assert_eq!(first.as_slice(), &[
        Attribute { node: body, name: "x".into(), value: Some("1".into()) },
        Attribute { node: body, name: "x".into(), value: Some("2".into()) },
        Attribute { node: body, name: "x".into(), value: None },
        CharacterData { node: text, data: "word".into() },
        CharacterData { node: text, data: " ".into() },
        CharacterData { node: text, data: "".into() },
        CharacterData { node: text, data: "new".into() },
        CharacterData { node: comment, data: "nested".into() },
        Attribute { node: body, name: "id".into(), value: Some("outer".into()) },
        Attribute { node: body, name: "class".into(), value: Some("after".into()) },
        CharacterData { node: text, data: "new".into() },
    ]);
}

#[test]
fn moves_replay_against_each_preceding_state_including_unchanged_order() {
    use web_dom::Change::{Attribute, CharacterData, Move};

    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body><section><i>word</i><u>other</u></section><div></div>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let initial = page.observe_changes().unwrap();
    let keys = initial.as_slice();
    let (body, section, i, text, u, div) = (keys[3].key, keys[4].key, keys[5].key, keys[6].key, keys[7].key, keys[9].key);
    check(&page, "let body = document.body, s = body.firstChild, i = s.firstChild, u = s.lastChild, d = body.lastChild; \
        s.insertBefore(u,i); s.insertBefore(u,i); s.insertBefore(u,u); d.appendChild(u); u.id = 'moved'; \
        d.appendChild(i); d.appendChild(i); d.insertBefore(i,i); body.appendChild(s); \
        i.firstChild.data = 'changed'; s.appendChild(u); true");
    let current = page.snapshot().unwrap();
    assert!(current.as_slice().iter().map(|n| n.key.get()).eq([1, 2, 3, 4, 10, 6, 7, 5, 8, 9]));
    assert_eq!(batch(&page).as_slice(), &[
        Move { node: u, parent: section, before: Some(i) },
        Move { node: u, parent: section, before: Some(i) },
        Move { node: u, parent: section, before: Some(i) },
        Move { node: u, parent: div, before: None },
        Attribute { node: u, name: "id".into(), value: Some("moved".into()) },
        Move { node: i, parent: div, before: None },
        Move { node: i, parent: div, before: None },
        Move { node: i, parent: div, before: None },
        Move { node: section, parent: body, before: None },
        CharacterData { node: text, data: "changed".into() },
        Move { node: u, parent: section, before: None },
    ]);
}

#[test]
fn recording_is_document_local_and_failed_resets_preserve_history() {
    use web_dom::Change::Attribute;

    let cx = Context::new(32 << 20, false).unwrap();
    let a = Page::load(&cx, "/", b"<body>text", &mut Inline).unwrap();
    let b = Page::load(&cx, "/", b"<body>text", &mut Inline).unwrap();
    let key = a.observe_changes().unwrap().as_slice()[3].key;
    assert_eq!(key, b.observe_changes().unwrap().as_slice()[3].key);
    check(&a, "document.body.id = 'a'; true");
    check(&b, "document.body.id = 'b'; true");
    cx.termination_flag().request();
    assert_eq!(a.observe_changes().unwrap_err(), Error::Interrupted);
    assert_eq!(batch(&a).as_slice(), &[Attribute { node: key, name: "id".into(), value: Some("a".into()) }]);
    for expression in [
        "document.body.setAttribute('/', 'invalid')",
        "document.body.firstChild.appendChild(document.body)",
        "document.body.id = {toString(){ throw 1 }}",
    ] {
        check(&a, &format!("try {{ {expression}; false }} catch(e) {{ true }}"));
    }
    for expression in ["document.body.setAttribute('onclick','1')", "document.body.firstChild.data = '\\uD800'"] {
        assert!(a.evaluate(source(expression).as_slice()).is_err());
        assert!(matches!(cx.take_stop(), Some(js_engine::Stop::Unsupported(_))));
    }
    assert!(batch(&a).as_slice().is_empty());
    check(&a, "document.body.id = 'discard'; true");
    a.disable_changes();
    check(&a, "document.body.id = 'unobserved'; true");
    assert!(matches!(a.drain_changes(), web_dom::Changes::Disabled));
    assert_eq!(batch(&b).as_slice(), &[Attribute { node: key, name: "id".into(), value: Some("b".into()) }]);
    a.observe_changes().unwrap();
    assert!(batch(&a).as_slice().is_empty());
    check(&a, "document.body.id = 'discard again'; true");
    a.observe_changes().unwrap();
    assert!(batch(&a).as_slice().is_empty());
}

#[test]
fn exact_queue_limit_and_overflow_do_not_stop_script_or_expose_a_partial_batch() {
    use web_dom::{Changes, MAX_CHANGES};

    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>x", &mut Inline).unwrap();
    page.observe_changes().unwrap();
    check(&page, &format!("let t = document.body.firstChild; function fill() {{ \
        for (let i = 0; i < {MAX_CHANGES}; ++i) t.data = 'x'; }} fill(); true"));
    assert_eq!(batch(&page).as_slice().len(), MAX_CHANGES);
    check(&page, "fill(); document.body.id = 'overflow'; t.data = 'after'; t.data === 'after'");
    assert!(matches!(page.drain_changes(), Changes::Overflow));
    let encoded = web_protocol::encode_changes(&page.drain_protocol_changes()).unwrap();
    assert_eq!(web_protocol::decode_changes(&encoded), Ok(web_protocol::Changes::Overflow));
    page.snapshot().unwrap();
    check(&page, "t.data = 'later'; true");
    cx.termination_flag().request();
    assert_eq!(page.observe_changes().unwrap_err(), Error::Interrupted);
    assert!(matches!(page.drain_changes(), Changes::Overflow));
    let fresh = page.observe_changes().unwrap();
    assert_eq!(fresh.as_slice()[4].kind, web_protocol::NodeKind::Text("later".into()));
    check(&page, "document.body.id === 'overflow' && (t.data = 'ok') === 'ok'");
    assert_eq!(batch(&page).as_slice().len(), 1);
}

#[test]
fn aggregate_payload_counts_utf8_names_and_values_and_resets_on_drain() {
    use web_dom::{Changes, MAX_CHANGE_BYTES};

    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>x", &mut Inline).unwrap();
    let body = page.evaluate(source("document.body").as_slice()).unwrap();
    let text = "é".repeat((MAX_CHANGE_BYTES - 4) / 4);
    cx.define(body, cx.key("large").unwrap(), cx.string(&text).unwrap()).unwrap();
    page.observe_changes().unwrap();
    check(&page, "let b = document.body, t = b.firstChild; b.setAttribute('id',b.large); \
        t.data = b.large; b.removeAttribute('id'); true");
    assert_eq!(batch(&page).as_slice().len(), 3);
    check(&page, "b.setAttribute('id',b.large); t.data = b.large; b.removeAttribute('id'); \
        t.data = 'x'; !b.hasAttribute('id') && t.data === 'x'");
    assert!(matches!(page.drain_changes(), Changes::Overflow));
    assert!(matches!(page.drain_changes(), Changes::Overflow));
}

#[test]
fn click_listener_changes_and_jobs_share_one_stream_across_delivery() {
    use web_dom::Change::{Attribute, CharacterData, Move};
    use web_protocol::{MouseAction, MouseInput};

    struct Empty;
    impl web_layout::Font for Empty {
        fn metrics(&self) -> web_dom::Result<web_layout::Metrics> {
            Ok(web_layout::Metrics { baseline: 3., line_height: 4., space_advance: 1. })
        }

        fn shape(&mut self, _: &str) -> web_dom::Result<&[web_layout::Glyph]> {
            panic!("unexpected text in box-only document")
        }
    }

    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='height:20px'><!--note--></div><section></section>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let a = document.body.firstChild, b = a.nextSibling; \
        a.addEventListener('click',function(){ \
            a.id = 'clicked'; b.appendChild(a); queueMicrotask(function(){ a.firstChild.data = 'job' }) \
        }); document.addEventListener('click',function(){ a.id = 'bubbled' }); true");
    let initial = page.observe_changes().unwrap();
    let (node, note, parent) = (initial.as_slice()[4].key, initial.as_slice()[5].key, initial.as_slice()[6].key);
    let view = web_page::Viewport { width: 80, height: 60, scale: 1 };
    for action in [MouseAction::Press { click_count: 1 }, MouseAction::Release { click_count: 1 }] {
        page.mouse(view, &mut Empty, MouseInput::new(4., 4., action).unwrap()).unwrap();
    }
    assert_eq!(batch(&page).as_slice(), &[
        Attribute { node, name: "id".into(), value: Some("clicked".into()) },
        Move { node, parent, before: None },
        CharacterData { node: note, data: "job".into() },
        Attribute { node, name: "id".into(), value: Some("bubbled".into()) },
    ]);
}

#[test]
fn wire_drains_share_the_observed_baseline_and_preserve_each_intermediate_edit() {
    use web_protocol::{Change::{Attribute, CharacterData, Move}, Changes, decode_changes, encode_changes};

    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body><p>word</p><div></div>", &mut Inline).unwrap();
    let drain = || {
        let edits = page.drain_protocol_changes();
        let bytes = encode_changes(&edits).unwrap();
        let decoded = decode_changes(&bytes).unwrap();
        assert_eq!(decoded, edits);
        decoded
    };
    assert_eq!(drain(), Changes::Disabled);
    let initial = page.observe_changes().unwrap();
    let snapshot = web_protocol::encode_snapshot(initial.as_slice()).unwrap();
    let nodes = web_protocol::decode_snapshot(&snapshot).unwrap();
    let (body, p, text, div) = (nodes[3].key, nodes[4].key, nodes[5].key, nodes[6].key);
    assert!(matches!(drain(), Changes::Batch(records) if records.is_empty()));
    check(&page, "let body = document.body, p = body.firstChild, d = body.lastChild; \
        body.insertBefore(p,p); p.id = 'before'; d.appendChild(p); p.id = 'after'; true");
    let Changes::Batch(first) = drain() else { panic!("expected first batch") };
    assert_eq!(first.as_slice(), &[
        Move { node: p, parent: body, before: Some(div) },
        Attribute { node: p, name: "id".into(), value: Some("before".into()) },
        Move { node: p, parent: div, before: None },
        Attribute { node: p, name: "id".into(), value: Some("after".into()) },
    ]);
    assert!(batch(&page).as_slice().is_empty());
    check(&page, "p.removeAttribute('id'); p.firstChild.data = ' '; \
        queueMicrotask(function(){p.firstChild.data = 'new'}); true");
    let Changes::Batch(second) = drain() else { panic!("expected second batch") };
    assert_eq!(second.as_slice(), &[
        Attribute { node: p, name: "id".into(), value: None },
        CharacterData { node: text, data: " ".into() },
        CharacterData { node: text, data: "new".into() },
    ]);
    check(&page, "body.appendChild(p) === p");
    let reset = page.observe_changes().unwrap();
    assert_eq!(reset.as_slice()[5].key, p);
    assert!(matches!(drain(), Changes::Batch(records) if records.is_empty()));
    page.disable_changes();
    assert_eq!(drain(), Changes::Disabled);
}
