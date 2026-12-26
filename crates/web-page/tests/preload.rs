use js_engine::{Buf, Context};
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, Page, Request, Resource, Source, Viewport};

struct Resources<'a> {
    cx: &'a Context,
    presented: bool,
}

impl<'a> Resources<'a> {
    fn new(cx: &'a Context) -> Self { Self { cx, presented: false } }
}

impl Host for Resources<'_> {
    type Bytes = &'static [u8];

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!((base, reference, destination), ("/", "page.js", Destination::ClassicScript));
        self.cx.heap().collect();
        Ok(Resource { path: "/page.js".into(), source: Source::Bytes(
            b"if (seen && saved === document && document.body === null) order += 'external';") })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error> {
        let Answer::Dom(html) = answer else { panic!("expected DOM") };
        assert!(!self.presented);
        assert!(html.contains("<body id=\"undefined\">"), "{html}");
        self.presented = true;
        Ok(())
    }
}

fn units(text: &str) -> Buf<u16> {
    let mut result = Buf::new();
    for unit in text.encode_utf16() { result.push(unit); }
    result
}

fn check(page: &Page<'_>, text: &str) {
    assert_eq!(page.evaluate(units(text).as_slice()).unwrap().as_bool(), Some(true), "{text}");
}

#[test]
fn startup_shares_the_empty_document_and_window_with_page_scripts_only() {
    let cx = Context::new(16 << 20, true).unwrap();
    let mut host = Resources::new(&cx);
    let html = b"<!doctype html><title id=later>Later</title><script src=page.js></script>\
        <body><script>document.body.id = order + '-inline'</script>";
    let page = {
        let first = units("let saved = document; var order = 'start-'; \
            let empty = document.documentElement === null && document.head === null && \
            document.body === null && document.title === '' && document.childElementCount === 0 && \
            document.firstElementChild === null && document.getElementById('later') === null; \
            queueMicrotask(() => { if (document.body === null) order += 'job-' });");
        let second = units("let seen = empty && order === 'start-job-' && window.order === order && \
            typeof publish === 'undefined' && typeof print === 'undefined' && typeof $262 === 'undefined'; \
            queueMicrotask(() => { if (document.title === '') order += 'next-' });");
        Page::load_with_scripts(&cx, "/", html, &mut host, &[first.as_slice(), second.as_slice()]).unwrap()
    };
    cx.heap().collect();
    assert_eq!(page.title().unwrap(), "Later");
    check(&page, "saved === document && saved.title === 'Later' && saved.body.id === 'start-job-next-external-inline'");
    let dom = page.serialize().unwrap();
    assert!(!dom.contains("let saved"));
    assert_eq!(dom.matches("<script").count(), 2);
    assert!(!host.presented);
}

#[test]
fn initialization_is_scoped_to_one_live_page() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Resources::new(&cx);
    let first = units("let saved = document; var order = 'original'");
    let page = Page::load_with_scripts(&cx, "/", b"", &mut host, &[first.as_slice()]).unwrap();
    let other = Page::load(&cx, "/", b"<script>var order = 'other'</script>", &mut host).unwrap();
    check(&other, "typeof saved === 'undefined' && order === 'other'");
    let document = Document {
        path: "/", bytes: b"<body><script>document.body.id = typeof order</script>",
        request: Request::Dom, viewport: Viewport { width: 10, height: 10, scale: 1 },
    };
    web_page::run_in(&cx, document, &mut host).unwrap();
    assert!(host.presented);
    check(&page, "saved === document && order === 'original'");
}

#[test]
fn exceptions_stop_only_the_individual_source_or_job() {
    let cx = Context::new(16 << 20, false).unwrap();
    let first = units("let n = 1; queueMicrotask(() => { n++; throw 'job' }); \
        queueMicrotask(() => ++n); throw 0; n = 100;");
    let invalid = units("n = 200; }");
    let last = units("if (n === 3) n++;");
    let page = Page::load_with_scripts(&cx, "/", b"<script>n++</script>", &mut Resources::new(&cx),
        &[first.as_slice(), invalid.as_slice(), last.as_slice()]).unwrap();
    check(&page, "n === 5");
    assert!(cx.take_stop().is_none());
}

#[test]
fn preserves_unpaired_surrogates_and_html_delimiters_as_script_source() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut source = units("var stored = '</script>");
    source.push(0xd800);
    source.push(39);
    let page = Page::load_with_scripts(&cx, "/", b"", &mut Resources::new(&cx), &[source.as_slice()]).unwrap();
    let stored = page.evaluate(units("stored").as_slice()).unwrap();
    cx.with_str(stored, |text| assert!(text.iter().copied().eq("</script>".encode_utf16().chain([0xd800])))).unwrap();
    assert_eq!(page.serialize().unwrap(), "<html><head></head><body></body></html>");
}

#[test]
fn count_and_combined_utf16_byte_limits_apply_before_execution() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Resources::new(&cx);
    let source = units("var times = (times || 0) + 1;");
    let page = Page::load_with_scripts(&cx, "/", b"", &mut host, &[source.as_slice(); 128]).unwrap();
    check(&page, "times === 128");
    let stop = units("document.title = 'unsupported';");
    let mut many: [&[u16]; 129] = [&[]; 129];
    many[0] = stop.as_slice();
    assert_eq!(Page::load_with_scripts(&cx, "/", b"", &mut host, &many).unwrap_err(), Error::Limit);
    let mut padded = units("var exact = true;");
    while padded.as_slice().len() < (1 << 18) { padded.push(32); }
    let half = padded.as_slice();
    let page = Page::load_with_scripts(&cx, "/", b"", &mut host, &[half, half]).unwrap();
    check(&page, "exact === true");
    assert_eq!(Page::load_with_scripts(&cx, "/", b"", &mut host, &[half, half, &[32]]).unwrap_err(), Error::Limit);
    assert_eq!(Page::load_with_scripts(&cx, "/", b"", &mut host, &[stop.as_slice(), half, half]).unwrap_err(), Error::Limit);
}

#[test]
fn execution_stops_abort_before_resources_and_invalid_html_prevents_execution() {
    let cx = Context::new(16 << 20, false).unwrap();
    let stop = units("document.title = 'unsupported';");
    let load = |html: &[u8], scripts: &[&[u16]]| {
        Page::load_with_scripts(&cx, "/", html, &mut Resources::new(&cx), scripts).unwrap_err()
    };
    assert_eq!(load(b"<script src=unexpected></script>", &[stop.as_slice()]), Error::Unsupported("DOM mutation"));
    assert_eq!(load(b"\xff", &[stop.as_slice()]), Error::Unsupported("document encoding"));
}

#[test]
fn cancelling_the_first_or_a_later_preload_stops_the_batch_and_allows_another_load() {
    struct Cancel;
    impl js_engine::Host for Cancel {
        fn now(&self, cx: &Context) -> js_engine::JsResult<i128> {
            cx.termination_flag().request();
            Ok(0)
        }
    }
    let cx = Context::with_host(16 << 20, false, &Cancel).unwrap();
    let mut host = Resources::new(&cx);
    let first = units("var started = true;");
    let cancel = units("Date.now()");
    let later = units("document.title = 'unsupported';");
    let scripts = [first.as_slice(), cancel.as_slice(), later.as_slice()];
    for batch in [&scripts[1..], &scripts[..]] {
        let page = Page::load_with_scripts(&cx, "/", b"<script src=unexpected></script>", &mut host, batch);
        assert_eq!(page.unwrap_err(), Error::Interrupted);
        assert_eq!(cx.take_stop(), None);
    }
    let page = Page::load_with_scripts(&cx, "/", b"", &mut host, &[first.as_slice()]).unwrap();
    check(&page, "started");
}
