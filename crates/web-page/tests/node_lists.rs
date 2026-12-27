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

#[test]
fn snapshots_use_scoped_tree_order_and_keep_matches_after_attribute_writes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body><div id=root class=pick><p id=a class=pick></p><section><div id=b class=pick></div></section>\
        <p id=c></p></div><p id=outside class=pick></p>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let root = document.getElementById('root'); let a = document.getElementById('a'); \
        let b = document.getElementById('b'); let c = document.getElementById('c'); \
        let list = root.querySelectorAll('#b, :scope > .pick, .pick'); \
        list instanceof NodeList && !Array.isArray(list) && list.length === 2 && list[0] === a && list['1'] === b");
    check(&page, "let all = document.querySelectorAll('.pick'); all !== document.querySelectorAll('.pick') && \
        all.length === 4 && all[0] === root && all[3].id === 'outside' && root.querySelectorAll(':scope').length === 0");
    check(&page, "a.removeAttribute('class'); c.className = 'pick'; let changed = root.querySelectorAll('.pick'); \
        changed.length === 2 && changed[0] === b && changed[1] === c && list.length === 2 && list[0] === a && \
        list.item(0).className === '' && document.querySelectorAll('.pick')[1] === b");
    cx.heap().collect();
    check(&page, "list[0] === a && list.item(1) === b && list[2] === undefined && list.item(2) === null && \
        list[-1] === undefined && list.item(-1) === null && list.item(1.9) === b && list.item(4294967296) === a && \
        list.item(undefined) === a && list.item(Infinity) === a && list.item(-4294967295) === b");
    check(&page, "let misses = root.querySelectorAll('.missing'); misses.length === 0 && \
        misses.item(0) === null && misses[0] === undefined && misses.values().next().done");
}

#[test]
fn child_lists_and_iterators_follow_parser_growth_but_snapshots_do_not() {
    let cx = Context::new(16 << 20, true).unwrap();
    let initial = source("let doc = document.childNodes; let before = document.querySelectorAll('*'); \
        let empty = doc.length === 0 && doc[0] === undefined; let done = doc.values(); let ended = done.next().done");
    let html = b"<!doctype html><!--lead--><body>first<!--gap--><script>\
        let kids = document.body.childNodes; let script = kids[2]; let iter = kids.values();\
        let mid = kids.length === 3 && kids[3] === undefined && iter.next().value === kids[0] && \
        iter.next().value === kids[1] && iter.next().value === script;\
        let snapshot = document.body.querySelectorAll('*');</script><p id=later>text</p>tail";
    let page = Page::load_with_scripts(&cx, "/", html, &mut Inline, &[initial.as_slice()]).unwrap();
    cx.heap().collect();
    check(&page, "empty && ended && done.next().done && before.length === 0 && doc === document.childNodes && \
        doc.length === 3 && doc[0] === document.doctype && doc[1].data === 'lead' && doc[2] === document.documentElement");
    check(&page, "mid && kids === document.body.childNodes && kids.length === 5 && kids[0].data === 'first' && \
        kids[1].data === 'gap' && kids[2] === script && kids[3].id === 'later' && kids[4].data === 'tail' && \
        iter.next().value === kids[3] && iter.next().value === kids[4] && iter.next().done");
    check(&page, "snapshot.length === 1 && snapshot[0] === script && document.body.querySelectorAll('*').length === 2 && \
        kids[0].childNodes.length === 0 && kids[0].childNodes === kids[0].childNodes && kids[1].childNodes !== kids[0].childNodes");
    let held = page.evaluate(source("kids").as_slice()).unwrap();
    let _lease = held.downcast::<js_engine::Object>().unwrap().borrow().unwrap();
    drop(page);
    cx.heap().collect();
    let first = cx.get(held, cx.key("0").unwrap()).unwrap();
    let parent = cx.get(first, cx.key("parentNode").unwrap()).unwrap();
    assert!(cx.get(parent, cx.key("childNodes").unwrap()).unwrap().same_bits(held));
}

#[test]
fn indexed_objects_iterate_and_preserve_receiver_and_conversion_order() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body><div id=a></div><p id=b></p>", &mut Inline).unwrap();
    check(&page, "let list = document.body.childNodes; let marker = {}; let log = ''; \
        list.forEach(function(n,i,l) { if (this === marker && l === list && l[i] === n) log += n.id }, marker); \
        log === 'ab' && list.values === list[Symbol.iterator]");
    check(&page, "let it = list[Symbol.iterator](); it.next().value === list[0] && it.next().value === list[1] && it.next().done");
    check(&page, "list.extra = 7; let desc = Object.getOwnPropertyDescriptor(list, '0'); \
        desc.enumerable && desc.configurable && !desc.writable && desc.value === list[0] && (0 in list) && \
        !(2 in list) && Object.keys(list).join() === '0,1,extra' && list.extra === 7 && delete list.extra");
    check(&page, "list[0] = 42; list[20] = 1; !(delete list[0]) && list[0].id === 'a' && list[20] === undefined");
    check(&page, "let reads = 0; let input = {valueOf() { reads++; return 1 }}; \
        let query = {toString() { reads++; return 'div' }}; list.item(input) === list[1] && reads === 1");
    for expression in ["list.item()", "list.item.call({}, input)", "document.querySelectorAll.call(document.body,query)",
        "document.body.querySelectorAll.call(document,query)", "document.querySelectorAll()", "new NodeList()",
        "Object.getOwnPropertyDescriptor(NodeList.prototype, 'length').get.call({})", "list.forEach(1)",
        "Object.getOwnPropertyDescriptor(Node.prototype, 'childNodes').get.call({})", "Object.defineProperty(list,'0',{value:1})"] {
        check(&page, &format!("try {{ {expression}; false }} catch(e) {{ e instanceof TypeError && reads === 1 }}"));
    }
    check(&page, "try { list.forEach(() => {throw 11}) } catch (e) { e === 11 }");
    check(&page, "try { list.item({valueOf(){ throw 23 }}) } catch (e) { e === 23 }");
    check(&page, "try { document.querySelectorAll('div,'); false } catch (e) { \
        e instanceof DOMException && e.name === 'SyntaxError' && e.code === DOMException.SYNTAX_ERR && e.code === 12 }");
    assert_eq!(cx.take_stop(), None);
}

#[test]
fn a_snapshot_traces_its_document_and_retains_order_during_reentrant_callbacks() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<div class=pick></div>".repeat(128);
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    check(&page, "let snapshot = document.querySelectorAll('.pick'); let calls = 0; \
        snapshot.forEach((node,i,list) => { if (list === snapshot && node === list[i] && calls === i) calls++; \
            node.id = 'n' + i; node.className = ''; }); \
        calls === 128 && snapshot.length === 128 && document.querySelectorAll('.pick').length === 0");
    let held = page.evaluate(source("snapshot").as_slice()).unwrap();
    let _lease = held.downcast::<js_engine::Object>().unwrap().borrow().unwrap();
    drop(page);
    cx.heap().collect();
    let last = cx.get(held, cx.key("127").unwrap()).unwrap();
    let id = cx.get(last, cx.key("id").unwrap()).unwrap();
    assert!(cx.strict_equals(id, cx.string("n127").unwrap()));
    let document = cx.get(last, cx.key("ownerDocument").unwrap()).unwrap();
    let body = cx.get(document, cx.key("body").unwrap()).unwrap();
    assert!(cx.get(body, cx.key("lastChild").unwrap()).unwrap().same_bits(last));
}

#[test]
fn snapshots_keep_unwrapped_members_across_later_parser_checkpoints() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body><div class=hit id=a></div><div class=hit id=b></div>\
        <script>let early = document.querySelectorAll('.hit'); let live = document.body.childNodes;</script>\
        <div class=hit id=c></div><script>let mid = document.querySelectorAll('.hit');</script>\
        <div class=hit id=d></div>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    cx.heap().collect();
    check(&page, "let b = early.item({valueOf(){document.getElementById('b').className = ''; return 1}}); \
        early.length === 2 && mid.length === 3 && early[0] === mid[0] && b === mid[1] && b === live[1] && \
        b.id === 'b' && mid[2] === live[3] && mid[2].id === 'c' && live[5].id === 'd'");
    cx.heap().collect();
    check(&page, "let now = document.querySelectorAll('.hit'); now.length === 3 && now[0] === early[0] && \
        now[1] === mid[2] && now[2] === live[5] && early[1] === b");
}
