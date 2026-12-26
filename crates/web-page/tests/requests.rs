use js_engine::{Buf, Context, EvaluationError, Stop, Value};
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, NetworkError, Page, Request,
    Resource, TextResponse, Viewport};
use web_protocol::RequestState;

struct Offline;

impl Host for Offline {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: Destination) -> Result<Resource<Self::Bytes>, Error> {
        panic!("XHR must never call the blocking host")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected form")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected publish")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("pending work must prevent publication")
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
fn traced_callbacks_mutate_the_owning_document_and_queue_follow_up_work() {
    let cx = Context::new(24 << 20, true).unwrap();
    let page = Page::load(&cx, "/", br#"<body><script>
        var states = '', events = '';
        (function() {
            let x = new XMLHttpRequest();
            x.onreadystatechange = function() { states += this.readyState; };
            x.onload = function(e) {
                if (this !== e.target || e.currentTarget !== this || this.readyState !== x.DONE) throw 1;
                document.body.id = this.responseText;
                events += e.type + this.status;
                queueMicrotask(function() { throw 2; });
                queueMicrotask(function() {
                    let y = new XMLHttpRequest();
                    y.open('GET', 'next');
                    y.onerror = function(e) { events += e.type + this.status + this.responseText; };
                    y.send();
                });
                throw 3;
            };
            x.onloadend = function() { events += 'end'; };
            x.open('get', '/stock', true);
            x.responseType = 'text';
            x.send(null);
        })();
    </script>"#, &mut Offline).unwrap();
    cx.heap().collect();
    check(&page, "states === '1' && events === '' && document.body.id === ''");
    let first = page.take_request().unwrap().unwrap();
    assert_eq!(first.reference, "/stock");
    assert_eq!(page.take_request(), Ok(None));
    cx.heap().collect();
    let response = TextResponse { status: 404, text: "雪😀" };
    page.complete_request(first.serial, Ok(response)).unwrap();
    assert!(page.serialize().unwrap().contains("id=\"雪😀\""));
    check(&page, "states === '1234' && events === 'load404end'");
    let next = page.take_request().unwrap().unwrap();
    assert_eq!(next.reference, "next");
    page.complete_request(next.serial, Err(NetworkError)).unwrap();
    check(&page, "events === 'load404enderror0'");
    assert_eq!(page.take_request(), Ok(None));
}

const SENT: &[u8] = b"<script>var x = new XMLHttpRequest(); x.open('GET','/stock'); x.send()</script>";

#[test]
fn completions_are_document_bound_validated_cancellable_and_single_use() {
    let cx = Context::new(32 << 20, false).unwrap();
    let a = Page::load(&cx, "/", SENT, &mut Offline).unwrap();
    let b = Page::load(&cx, "/", SENT, &mut Offline).unwrap();
    cx.termination_flag().request();
    assert_eq!(a.take_request(), Err(Error::Interrupted));
    let one = a.take_request().unwrap().unwrap();
    let two = b.take_request().unwrap().unwrap();
    assert_ne!(one.serial, two.serial);
    cx.heap().collect();
    assert!(matches!(b.request_state(one.serial), Err(Error::Failed(_))));
    assert!(matches!(a.request_state(two.serial), Err(Error::Failed(_))));
    cx.termination_flag().request();
    assert_eq!(a.request_state(one.serial), Err(Error::Interrupted));
    assert_eq!(a.request_state(one.serial), Ok(RequestState::Live));
    assert_eq!(b.request_state(two.serial), Ok(RequestState::Live));
    assert!(b.complete_request(one.serial, Err(NetworkError)).is_err());
    for status in [0, 199, 600] {
        assert!(a.complete_request(one.serial, Ok(TextResponse { status, text: "" })).is_err());
    }
    let large = "x".repeat(web_page::MAX_RESOURCE_BYTES + 1);
    let reply = TextResponse { status: 200, text: &large };
    assert_eq!(a.complete_request(one.serial, Ok(reply)), Err(Error::Limit));
    cx.termination_flag().request();
    assert_eq!(a.complete_request(one.serial, Err(NetworkError)), Err(Error::Interrupted));
    check(&a, "x.readyState === 1 && x.status === 0 && x.responseText === ''");
    assert_eq!(a.request_state(one.serial), Ok(RequestState::Live));
    a.complete_request(one.serial, Ok(TextResponse { status: 204, text: "" })).unwrap();
    assert!(matches!(a.request_state(one.serial), Err(Error::Failed(_))));
    assert!(a.complete_request(one.serial, Err(NetworkError)).is_err());
    check(&a, "x.readyState === 4 && x.status === 204");
    check(&b, "x.readyState === 1");
    b.complete_request(two.serial, Err(NetworkError)).unwrap();
    check(&b, "x.readyState === 4 && x.status === 0");
}

#[test]
fn abort_reopen_and_reentrant_abort_do_not_leak_completions() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", SENT, &mut Offline).unwrap();
    check(&page, "var log = ''; x.onload = () => log += 'load'; x.onerror = () => log += 'error'; \
        x.onabort = function(){ log += this.readyState }; x.abort(); x.readyState === 0 && log === '4'");
    assert_eq!(page.take_request(), Ok(None));
    check(&page, "x.open('GET', 'a'); x.readyState === x.OPENED");
    assert_eq!(page.take_request(), Ok(None));
    run(&page, "x.send()").unwrap();
    let a = page.take_request().unwrap().unwrap();
    assert_eq!(page.request_state(a.serial), Ok(RequestState::Live));
    run(&page, "x.abort(); x.open('GET', 'b'); x.send()").unwrap();
    let b = page.take_request().unwrap().unwrap();
    cx.heap().collect();
    assert_eq!(page.request_state(a.serial), Ok(RequestState::Aborted));
    assert_eq!(page.request_state(b.serial), Ok(RequestState::Live));
    run(&page, "x.open('GET', 'c'); x.send()").unwrap();
    let c = page.take_request().unwrap().unwrap();
    cx.heap().collect();
    assert_eq!(page.request_state(a.serial), Ok(RequestState::Aborted));
    assert_eq!(page.request_state(b.serial), Ok(RequestState::Aborted));
    assert_eq!(page.request_state(c.serial), Ok(RequestState::Live));
    page.complete_request(a.serial, Err(NetworkError)).unwrap();
    assert!(matches!(page.request_state(a.serial), Err(Error::Failed(_))));
    assert!(page.complete_request(a.serial, Err(NetworkError)).is_err());
    let reply = TextResponse { status: 200, text: "wrong" };
    page.complete_request(b.serial, Ok(reply)).unwrap();
    assert!(matches!(page.request_state(b.serial), Err(Error::Failed(_))));
    assert_eq!(page.request_state(c.serial), Ok(RequestState::Live));
    check(&page, "log === '44' && x.readyState === 1 && x.response === ''");
    run(&page, "x.onreadystatechange = function() { if (this.readyState === 2) this.abort() }").unwrap();
    page.complete_request(c.serial, Ok(reply)).unwrap();
    assert!(matches!(page.request_state(c.serial), Err(Error::Failed(_))));
    check(&page, "log === '444' && x.readyState === 0 && x.status === 0 && x.response === ''");
}

#[test]
fn one_shot_never_claims_an_answer_while_a_get_is_pending() {
    let cx = Context::new(16 << 20, false).unwrap();
    for request in [Request::Dom, Request::Layout, Request::Pixels, Request::Run] {
        let viewport = Viewport { width: 80, height: 60, scale: 1 };
        let document = Document { path: "/", bytes: SENT, request, viewport };
        assert!(matches!(web_page::run_in(&cx, document, &mut Offline), Err(Error::Unsupported(_))));
    }
}

#[test]
fn enforce_brand_state_and_explicitly_reject_unsupported_options() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Offline).unwrap();
    check(&page, "var x = new XMLHttpRequest(); x instanceof XMLHttpRequest && x.readyState === 0");
    check(&page, "var name = ''; try { x.send() } catch(e) { name = e.name } name === 'InvalidStateError'");
    for source in ["XMLHttpRequest()", "x.open.call({}, 'GET', 'a')", "x.abort.call({})"] {
        assert!(run(&page, source).is_err());
        assert_eq!(cx.take_stop(), None);
    }
    for source in ["x.open('POST','a')", "x.open('GET','a',false)", "x.open('GET','a',true,'user')",
        "x.open('GET','')", "x.open('GET','a\\n')", "x.open('GET','雪'.repeat(1366))",
        "x.responseType='json'", "x.timeout=1", "x.withCredentials=true", "x.setRequestHeader('X','Y')",
        "x.open('GET','a'); x.send('body')"] {
        assert!(run(&page, source).is_err(), "{source}");
        assert!(matches!(cx.take_stop(), Some(Stop::Unsupported(_))), "{source}");
    }
    assert_eq!(page.take_request(), Ok(None));
}

#[test]
fn fifo_bounds_include_extracted_requests_until_the_browser_replies() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Offline).unwrap();
    check(&page, "
        function get(i) {
            let request = new XMLHttpRequest();
            request.open('GET', '/' + i);
            request.send();
            return request;
        }
        function limited() {
            try { get(65); } catch(e) { return e instanceof RangeError; }
            return false;
        }
        let first = get(0);
        for (let i = 1; i < 64; i++) get(i);
        limited()");
    let first = page.take_request().unwrap().unwrap();
    assert_eq!(first.reference, "/0");
    check(&page, "first.abort(); limited()");
    assert_eq!(page.request_state(first.serial), Ok(RequestState::Aborted));
    check(&page, "limited()");
    page.complete_request(first.serial, Err(NetworkError)).unwrap();
    run(&page, "get(64)").unwrap();
    for i in 1..=64 {
        let request = page.take_request().unwrap().unwrap();
        assert_eq!(request.reference, format!("/{i}"));
        page.complete_request(request.serial, Err(NetworkError)).unwrap();
    }
    assert_eq!(page.take_request(), Ok(None));
}

#[test]
fn callback_execution_stops_propagate_and_consume_the_reply_once() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", SENT, &mut Offline).unwrap();
    run(&page, "x.onerror = () => { x.timeout = 1 }").unwrap();
    let request = page.take_request().unwrap().unwrap();
    let result = page.complete_request(request.serial, Err(NetworkError));
    assert!(matches!(result, Err(Error::Unsupported(_))));
    assert_eq!(cx.take_stop(), None);
    assert!(page.complete_request(request.serial, Err(NetworkError)).is_err());
}
