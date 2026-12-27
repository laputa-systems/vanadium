use js_engine::{Buf, Context, EvaluationError, Stop};
use std::sync::atomic::{AtomicUsize, Ordering};
use web_page::{Answer, CookieError, CookieHooks, Destination, Error, FormResponse, Host, Page, Resource,
    Source, TextResponse, Viewport};
use web_page::text::{self, Font, Glyph, Metrics};
use web_protocol::{MAX_COOKIE, MouseAction, MouseInput};

struct Browser(Option<CookieHooks>);

impl Host for Browser {
    type Bytes = &'static [u8];

    fn cookie_hooks(&self) -> Option<CookieHooks> { self.0 }

    fn load(&mut self, _: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!(destination, Destination::ClassicScript);
        assert_eq!(reference, "external.js");
        Ok(Resource { path: "/external.js".into(), source: Source::Bytes(b"seen += document.cookie") })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected form")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected publish")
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
    let result = page.evaluate(source(script).as_slice());
    assert_eq!(result.unwrap_or_else(|e| panic!("{script}: {e}")).as_bool(), Some(true), "{script}");
}

fn stopped(page: &Page<'_>, script: &str, reason: CookieError) {
    let result = page.evaluate(source(script).as_slice());
    assert!(matches!(result, Err(EvaluationError::Runtime(e)) if e.exception().is_err()), "{script}");
    assert_eq!(page.cookie_error(), Some(reason), "{script}");
}

#[test]
fn hooks_follow_each_document_from_preload_to_later_jobs_under_collection() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, true).unwrap();
    let page = {
        let mut host = Browser(Some(CookieHooks {
            read: || Ok(READS.fetch_add(1, Ordering::Relaxed).to_string()),
            write: |_| panic!("unexpected write"),
        }));
        let init = source("let seen = document.cookie; queueMicrotask(() => seen += document.cookie)");
        let html = br#"<script>seen += document.cookie</script><script src="external.js"></script>
            <body><script>
              document.addEventListener('DOMContentLoaded', () => seen += document.cookie);
              window.addEventListener('load', () => seen += document.cookie);
            </script>"#;
        Page::load_with_scripts(&cx, "/", html, &mut host, &[init.as_slice()]).unwrap()
    };
    cx.heap().collect();
    check(&page, "seen === '012345' && document.cookie === '6' && document.cookie === '7'");
    check(&page, "queueMicrotask(() => seen += document.cookie); true");
    check(&page, "seen === '0123458'");
    assert_eq!(READS.load(Ordering::Relaxed), 9);
}

#[test]
fn two_live_documents_keep_their_own_hooks_across_turns_and_collection() {
    let cx = Context::new(32 << 20, false).unwrap();
    let first = Page::load(&cx, "/", b"", &mut Browser(Some(CookieHooks {
        read: || Ok("first".into()), write: |_| panic!("unexpected write"),
    }))).unwrap();
    let other = Page::load(&cx, "/", b"", &mut Browser(Some(CookieHooks {
        read: || Ok("other".into()), write: |_| panic!("unexpected write"),
    }))).unwrap();
    cx.heap().collect();
    for _ in 0..5 {
        check(&first, "for(let i=0; i<900; ++i) { if(document.cookie !== 'first') throw i } true");
        check(&other, "document.cookie === 'other'");
    }
}

#[test]
fn brand_and_coercion_precede_one_verbatim_assignment() {
    static WRITES: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, false).unwrap();
    let mut browser = Browser(Some(CookieHooks {
        read: || Ok("first=嗨".into()),
        write: |text| {
            let expected = ["nested", "first=嗨; Path=/; HttpOnly", "", "", "😀", "null", "undefined", "a=a\r\nb=b"];
            let index = WRITES.fetch_add(1, Ordering::Relaxed);
            assert_eq!(expected.get(index).copied(), Some(text), "write {index}");
            Ok(())
        },
    }));
    let page = Page::load(&cx, "/", b"<body>", &mut browser).unwrap();
    check(&page, "let d = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie'); \
        d.enumerable && d.configurable && d.get.length === 0 && d.set.length === 1");
    check(&page, "try { d.get.call(document.body); false } catch (e) { e instanceof TypeError }");
    check(&page, "let calls = 0; let obj = {toString(){ calls++; document.cookie = 'nested'; \
        return document.cookie + '; Path=/; HttpOnly' }}; \
        try { d.set.call({}, obj); false } catch(e) { e instanceof TypeError && calls === 0 }");
    check(&page, "d.set.call(document, obj) === undefined && calls === 1");
    check(&page, "try {document.cookie = {toString(){throw 17}}; false} catch(e) {e === 17}");
    check(&page, "try {document.cookie = Symbol(); false} catch(e) {e instanceof TypeError}");
    check(&page, r"document.cookie = ''; document.cookie = ''; document.cookie = '\uD83D\uDE00';
        document.cookie = null; document.cookie = undefined; document.cookie = 'a=a\r\nb=b'; true");
    for script in [r"document.cookie = '\uD800'", r"document.cookie = '\uDC00'"] {
        assert!(page.evaluate(source(script).as_slice()).is_err(), "{script}");
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("unpaired surrogate in document.cookie")), "{script}");
    }
    assert_eq!(WRITES.load(Ordering::Relaxed), 8);
}

#[test]
fn denial_uses_the_saved_exception_prototype_and_absent_hooks_are_explicit() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut denied = Browser(Some(CookieHooks {
        read: || Err(CookieError::Denied), write: |_| Err(CookieError::Denied),
    }));
    let page = Page::load(&cx, "/", b"<script>document.cookie</script><body>", &mut denied).unwrap();
    check(&page, "let Original = DOMException; Object.defineProperty(window, 'DOMException', {get(){ throw 1 }}); true");
    for script in ["document.cookie", "document.cookie = 'x'"] {
        check(&page, &format!("try {{ {script}; false }} catch(e) {{ e instanceof Original && \
            e.name === 'SecurityError' && e.code === 18 && e.code === Original.SECURITY_ERR }}"));
        assert_eq!(page.cookie_error(), None, "{script}");
    }
    let plain = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    assert!(plain.evaluate(source("document.cookie").as_slice()).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("document.cookie")));
}

#[test]
fn utf8_limits_and_host_loss_stop_only_the_current_turn() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    static WRITES: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, false).unwrap();
    let mut browser = Browser(Some(CookieHooks {
        read: || match READS.fetch_add(1, Ordering::Relaxed) {
            0 => Ok("é".repeat(MAX_COOKIE / 2)),
            1 => Ok("é".repeat(MAX_COOKIE / 2) + "x"),
            2 => Err(CookieError::Internal),
            _ => Ok(String::new()),
        },
        write: |text| {
            match WRITES.fetch_add(1, Ordering::Relaxed) {
                0 => { assert_eq!(text, "é".repeat(MAX_COOKIE / 2)); Ok(()) }
                1 => Err(CookieError::Limit),
                _ => Err(CookieError::Internal),
            }
        },
    }));
    let page = Page::load(&cx, "/", b"", &mut browser).unwrap();
    check(&page, "let full = document.cookie; document.cookie = full; full.length === 32768");
    stopped(&page, "document.cookie = full + 'x'", CookieError::Limit);
    assert_eq!(WRITES.load(Ordering::Relaxed), 1);
    stopped(&page, "let caught = false; try {document.cookie} catch(e){caught = true}", CookieError::Limit);
    stopped(&page, "try {document.cookie} catch(e){caught = true}", CookieError::Internal);
    stopped(&page, "document.cookie = 'over budget'", CookieError::Limit);
    stopped(&page, "queueMicrotask(() => document.cookie = 'lost')", CookieError::Internal);
    check(&page, "!caught && document.cookie === ''");
    assert_eq!(page.cookie_error(), None);
    assert_eq!(cx.take_stop(), None);
    let over = b"<script>document.cookie='limit'</script>";
    browser.0 = Some(CookieHooks { read: || Err(CookieError::Internal), write: |_| Err(CookieError::Limit) });
    assert!(matches!(Page::load(&cx, "/", over, &mut browser), Err(Error::Limit)));
    let init = source("document.cookie");
    assert!(matches!(Page::load_with_scripts(&cx, "/", b"", &mut browser, &[init.as_slice()]), Err(Error::CookieHost)));
}

#[test]
fn cookie_transport_failure_survives_an_initial_script_without_a_live_page() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut browser = Browser(Some(CookieHooks {
        read: || Err(CookieError::Internal), write: |_| Err(CookieError::Internal),
    }));
    let html = b"<script>try {document.cookie = 'a=b'} catch(e) {}</script>";
    let error = Page::load(&cx, "/", html, &mut browser).err().expect("cookie host stopped loading");
    assert_eq!(error, Error::CookieHost);
    assert_eq!(error.to_string(), CookieError::Internal.to_string());
    let cause = std::error::Error::source(&error).unwrap();
    assert_eq!(cause.downcast_ref::<CookieError>(), Some(&CookieError::Internal));
    assert_eq!(cx.take_stop(), None);
    cx.termination_flag().request();
    assert!(matches!(Page::load(&cx, "/", html, &mut browser), Err(Error::Interrupted)));
    let page = Page::load(&cx, "/", b"<script>throw 17</script>", &mut browser).unwrap();
    check(&page, "document.readyState === 'complete'");
}

struct Face;

impl Font for Face {
    fn metrics(&self) -> text::Result<Metrics> {
        Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, _: &str) -> text::Result<&[Glyph]> {
        panic!("unexpected text")
    }
}

#[test]
fn xhr_callbacks_and_mouse_listeners_see_fresh_values_and_propagate_stops() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, false).unwrap();
    let mut browser = Browser(Some(CookieHooks {
        read: || match READS.fetch_add(1, Ordering::Relaxed) {
            0 => Ok("xhr".into()),
            1 => Ok("mouse".into()),
            2 | 3 => Err(CookieError::Internal),
            4 => Err(CookieError::Limit),
            _ => Ok("again".into()),
        },
        write: |_| panic!("unexpected write"),
    }));
    let html = br#"<body style="margin:0"><div style="height:24px"></div><script>
        let log = '';
        function send() {
            let xhr = new XMLHttpRequest();
            xhr.onload = () => log += document.cookie;
            xhr.open('GET', '/x'); xhr.send();
        }
        send();
        document.addEventListener('mousemove', () => log += document.cookie);
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut browser).unwrap();
    let finish = |page: &Page<'_>| {
        let pending = page.take_request().unwrap().unwrap();
        page.complete_request(pending.serial, Ok(TextResponse { status: 200, text: "" }))
    };
    let view = Viewport { width: 100, height: 80, scale: 1 };
    let input = MouseInput::new(10., 10., MouseAction::Move).unwrap();
    finish(&page).unwrap();
    page.mouse(view, &mut Face, input).unwrap();
    check(&page, "send(); log === 'xhrmouse'");
    assert_eq!(finish(&page), Err(Error::CookieHost));
    assert_eq!(page.mouse(view, &mut Face, input), Err(Error::CookieHost));
    assert_eq!(page.mouse(view, &mut Face, input), Err(Error::Limit));
    check(&page, "log === 'xhrmouse'");
    page.mouse(view, &mut Face, input).unwrap();
    check(&page, "log === 'xhrmouseagain'");
    assert_eq!(page.cookie_error(), None);
}

#[test]
fn a_failed_cookie_turn_cannot_run_jobs_under_the_next_command() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(CookieHooks {
        read: || Err(CookieError::Internal),
        write: |_| Err(CookieError::Denied),
    }))).unwrap();
    stopped(&page, "let count = 0; queueMicrotask(() => count++); document.cookie", CookieError::Internal);
    stopped(&page, "queueMicrotask(() => {queueMicrotask(() => count++); document.cookie}); \
        queueMicrotask(() => count++)", CookieError::Internal);
    check(&page, "try {document.cookie = 'x'} catch(e){queueMicrotask(() => count += 10)} true");
    check(&page, "count === 10");
    assert_eq!(cx.take_stop(), None);
}
