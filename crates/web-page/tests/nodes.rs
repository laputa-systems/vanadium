use js_engine::{Buf, Context, Stop};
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
fn node_kinds_share_identity_and_checked_navigation() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<!--top--><!doctype html><title>head</title><body>A&amp;😀<!--note--><div id=x>B<p>C</p></div>D";
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    check(&page, "let body = document.body; let html = document.documentElement; let top = document.firstChild; \
        let dt = top.nextSibling; let a = body.firstChild; let note = a.nextSibling; let div = note.nextSibling; \
        let tail = body.lastChild; let p = div.lastChild; let c = p.firstChild; \
        document.nodeType === Node.DOCUMENT_NODE && document.nodeName === '#document' && \
        document.ownerDocument === null && document.textContent === null && document.nodeValue === null && \
        document.previousSibling === null && document.nextSibling === null && document instanceof Document");
    check(&page, "top instanceof Comment && top.parentNode === document && top.parentElement === null && \
        top.previousSibling === null && top.nextElementSibling === html && top.nodeName === '#comment' && \
        top.nodeType === 8 && top.textContent === 'top' && top.nodeValue === top.data");
    check(&page, "dt instanceof DocumentType && dt === document.doctype && dt.nodeType === 10 && \
        dt.name === 'html' && dt.nodeName === dt.name && dt.publicId === '' && dt.systemId === '' && \
        dt.parentNode === document && dt.textContent === null && dt.nodeValue === null && \
        dt.previousSibling === top && dt.nextSibling === html && html.previousSibling === dt");
    check(&page, "document.lastChild === html && html.nodeName === 'HTML' && html.nodeType === 1 && \
        html instanceof Element && html.lastChild === body && body.parentNode === html && \
        body.parentElement === html && body.textContent === 'A&😀BCD' && div.nodeValue === null");
    check(&page, "a instanceof Text && a instanceof CharacterData && a.nodeType === Node.TEXT_NODE && \
        a.nodeName === '#text' && a.textContent === 'A&😀' && a.data === a.nodeValue && a.length === 4 && \
        a.parentNode === body && a.parentElement === body && a.nextElementSibling === div && \
        note instanceof Comment && note.previousSibling === a && note.data === 'note' && note.nextElementSibling === div");
    cx.heap().collect();
    check(&page, "div === document.getElementById('x') && div === body.firstElementChild && div === document.querySelector('div') && \
        div.previousSibling === note && div.nextSibling === tail && tail.previousSibling === div && \
        tail.previousElementSibling === div && p.lastChild === c && c.nodeValue === 'C' && p.previousSibling === div.firstChild");
    check(&page, "document.isConnected && document.getRootNode() === document && document.contains(document) && \
        body.contains(c) && !div.contains(body) && !div.contains(tail) && !document.contains(null) && !body.contains(undefined)");
    for name in ["top", "dt", "html", "body", "a", "note", "div", "tail", "p", "c"] {
        check(&page, &format!("{name} instanceof Node && {name}.isConnected && {name}.ownerDocument === document && \
            {name}.getRootNode({{composed:true}}) === document && document.contains({name}) && {name}.contains({name})"));
    }
    for name in ["top", "dt", "a", "note", "tail", "c"] {
        check(&page, &format!("!{name}.hasChildNodes() && {name}.firstChild === null && {name}.lastChild === null"));
    }
}

#[test]
fn parser_checkpoints_grow_open_subtrees_without_replacing_wrappers() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = b"<!doctype html><body>first<!--gap--><script>\
        let body = document.body; let first = body.firstChild; let note = first.nextSibling;\
        let script = body.lastChild; let text = script.firstChild; let type = document.doctype;\
        let early = script.previousSibling === note && script.nextSibling === null && body.contains(text) && \
        document.contains(note) && text.data === script.textContent && text.isConnected && first.ownerDocument === document;\
        </script>last";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    cx.heap().collect();
    check(&page, "early && first === body.firstChild && first.nextSibling === note && note.nextSibling === script && \
        script.firstChild === text && text.parentNode === script && type === document.firstChild && \
        script.nextSibling === body.lastChild && script.nextSibling.data === 'last' && !script.contains(body.lastChild)");
    let held = page.evaluate(source("note").as_slice()).unwrap();
    let _lease = held.downcast::<js_engine::Object>().unwrap().borrow().unwrap();
    drop(page);
    cx.heap().collect();
    let document = cx.get(held, cx.key("ownerDocument").unwrap()).unwrap();
    let body = cx.get(document, cx.key("body").unwrap()).unwrap();
    let first = cx.get(body, cx.key("firstChild").unwrap()).unwrap();
    assert!(cx.get(first, cx.key("nextSibling").unwrap()).unwrap().same_bits(held));
}

#[test]
fn receiver_and_argument_validation_precedes_observable_dictionary_reads() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>one<!--two-->", &mut Inline).unwrap();
    check(&page, "let text = document.body.firstChild; let reads = 0; let options = {get composed(){ reads++; return true }}; \
        text.getRootNode(options) === document && reads === 1 && document.getRootNode(null) === document && \
        document.doctype === null && text.nextSibling.nextSibling === null");
    for expression in [
        "Node.prototype.getRootNode.call({}, options)", "text.getRootNode(false)", "document.contains()",
        "document.contains({nodeType: 1})", "document.contains(1)", "text.contains.call({}, null)",
        "document.body.removeChild({})", "document.body.insertBefore(text)", "text.replaceChild(text, null)",
        "document.body.getAttribute.call(text, 'id')", "document.getElementById.call(text, 'id')",
        "document.body.matches.call(text, '*')", "new Node()", "new Element()", "new DocumentType()",
    ] {
        check(&page, &format!("try {{ {expression}; false }} catch (e) {{ e instanceof TypeError && reads === 1 }}"));
    }
    for key in ["nodeType", "nodeName", "ownerDocument", "isConnected", "parentNode", "parentElement",
        "textContent", "firstChild", "lastChild", "previousSibling", "nextSibling"] {
        check(&page, &format!("try {{ Object.getOwnPropertyDescriptor(Node.prototype, '{key}').get.call({{}}); \
            false }} catch (e) {{ e instanceof TypeError }}"));
    }
    check(&page, "try { text.getRootNode({get composed(){throw 42}}); false } catch (e) { e === 42 }");
    for expression in ["text.data='new'", "text.nodeValue='new'", "text.nextSibling.textContent='new'",
        "document.body.textContent='new'", "document.body.removeChild(text)", "document.body.appendChild(text)",
        "document.body.insertBefore(text, null)", "document.body.replaceChild(text, text.nextSibling)"] {
        assert!(page.evaluate(source(expression).as_slice()).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("DOM mutation")));
    }
    check(&page, "text.data === 'one' && text.nextSibling.textContent === 'two'");
}

#[test]
fn containment_distinguishes_documents_with_the_same_insertion_numbers() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body><div>nested</div>";
    let a = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let b = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let body = a.evaluate(source("document.body").as_slice()).unwrap();
    let contains = cx.get(body, cx.key("contains").unwrap()).unwrap();
    let lookup = source("document.body.firstChild.firstChild");
    let local = a.evaluate(lookup.as_slice()).unwrap();
    let foreign = b.evaluate(lookup.as_slice()).unwrap();
    cx.heap().collect();
    assert_eq!(cx.call(contains, body, &[local]).unwrap().as_bool(), Some(true));
    assert_eq!(cx.call(contains, body, &[foreign]).unwrap().as_bool(), Some(false));
}
