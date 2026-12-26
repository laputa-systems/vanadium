use super::*;
use js_engine::Stop;
use crate::{Answer, FormResponse, Resource, Source};

#[derive(Default)]
struct Resources { loads: usize }

impl Host for Resources {
    type Bytes = &'static [u8];

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!((base, reference), ("/index.html", "theme.css"));
        assert_eq!(destination, Destination::Style);
        self.loads += 1;
        Ok(Resource { path: "/theme.css".into(), source: Source::Bytes(b"body { background: blue }") })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("live pages return answers to the caller")
    }
}

fn run(page: &Page<'_>, source: &str) -> Result<Value, EvaluationError> {
    let mut units = Buf::new();
    for unit in source.encode_utf16() { units.push(unit); }
    page.evaluate(units.as_slice())
}

fn check(page: &Page<'_>, source: &str) {
    assert_eq!(run(page, source).unwrap().as_bool(), Some(true), "{source}");
}

#[test]
fn wrappers_and_window_state_survive_collections() {
    let cx = Context::new(16 << 20, true).unwrap();
    let source = b"<title> A \t &amp;\n B </title><body id=b><div id=x data-Test='&amp;'>one<!--two--><div>3</div></div><div id=x></div>";
    let page = Page::load(&cx, "/", source, &mut Resources::default()).unwrap();
    check(&page, "this === window && window === self && self === globalThis && window.document === document");
    check(&page, "var old = document.body; let held = document.getElementById('x'); window.count = 1; \
        held.extra = old; old === window.old && old.id === 'b'");
    cx.heap().collect();
    check(&page, "old === document.getElementById('b') && held === document.getElementById('x') && \
        held.extra === document.body && ++count === window.count");
    check(&page, "document.title === 'A & B' && document.documentElement.tagName === 'HTML' && \
        document.body.tagName === 'BODY' && document.textContent === null && held.textContent === 'one3'");
    check(&page, "held.getAttribute('DATA-test') === '&' && held.getAttribute('missing') === null && \
        document.getElementById('') === null && document.getElementById('X') === null");
    check(&page, "typeof print === 'undefined' && typeof $262 === 'undefined'");
    assert!(cx.get(cx.global(), cx.key("document").unwrap()).unwrap().same_bits(Value::undefined()));
    let held = run(&page, "held").unwrap();
    let _lease = held.downcast::<js_engine::Object>().unwrap().borrow().unwrap();
    drop(page);
    cx.heap().collect();
    let text = cx.get(held, cx.key("textContent").unwrap()).unwrap();
    assert!(cx.strict_equals(text, cx.string("one3").unwrap()));
}

#[test]
fn exceptions_stops_and_jobs_preserve_the_page() {
    let cx = Context::new(8 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Resources::default()).unwrap();
    check(&page, "let n = 0; queueMicrotask(() => { n++; queueMicrotask(() => ++n) }); n === 0");
    check(&page, "n === 2");
    assert!(matches!(run(&page, "let ; }"), Err(EvaluationError::Parse(_))));
    let err = run(&page, "queueMicrotask(() => ++n); throw 7").unwrap_err();
    assert!(matches!(err, EvaluationError::Runtime(e) if e.exception().unwrap().as_number() == Some(7.)));
    check(&page, "n === 3 && document.title === ''");
    for source in [
        "document.getElementById.call({}, 'x')",
        "document.getElementById()",
        "document.body.getAttribute.call(document, 'id')",
        "Object.getOwnPropertyDescriptor(Object.getPrototypeOf(document), 'title').get.call({})",
        "Object.getOwnPropertyDescriptor(Object.getPrototypeOf(document.body), 'id').set.call({}, 'a')",
        "queueMicrotask(42)",
    ] {
        check(&page, &format!("try {{ {source}; false }} catch (e) {{ e instanceof TypeError }}"));
    }
    assert!(run(&page, "try { document.title = 'new' } catch (_) {}").is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("DOM mutation")));
    check(&page, "document.title === '' && n === 3");
    let lone = page.evaluate(&[39, 0xd800, 39]).unwrap();
    cx.with_str(lone, |s| assert_eq!(s, [0xd800])).unwrap();
}

#[test]
fn rendering_reuses_the_document_and_styles() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut host = Resources::default();
    let mut page = Page::load(&cx, "/index.html", b"<link rel=stylesheet href=theme.css><body id=a>", &mut host).unwrap();
    let view = Viewport { width: 30, height: 20, scale: 1 };
    let html = page.serialize().unwrap();
    let frame = page.render(view).unwrap();
    assert_eq!(frame.as_slice().len(), 30 * 20 * 4);
    assert_eq!(&frame.as_slice()[..4], &[0, 0, 255, 255]);
    check(&page, "let body = document.body; body.id === 'a'");
    let other = Page::load(&cx, "/other", b"<body id=b>", &mut host).unwrap();
    check(&other, "typeof body === 'undefined' && document.body.id === 'b'");
    cx.heap().collect();
    assert_eq!(page.serialize().unwrap(), html);
    assert_eq!(page.render(view).unwrap().as_slice(), frame.as_slice());
    assert_eq!(page.render(Viewport { scale: 2, ..view }).unwrap().as_slice().len(), 60 * 40 * 4);
    check(&page, "body === document.body && window.document === document");
    assert_eq!(host.loads, 1);
    assert!(matches!(page.render(Viewport { width: u32::MAX, ..view }), Err(Error::Limit)));
    for source in ["<script type=module>1</script>", "<script async src=remote></script>"] {
        assert!(matches!(Page::load(&cx, "/", source.as_bytes(), &mut host), Err(Error::Unsupported(_))));
    }
    assert_eq!(host.loads, 1);
}

#[test]
fn live_attributes_keep_wrappers_and_source_order_across_collection() {
    let cx = Context::new(16 << 20, true).unwrap();
    let mut host = Resources::default();
    let source = b"<body id=old data-X=a class=first><div id=other></div>";
    let page = Page::load(&cx, "/", source, &mut host).unwrap();
    check(&page, "let body = document.body; let child = document.getElementById('other'); \
        body.className === 'first' && body.hasAttribute('Data-x') && !child.hasAttribute('class')");
    check(&page, "body.id = 'other'; body.className = 'blue sky'; \
        body.setAttribute('dAtA-X', '\"&<>') === undefined && body.setAttribute('Extra', 7) === undefined");
    cx.heap().collect();
    check(&page, "body === document.body && body === document.getElementById('other') && \
        document.getElementById('old') === null && body.getAttribute('CLASS') === 'blue sky' && \
        body.getAttribute('extra') === '7' && body.getAttribute('data-x') === '\"&<>'");
    assert_eq!(page.serialize().unwrap(), "<html><head></head><body id=\"other\" data-x=\"&quot;&amp;&lt;&gt;\" \
        class=\"blue sky\" extra=\"7\"><div id=\"other\"></div></body></html>");
    check(&page, "body.removeAttribute('ID') === undefined && body.removeAttribute('id') === undefined && \
        body.id === '' && !body.hasAttribute('id') && document.getElementById('other') === child");
    check(&page, "body.setAttribute('ID', ''); body.removeAttribute('cLASS'); \
        body.className === '' && body.getAttribute('class') === null && body.hasAttribute('id') && \
        body.getAttribute('id') === '' && document.getElementById('') === null");
    assert!(page.serialize().unwrap().contains("extra=\"7\" id=\"\"><div"));
}

#[test]
fn conversions_can_mutate_the_same_element_before_the_outer_write() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body id=old>", &mut Resources::default()).unwrap();
    check(&page, "let el = document.body; let name = {toString() { el.id = 'inner'; return 'CLASS' }}; \
        el.setAttribute(name, {toString() { el.setAttribute('data-y', el.id); return 'outer' }}); \
        el.id === 'inner' && el.className === 'outer' && el.getAttribute('DATA-Y') === 'inner'");
    check(&page, "el.getAttribute({toString() { el.id = 'now'; return 'ID' }}) === 'now'");
    check(&page, "try { el.setAttribute('id', {toString() { throw 42 }}); false } \
        catch (e) { e === 42 && el.id === 'now' }");
    for source in [
        "el.hasAttribute()", "el.removeAttribute()", "el.setAttribute('id')",
        "el.setAttribute.call(document, 'x', 'y')", "el.removeAttribute.call({}, 'id')",
        "el.hasAttribute.call({}, 'id')",
        "Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'className').set.call(document, 'x')",
    ] {
        check(&page, &format!("try {{ {source}; false }} catch (e) {{ e instanceof TypeError }}"));
    }
}

#[test]
fn live_selectors_and_inline_styles_change_subsequent_frames() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Resources::default();
    let source = b"<link rel=stylesheet href=theme.css><style>body {margin:0} #hot {background:red} .dark {background:black}</style><body>";
    let mut page = Page::load(&cx, "/index.html", source, &mut host).unwrap();
    let view = Viewport { width: 4, height: 4, scale: 1 };
    for (script, expected) in [
        ("let el = document.body", [0, 0, 255, 255]),
        ("el.className = 'dark'", [0, 0, 0, 255]),
        ("el.setAttribute('Id', 'hot')", [255, 0, 0, 255]),
        ("el.setAttribute('style', 'background:white')", [255, 255, 255, 255]),
        ("el.setAttribute('style', 'background:RGB(1,2,3)')", [1, 2, 3, 255]),
        ("el.removeAttribute('style'); el.id = 'cold'", [0, 0, 0, 255]),
        ("el.removeAttribute('CLASS')", [0, 0, 255, 255]),
    ] {
        run(&page, script).unwrap();
        for _ in 0..2 {
            cx.heap().collect();
            let frame = page.render(view).unwrap();
            assert_eq!(frame.as_slice().len(), 64);
            assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == expected), "{script}");
        }
    }
    assert_eq!(host.loads, 1);
}

#[test]
fn the_live_attribute_count_limit_allows_replacement_and_removal() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut source = String::from("<body");
    for i in 0..64 { source.push_str(&format!(" k{i}")); }
    source.push('>');
    let page = Page::load(&cx, "/", source.as_bytes(), &mut Resources::default()).unwrap();
    check(&page, "let el = document.body; el.setAttribute('K0', 'changed'); \
        try { el.id = 'too-many'; false } catch (e) { e instanceof RangeError && !el.hasAttribute('id') }");
    check(&page, "el.removeAttribute('k63'); el.id = 'ok'; el.getAttribute('k0') === 'changed' && \
        el === document.getElementById('ok')");
}

#[test]
fn one_document_shares_and_recovers_the_attribute_budget() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body><div id=child></div>", &mut Resources::default()).unwrap();
    let body = run(&page, "let body = document.body; let child = document.getElementById('child'); body").unwrap();
    let text = cx.string(&"a".repeat(web_dom::ATTRIBUTE_BUDGET / 2)).unwrap();
    cx.define(body, cx.key("large").unwrap(), text).unwrap();
    check(&page, "body.id = body.large; try { child.className = body.large; false } \
        catch (e) { e instanceof RangeError && !child.hasAttribute('class') }");
    cx.heap().collect();
    check(&page, "body.removeAttribute('id'); child.className = body.large; child.className === body.large");
}

#[test]
fn rejected_updates_preserve_document_and_loaded_resources() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Resources::default();
    let source = b"<link id=l rel=stylesheet href=theme.css><body id=old>";
    let page = Page::load(&cx, "/index.html", source, &mut host).unwrap();
    let html = page.serialize().unwrap();
    check(&page, "let link = document.getElementById('l'); link.tagName === 'LINK'");
    for name in ["", "bad name", "x\\t", "\\n", "\\r", "\\f", "\\0", "x/y", "x=", ">", "\\ud800/"] {
        check(&page, &format!("try {{ document.body.setAttribute('{name}', 'x'); false }} \
            catch (e) {{ e instanceof DOMException && e.name === 'InvalidCharacterError' && e.code === 5 }}"));
        assert_eq!(cx.take_stop(), None);
        assert_eq!(page.serialize().unwrap(), html);
    }
    for source in [
        "link.removeAttribute('HrEf')", "link.setAttribute('REL', 'icon')",
        "link.setAttribute('media', 'print')", "document.body.setAttribute('ONLOAD', '1')",
        "document.body.setAttribute('style', 'background: url(image)')",
        "document.body.setAttribute('\\ud800', 'x')", "document.body.id = '\\ud800'",
    ] {
        assert!(run(&page, source).is_err(), "{source}");
        assert!(matches!(cx.take_stop(), Some(Stop::Unsupported(_))), "{source}");
        assert_eq!(page.serialize().unwrap(), html);
        check(&page, "document.body.id === 'old' && link.getAttribute('href') === 'theme.css'");
    }
    assert_eq!(host.loads, 1);
}

#[test]
fn scripts_see_only_inserted_elements_and_keep_their_realm() {
    let cx = Context::new(16 << 20, true).unwrap();
    let source = concat!(
        "<title>early</title><script id=head type=' Text/JavaScript '>",
        "let early = document.title === 'early' && document.body === null;",
        "var selfNode = document.getElementById('head');",
        "let literal = 1 < 2 && '&amp;😀';",
        "queueMicrotask(() => { window.before = document.getElementById('later') === null });",
        "</ScRiPt><body id=b><div id=first>text</div><script>",
        "let first = document.getElementById('first');",
        "let same = before && first.textContent === 'text' && document.body.id === 'b';",
        "first.setAttribute('data-order', same ? 'early' : 'late');",
        "queueMicrotask(() => { window.stillEarly = document.getElementById('later') === null });",
        "</script><div id=later></div><script>let last = stillEarly && document.getElementById('later') !== null;</script>"
    );
    let page = Page::load(&cx, "/index.html", source.as_bytes(), &mut Resources::default()).unwrap();
    cx.heap().collect();
    check(&page, "early && same && last && literal === '&amp;😀'");
    check(&page, "selfNode === document.getElementById('head') && first === document.getElementById('first')");
    check(&page, "first.getAttribute('data-order') === 'early'");
    let (_, first) = source.split_once("JavaScript '>").unwrap();
    let (text, _) = first.split_once("</ScRiPt>").unwrap();
    check(&page, &format!("selfNode.textContent === {text:?} && selfNode.tagName === 'SCRIPT'"));
    let html = page.serialize().unwrap();
    assert!(html.contains("let literal = 1 < 2 && '&amp;😀';"));
    assert!(html.contains("</script></head><body id=\"b\">"));
    let other = Page::load(&cx, "/", b"<script>let isolated = typeof early === 'undefined'</script>",
        &mut Resources::default()).unwrap();
    check(&other, "isolated && typeof last === 'undefined'");
}

#[test]
fn scripts_resume_after_syntax_runtime_and_job_exceptions() {
    let cx = Context::new(16 << 20, false).unwrap();
    let source = b"<script>var steps = 1; queueMicrotask(() => { steps++; throw 3 });\
        queueMicrotask(() => { steps *= 5 }); throw 7; steps = 0;</script>\
        <script>steps = 100; let = }</script>\
        <script>let result = steps; queueMicrotask(() => ++steps)</script>";
    let page = Page::load(&cx, "/", source, &mut Resources::default()).unwrap();
    check(&page, "result === 10 && steps === 11");
}

#[test]
fn scripts_and_stylesheets_run_in_source_order_once() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut sink = Resources::default();
    let source = b"<script language=JavaScript>var a = 1</script><link rel=stylesheet href=theme.css>\
        <script type=application/javascript>a++</script><script></script><script>a++";
    let page = Page::load(&cx, "/index.html", source, &mut sink).unwrap();
    assert_eq!(sink.loads, 1);
    check(&page, "a === 2");
    assert!(page.serialize().unwrap().contains("<script></script><script>a++</script></head>"));
}

struct InterruptClock;

impl js_engine::Host for InterruptClock {
    fn now(&self, cx: &Context) -> js_engine::JsResult<i128> {
        cx.termination_flag().request();
        cx.poll()?;
        Ok(0)
    }
}

#[test]
fn interruption_during_a_script_or_job_stops_the_parse_and_consumes_the_stop() {
    let cx = Context::with_host(16 << 20, false, &InterruptClock).unwrap();
    let mut host = Resources::default();
    let later = "<link rel=stylesheet href=theme.css>";
    for script in [
        "try { Date.now() } catch (e) {}",
        "queueMicrotask(() => { try { Date.now() } catch (e) {} }); throw 42",
    ] {
        let html = format!("<script>{script}</script>{later}");
        assert_eq!(Page::load(&cx, "/index.html", html.as_bytes(), &mut host).unwrap_err(), Error::Interrupted);
        assert_eq!(cx.take_stop(), None);
        let mut source = Buf::new();
        for unit in script.encode_utf16() { source.push(unit); }
        let page = Page::load_with_scripts(&cx, "/index.html", later.as_bytes(), &mut host, &[source.as_slice()]);
        assert_eq!(page.unwrap_err(), Error::Interrupted);
        assert_eq!(cx.take_stop(), None);
        assert_eq!(host.loads, 0);
    }
    let page = Page::load(&cx, "/", b"<body>", &mut host).unwrap();
    assert!(run(&page, "Date.now()").is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    check(&page, "document.body !== null");
}
