use js_engine::{Buf, Context, Goal, Stop};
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

#[test]
fn title_uses_live_dom_even_if_script_shadows_the_getter() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<title>\t A\n&amp;  B\u{a0}😀 \r</title><title>other</title>";
    let tree = web_html::parse(&cx, html.as_bytes()).unwrap();
    assert_eq!(tree.title().unwrap(), "A & B\u{a0}😀");
    js_engine::initialize_standard(&cx).unwrap();
    web_api_dom::install(&cx, &tree).unwrap();
    let evaluate = |script: &str| js_engine::evaluate(&cx, source(script).as_slice(), Goal::Script).unwrap();
    assert!(cx.strict_equals(evaluate("document.title"), cx.string(&tree.title().unwrap()).unwrap()));
    evaluate("let reads = 0; Object.defineProperty(document, 'title', {get() { reads++; return 'shadow' }});");
    cx.heap().collect();
    assert_eq!(tree.title().unwrap(), "A & B\u{a0}😀");
    assert_eq!(evaluate("reads === 0 && document.title === 'shadow' && reads === 1").as_bool(), Some(true));
}

#[test]
fn partial_tree_navigation_tracks_insertion_and_preserves_wrappers() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = concat!(
        "<!doctype html><!--before--><script>",
        "let html = document.documentElement; let head = document.head;",
        "let early = document.title === '' && head === html.firstElementChild && html.childElementCount === 1 && ",
        "head.nextElementSibling === null && document.body === null;",
        "</script><title>later</title><body>text<div id=a><p id=n></p></div><!--between-->",
        "<script>let body = document.body; let first = body.firstElementChild; let here = body.lastElementChild;",
        "let partial = first.id === 'a' && here.tagName === 'SCRIPT' && body.childElementCount === 2 && ",
        "here.previousElementSibling === first && here.nextElementSibling === null && document.title === 'later';",
        "</script>more<!--gap--><div id=b></div>tail"
    );
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    cx.heap().collect();
    check(&page, "early && partial && head.nextElementSibling === body && html.lastElementChild === body");
    check(&page, "document.childElementCount === 1 && document.firstElementChild === html && \
        document.lastElementChild === html && html.parentNode === document && html.parentElement === null && \
        document.parentElement === null && document.parentNode === null && html.previousElementSibling === null");
    check(&page, "first === document.getElementById('a') && first.parentElement === body && \
        first.parentNode === body && first.nextElementSibling === here && first.previousElementSibling === null && \
        body.childElementCount === 3 && body.lastElementChild === document.getElementById('b')");
    cx.heap().collect();
    check(&page, "let last = here.nextElementSibling; last === body.lastElementChild && last.previousElementSibling === here && \
        last.nextElementSibling === null && last.firstElementChild === null && last.lastElementChild === null && \
        last.childElementCount === 0 && here.childElementCount === 0 && here.parentElement === body");
    check(&page, "let nested = document.getElementById('n'); nested === first.firstElementChild && \
        nested === first.lastElementChild && nested.nextElementSibling === null && nested.previousElementSibling === null");
}

#[test]
fn navigation_rejects_wrong_receivers_and_keeps_mutation_stops() {
    let cx = Context::new(8 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>text<!--comment-->", &mut Inline).unwrap();
    check(&page, "document.body.firstElementChild === null && document.body.childElementCount === 0");
    for (owner, receiver, name) in [
        ("document", "document.body", "firstElementChild"),
        ("document.body", "{}", "parentElement"),
        ("document.body", "{}", "previousElementSibling"),
        ("document.body", "{}", "childElementCount"),
    ] {
        check(&page, &format!("try {{ Object.getOwnPropertyDescriptor(Object.getPrototypeOf({owner}), \
            '{name}').get.call({receiver}); false }} catch (e) {{ e instanceof TypeError }}"));
    }
    for script in ["document.title = 'write'", "document.body.textContent = 'write'"] {
        assert!(page.evaluate(source(script).as_slice()).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("DOM mutation")));
    }
    check(&page, "document.title === '' && document.body.textContent === 'text'");
}

#[test]
fn embedder_title_ignores_page_accessors_and_the_callers_document_global() {
    let cx = Context::new(16 << 20, false).unwrap();
    js_engine::initialize_standard(&cx).unwrap();
    let outer = |script: &str| js_engine::evaluate(&cx, source(script).as_slice(), Goal::Script).unwrap();
    outer("let hits = 0; Object.defineProperty(globalThis, 'document', {get() { hits++; throw 1 }})");
    let html = concat!(
        "<title>\t A\n&amp;  B\u{a0}😀 \r</title><title>ignored</title>",
        "<script>let reads = 0; let initial = document.title;",
        "Object.defineProperty(document, 'title', {get() { reads++; throw 2 }});</script>"
    );
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    check(&page, "initial === 'A & B\u{a0}😀' && reads === 0");
    assert_eq!(page.title().unwrap(), "A & B\u{a0}😀");
    cx.heap().collect();
    assert_eq!(page.title().unwrap(), "A & B\u{a0}😀");
    let untitled = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    assert_eq!(untitled.title().unwrap(), "");
    check(&page, "reads === 0");
    check(&page, "try { document.title; false } catch (e) { e === 2 && reads === 1 }");
    assert_eq!(outer("hits === 0").as_bool(), Some(true));
    assert_eq!(outer("try { document; false } catch (e) { e === 1 && hits === 1 }").as_bool(), Some(true));
}
