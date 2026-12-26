use super::*;
use crate::{Answer, FormResponse, Resource, Source};

#[derive(Default)]
struct Resources { loads: usize }

impl Host for Resources {
    type Bytes = &'static [u8];

    fn load(&mut self, base: &str, reference: &str) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!((base, reference), ("/index.html", "theme.css"));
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
    assert!(matches!(Page::load(&cx, "/", b"<script>1</script>", &mut host), Err(Error::Unsupported(_))));
}
