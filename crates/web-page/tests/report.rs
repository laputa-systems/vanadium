use js_engine::{Buf, Context};
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, Page, Request, Resource, Source, Viewport};

struct Sink<'a> {
    cx: &'a Context,
    source: &'static str,
    messages: Buf<(String, u32, Buf<u16>)>,
    completed: bool,
    reject: Option<Error>,
    cancel: bool,
}

impl<'a> Sink<'a> {
    fn new(cx: &'a Context, source: &'static str) -> Self {
        Self { cx, source, messages: Buf::new(), completed: false, reject: None, cancel: false }
    }

    fn run(&mut self, bytes: &[u8], request: Request) -> Result<(), Error> {
        let viewport = Viewport { width: 80, height: 60, scale: 1 };
        web_page::run_in(self.cx, Document { path: "/test", bytes, request, viewport }, self)
    }
}

impl Host for Sink<'_> {
    type Bytes = &'static [u8];

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!(base, "/test");
        self.cx.heap().collect();
        let source: Source<Self::Bytes> = match (reference, destination) {
            ("report", _) => Source::HostScript(self.source),
            ("ordinary", Destination::ClassicScript) => {
                assert_eq!(self.messages.as_slice().len(), 1);
                Source::Bytes(b"if (typeof publish === 'undefined') fire('ordinary')")
            }
            _ => panic!("unexpected load {reference}"),
        };
        Ok(Resource { path: format!("/{reference}"), source })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error> {
        self.cx.heap().collect();
        let mut units = Buf::new();
        for unit in text { units.push(*unit); }
        self.messages.push((label.to_owned(), number, units));
        if self.cancel { self.cx.termination_flag().request(); }
        if let Some(error) = &self.reject { return Err(error.clone()); }
        Ok(())
    }

    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error> {
        assert!(matches!(answer, Answer::Completed));
        assert!(!self.completed);
        self.completed = true;
        Ok(())
    }
}

const SCRIPT: &[u8] = b"<script src=report></script>";

#[test]
fn only_classic_scripts_in_run_mode_get_the_private_binding() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut sink = Sink::new(&cx, "publish('message',0,'')");
    let denied = Error::Unsupported("injected host script");
    for request in [Request::Dom, Request::Layout, Request::Pixels] {
        assert_eq!(sink.run(SCRIPT, request), Err(denied.clone()));
    }
    assert_eq!(Page::load(&cx, "/test", SCRIPT, &mut sink).unwrap_err(), denied);
    assert_eq!(sink.run(b"<link rel=stylesheet href=report>", Request::Run), Err(denied));
    assert!(sink.messages.as_slice().is_empty());
    assert!(!sink.completed);
    sink.run(b"<script>publish('forged',0,'')</script>", Request::Run).unwrap();
    assert!(sink.completed);
    assert!(sink.messages.as_slice().is_empty());
}

#[test]
fn callbacks_retain_the_binding_across_jobs_and_collection_but_not_across_runs() {
    let cx = Context::new(16 << 20, true).unwrap();
    let mut sink = Sink::new(&cx, r#"
        if (this !== undefined || 'publish' in window) throw 1;
        publish('start', 4294967295, '\ud800');
        window.fire = function(msg) { publish('Σ', 1, msg); };
    "#);
    sink.run(br#"<script src=report></script><script src=ordinary></script>
        <script>queueMicrotask(() => fire('job')); throw 'page';</script>
        <script>let publish = 0; fire('last');</script>"#, Request::Run).unwrap();
    assert!(sink.completed);
    let events = sink.messages.as_slice();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0].0, "start");
    assert_eq!(events[0].1, u32::MAX);
    assert_eq!(events[0].2.as_slice(), [0xd800]);
    for ((label, number, units), expected) in events[1..].iter().zip(["ordinary", "job", "last"]) {
        assert_eq!((label.as_str(), *number), ("Σ", 1));
        assert!(units.as_slice().iter().copied().eq(expected.encode_utf16()));
    }
    let mut next = Sink::new(&cx, "if (typeof fire !== 'undefined') throw 1;");
    next.run(SCRIPT, Request::Run).unwrap();
    assert!(next.completed);
}

#[test]
fn invalid_messages_and_installation_exceptions_cannot_complete() {
    let cx = Context::new(16 << 20, false).unwrap();
    for source in [
        "throw 1", "}", "queueMicrotask(() => {throw 1})", "publish('x',1,''); throw 2",
        "try { publish('x',-1,'') } catch(e) {}", "publish('x',0.1,'')", "publish('x',NaN,'')",
        "publish('x',Infinity,'')", "publish('x',4294967296,'')", "publish({},1,'')",
        "publish('x',1,[]) ", "publish('x',1)", "publish('x',1,'',0)", r"publish('\ud800',0,'')",
    ] {
        let mut sink = Sink::new(&cx, source);
        assert!(matches!(sink.run(SCRIPT, Request::Run), Err(Error::Failed(_))), "{source}");
        assert!(sink.messages.as_slice().is_empty());
        assert!(!sink.completed);
    }
    let mut sink = Sink::new(&cx, "let label='x'; for(let i=0;i<12;i++) label += label; \
        try { publish(label + 'x', 1, '') } catch (e) {}");
    assert_eq!(sink.run(SCRIPT, Request::Run), Err(Error::Limit));
    assert!(!sink.completed);
}

#[test]
fn delivery_stops_on_the_first_host_error_or_cancellation_before_further_loading() {
    let cx = Context::new(16 << 20, false).unwrap();
    let source = b"<script src=report></script><script src=unexpected></script>";
    for cancel in [false, true] {
        let mut sink = Sink::new(&cx, "publish('a',1,''); publish('b',2,'')");
        sink.cancel = cancel;
        sink.reject = Some(Error::Failed("host rejection"));
        let expected = if cancel { Error::Interrupted } else { Error::Failed("host rejection") };
        assert_eq!(sink.run(source, Request::Run), Err(expected));
        assert_eq!(sink.messages.as_slice().len(), 1);
        assert!(!sink.completed);
        assert_eq!(cx.take_stop(), None);
    }
}
