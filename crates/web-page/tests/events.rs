use js_engine::{Buf, Context, Goal, Stop, Value, evaluate, initialize_standard};
use web_api_dom::{MouseInput, MouseKind, WheelInput, complete, dispatch_mouse, dispatch_wheel, install};
use web_page::{Answer, Error, FormResponse, Host, Page, Resource};

const ITEM: usize = 4;
const WHEEL: WheelInput = WheelInput {
    client_x: 8, client_y: 12, scroll_x: 10, scroll_y: 20, delta_x: 5., delta_y: 10.,
};

fn input(kind: MouseKind) -> MouseInput {
    MouseInput { kind, client_x: -12, client_y: 47, button: 0, buttons: 0, detail: 2 }
}

fn page(stress: bool) -> Context {
    let cx = Context::new(32 << 20, stress).unwrap();
    initialize_standard(&cx).unwrap();
    let tree = web_html::parse(&cx, b"<div id=item>text</div>").unwrap();
    install(&cx, &tree).unwrap();
    cx
}

fn check(cx: &Context, source: &str) {
    let mut units = Buf::new();
    for unit in source.encode_utf16() { units.push(unit); }
    let value = evaluate(cx, units.as_slice(), Goal::Script).unwrap();
    assert_eq!(value.as_bool(), Some(true), "{source}");
}

#[test]
fn wheel_on_a_standalone_document_checks_only_its_event_path() {
    let cx = page(false);
    let mut actions = 0;
    let pending = dispatch_wheel(&cx, ITEM, WHEEL, || {
        actions += 1;
        (15, 30)
    }).unwrap();
    assert!(!pending);
    assert_eq!(actions, 1);
    for target in [0, ITEM + 1, usize::MAX] {
        let error = dispatch_wheel(&cx, target, WHEEL, || panic!("scroll for target {target}")).unwrap_err();
        let exception = error.exception().unwrap();
        let name = cx.get(exception, cx.key("name").unwrap()).unwrap();
        let message = cx.get(exception, cx.key("message").unwrap()).unwrap();
        assert!(cx.strict_equals(name, cx.string("RangeError").unwrap()), "target {target}");
        assert!(cx.with_str(message, |units| !String::from_utf16_lossy(units).contains("mouse")).unwrap(),
            "target {target}");
    }
}

#[test]
fn standalone_wheel_capture_and_cancellation_survive_collection() {
    let cx = page(true);
    check(&cx, "let item = document.getElementById('item'), log = '', saved;
        document.addEventListener('wheel', function(e) {
            if (this === document && e.eventPhase === 1 && e.target === item) log += 'C';
            throw 7;
        }, {capture:true, passive:true});
        item.addEventListener('wheel', e => {
            saved = e;
            e.preventDefault();
            log += e.eventPhase;
        }, {passive:true});
        document.addEventListener('wheel', e => log += e.eventPhase);
        true");
    cx.heap().collect();
    let mut actions = 0;
    let pending = dispatch_wheel(&cx, ITEM, WHEEL, || {
        actions += 1;
        (15, 30)
    }).unwrap();
    assert!(!pending);
    assert_eq!(actions, 1);
    check(&cx, "log === 'C23' && saved.isTrusted && saved instanceof WheelEvent &&
        !saved.cancelable && !saved.defaultPrevented && saved.pageX === 23 && saved.pageY === 42");

    check(&cx, "let cancel = true;
        document.addEventListener('wheel', e => {
            log += 'D';
            if (cancel) e.preventDefault();
        }, {capture:true, passive:false});
        true");
    cx.heap().collect();
    let pending = dispatch_wheel(&cx, ITEM, WHEEL, || panic!("scrolled before capture")).unwrap();
    assert!(!pending);
    check(&cx, "log === 'C23CD23' && saved.cancelable && saved.defaultPrevented &&
        saved.pageX === 18 && saved.pageY === 32");
    check(&cx, "cancel = false; true");
    let pending = dispatch_wheel(&cx, ITEM, WHEEL, || panic!("scrolled before dispatch")).unwrap();
    assert!(pending);
    check(&cx, "log === 'C23CD23CD23' && saved.cancelable && !saved.defaultPrevented &&
        saved.currentTarget === null && saved.eventPhase === 0");
}

#[test]
fn parser_script_in_a_second_realm_receives_trusted_input_on_the_same_tree() {
    let cx = page(false);
    let realm = cx.new_realm().unwrap();
    cx.in_realm(realm, || {
        initialize_standard(&cx)?;
        let html = br#"<div id=item>text</div><script>
            let item = document.getElementById('item'), seen = '', saved;
            let ready = document.readyState;
            document.readyState = 'complete';
            document.addEventListener('readystatechange', function(e) {
                if (e.isTrusted && !e.bubbles && !e.cancelable && e.target === document &&
                    e.currentTarget === this && this.readyState === 'complete') ready += '!';
            });
            function record(e) {
                if (e.target === item && e.currentTarget === this)
                    seen += this.nodeName + e.eventPhase;
            }
            document.addEventListener('click', record, true);
            document.body.addEventListener('click', record, true);
            item.addEventListener('click', function(event) {
                record.call(this, event);
                saved = event;
                this.id = 'changed';
                event.preventDefault();
            });
            item.addEventListener('click', record, true);
            document.body.addEventListener('click', record);
            document.addEventListener('click', record);
            ready === 'loading' && document.readyState === 'loading'
        </script>"#;
        let tree = web_html::parse_with_scripts::<web_dom::Error>(&cx, html, |tree, source| {
            install(&cx, tree).unwrap();
            check(&cx, source);
            Ok(())
        }).unwrap();
        complete(&cx)?;
        complete(&cx)?;
        assert_eq!(web_api_dom::listener_count(&cx, &tree.node(0).unwrap())?, 3);
        assert_eq!(web_api_dom::listener_count(&cx, &tree.node(ITEM).unwrap())?, 2);
        check(&cx, "ready === 'loading!' && document.readyState === 'complete' &&
            item instanceof EventTarget && document instanceof EventTarget");
        cx.heap().collect();
        assert!(!dispatch_mouse(&cx, ITEM, input(MouseKind::Click))?);
        assert!(web_html::serialize(&tree).unwrap().contains("id=\"changed\""));
        check(&cx, "seen === '#document1BODY1DIV2DIV2BODY3#document3' &&
            saved.isTrusted && saved instanceof Event && saved instanceof MouseEvent &&
            saved.type === 'click' && saved.clientX === -12 && saved.clientY === 47 &&
            saved.button === 0 && saved.buttons === 0 && saved.detail === 2 &&
            saved.bubbles && saved.composed && saved.cancelable && saved.defaultPrevented &&
            saved.currentTarget === null && saved.eventPhase === Event.NONE &&
            saved.target === document.getElementById('changed')");
        Ok(())
    }).unwrap();
    check(&cx, "document.readyState === 'loading' && document.getElementById('item') !== null");
}

#[test]
fn snapshots_keep_closures_and_skip_removed_registrations_under_collection() {
    let cx = page(true);
    check(&cx, "let item = document.getElementById('item'), log = '';
        function late() { log += 'L'; }
        function removeMe() { log += 'R'; }
        function first() {
            log += 'F';
            item.removeEventListener('click', removeMe);
            item.addEventListener('click', removeMe);
            item.addEventListener('click', late);
            document.addEventListener('click', late);
        }
        item.addEventListener('click', first, {once: true});
        item.addEventListener('click', removeMe);
        item.addEventListener('click', first);
        item.addEventListener('click', function() {
            item.addEventListener('click', function() { log += 'B'; }, {once: true});
        }, {capture: true, once: true});
        (function(s) {
            item.addEventListener('click', function(e) { log += s; e.preventDefault(); }, {passive: true});
        })('P');
        true");
    cx.heap().collect();
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::Click)).unwrap());
    check(&cx, "log === 'FPBL'");
    cx.heap().collect();
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::Click)).unwrap());
    check(&cx, "log === 'FPBLPRLL'");
}

#[test]
fn propagation_exceptions_and_object_receivers() {
    let cx = page(false);
    check(&cx, "let item = document.getElementById('item'), log = '';
        let obj = {handleEvent(e) { if (this === obj) log += e.type; }};
        document.addEventListener('mousedown', obj);
        document.addEventListener('mousedown', function(e) { e.stopPropagation(); throw 2; }, true);
        document.addEventListener('mousedown', obj, true);
        item.addEventListener('mousedown', obj);
        item.addEventListener('mouseup', function(e) { log += e.type; e.stopImmediatePropagation(); });
        item.addEventListener('mouseup', obj);
        document.addEventListener('mouseup', obj);
        item.addEventListener('mousemove', obj);
        item.addEventListener('mousemove', obj, true);
        item.removeEventListener('mousemove', obj, {capture: true});
        true");
    for kind in [MouseKind::Down, MouseKind::Up, MouseKind::Move] {
        assert!(dispatch_mouse(&cx, ITEM, input(kind)).unwrap());
    }
    check(&cx, "log === 'mousedownmouseupmousemove'");
}

#[test]
fn stop_cleanup_prevents_further_callbacks_and_allows_a_later_dispatch() {
    let cx = page(false);
    cx.define(cx.global(), cx.key("interrupt").unwrap(), cx.native_function(|cx, _| {
        cx.termination_flag().request();
        Ok(Value::undefined())
    }, &[]).unwrap()).unwrap();
    check(&cx, "let saved, calls = 0;
        document.addEventListener('click', function(e) { saved = e; interrupt(); }, {once:true});
        document.addEventListener('click', function() { calls++; }); true");
    cx.termination_flag().request();
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::Click)).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    check(&cx, "saved === undefined && calls === 0");
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::Click)).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    check(&cx, "saved.currentTarget === null && saved.eventPhase === 0 && calls === 0");
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::Click)).unwrap());
    check(&cx, "calls === 1");
}

#[test]
fn full_depth_traversal_is_iterative_and_bad_indices_are_rejected() {
    let cx = Context::new(32 << 20, false).unwrap();
    initialize_standard(&cx).unwrap();
    let mut tree = web_dom::Tree::new(&cx).unwrap();
    for _ in 1..web_dom::MAX_NODES {
        tree.append(web_dom::Data::Element(web_dom::Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
    }
    tree.checkpoint().unwrap();
    install(&cx, &tree).unwrap();
    let last = tree.node(tree.count() - 1).unwrap();
    assert_eq!(web_api_dom::listener_count(&cx, &last).unwrap(), 0);
    assert!(last.wrapper().same_bits(Value::undefined()));
    check(&cx, "let total = 0;
        document.addEventListener('click', function(e) { total += e.eventPhase; }, true);
        document.addEventListener('click', function(e) { total += e.eventPhase; }); true");
    for bad in [0, tree.count(), usize::MAX] {
        dispatch_mouse(&cx, bad, input(MouseKind::Click)).unwrap_err().exception().unwrap();
    }
    assert!(dispatch_mouse(&cx, tree.count() - 1, input(MouseKind::Click)).unwrap());
    check(&cx, "total === 4");
}

#[test]
fn listener_conversion_and_delivery_do_not_trust_script_property_lookups() {
    let cx = page(false);
    check(&cx, "let item = document.getElementById('item'), saved, order = '', errors = 0;
        try { item.addEventListener('click', 0); } catch (e) { if (e instanceof TypeError) errors++; }
        try { item.addEventListener('click'); } catch (e) { if (e instanceof TypeError) errors++; }
        try { item.addEventListener.call({}, 'click', null); } catch (e) { if (e instanceof TypeError) errors++; }
        try { Event.prototype.preventDefault.call(item); } catch (e) { if (e instanceof TypeError) errors++; }
        let options = {
            get capture() { order += 'c'; return true; },
            get once() { order += 'o'; return true; },
            get passive() { order += 'p'; return false; },
            get signal() { order += 's'; }
        };
        function callback(e) { saved = e; e.returnValue = false; }
        item.addEventListener('dblclick', callback, options);
        item.removeEventListener('dblclick', null, options);
        Object.defineProperty(document, 'getElementById', {get() { throw 1; }});
        Object.defineProperty(item, 'parentNode', {get() { throw 1; }});
        document = {};
        MouseEvent = undefined;
        errors === 4 && order === 'copsc'");
    dispatch_mouse(&cx, ITEM + 1, input(MouseKind::Click)).unwrap_err().exception().unwrap();
    assert!(!dispatch_mouse(&cx, ITEM, input(MouseKind::DoubleClick)).unwrap());
    check(&cx, "saved.type === 'dblclick' && saved.detail === 2 && saved.target === item &&
        saved.defaultPrevented && !saved.returnValue && saved.view === globalThis");
    assert!(dispatch_mouse(&cx, ITEM, input(MouseKind::DoubleClick)).unwrap());
}

#[test]
fn unimplemented_dispatch_and_signal_options_are_stops() {
    let cx = page(false);
    for (script, feature) in [
        ("document.dispatchEvent({})", "script event dispatch"),
        ("new Event('click')", "script event construction"),
        ("document.addEventListener('click', function() {}, {signal: {}})", "AbortSignal event listener"),
    ] {
        let mut units = Buf::new();
        for unit in script.encode_utf16() { units.push(unit); }
        assert!(evaluate(&cx, units.as_slice(), Goal::Script).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported(feature)));
    }
}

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

fn verify(page: &Page<'_>, script: &str) {
    let mut source = Buf::new();
    for unit in script.encode_utf16() { source.push(unit); }
    assert_eq!(page.evaluate(source.as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

#[test]
fn document_counters_include_whitespace_and_live_registrations_only() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/a", b"<!doctype html><body> <div id=item><!--a--> </div>", &mut Inline).unwrap();
    assert_eq!(page.counters(), Ok((9, 0)));
    verify(&page, "let item = document.getElementById('item');
        function cb() {}
        item.addEventListener('click', cb);
        true");
    cx.heap().collect();
    assert_eq!(page.counters(), Ok((9, 1)));
    verify(&page, "item.addEventListener('click', cb, {once:true});
        item.addEventListener('click', cb, true);
        item.addEventListener('ignored', null);
        document.addEventListener('click', cb);
        item.firstChild.addEventListener('custom', cb);
        item.lastChild.addEventListener('custom', cb);
        true");
    cx.heap().collect();
    assert_eq!(page.counters(), Ok((9, 5)));
    verify(&page, "item.removeEventListener('click', cb);
        item.removeEventListener('click', cb);
        let reads = 0;
        Object.defineProperty(document, 'childNodes', {get() { reads++; throw 1; }});
        Object.defineProperty(item, 'addEventListener', {get() { reads++; throw 2; }});
        true");
    let other = Page::load(&cx, "/b", b"", &mut Inline).unwrap();
    assert_eq!(other.counters(), Ok((4, 0)));
    cx.heap().collect();
    assert_eq!(page.counters(), Ok((9, 4)));
    verify(&page, "reads === 0");
    cx.termination_flag().request();
    assert_eq!(page.counters(), Err(Error::Interrupted));
    assert_eq!(page.counters(), Ok((9, 4)));
}

#[test]
fn counters_follow_once_and_mutation_during_readiness() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/ready", br#"<script>
        function old() {}
        function added() {}
        document.addEventListener('readystatechange', function() {
            document.removeEventListener('readystatechange', old);
            document.body.addEventListener('click', added);
        }, {once:true});
        document.addEventListener('readystatechange', old);
    </script>"#, &mut Inline).unwrap();
    cx.heap().collect();
    assert_eq!(page.counters(), Ok((6, 1)));
    verify(&page, "document.body.removeEventListener('click', added); true");
    assert_eq!(page.counters(), Ok((6, 0)));
}

#[test]
fn readiness_matches_window_and_document_phases_and_listener_jobs() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", br#"<body><script>
        let log = document.readyState, held;
        function record(e) {
            if (e.target !== document || !e.isTrusted || e.cancelable || e.composed ||
                e.bubbles !== (e.type === 'DOMContentLoaded') || this !== e.currentTarget) throw 1;
            let name = e.type === 'readystatechange' ? document.readyState : e.type;
            log += '|' + name + (this === window ? 'W' : 'D') + e.eventPhase;
            held = e;
            queueMicrotask(function() { log += 'j' + e.eventPhase; });
        }
        function bind(name) {
            window.addEventListener(name, record, true);
            window.addEventListener(name, record);
            document.addEventListener(name, record, true);
            document.addEventListener(name, record);
        }
        bind('readystatechange');
        bind('DOMContentLoaded');
        bind('load');
    </script>"#, &mut Inline).unwrap();
    verify(&page, "log === 'loading|interactiveW1j1|interactiveD2j2|interactiveD2j2' +
        '|DOMContentLoadedW1j1|DOMContentLoadedD2j2|DOMContentLoadedD2j2|DOMContentLoadedW3j3' +
        '|completeW1j1|completeD2j2|completeD2j2|loadW2j2|loadW2j2' &&
        held.currentTarget === null && held.eventPhase === 0 && held.target === document");
    assert_eq!(page.counters().unwrap().1, 12);
}

#[test]
fn window_capture_can_cancel_propagation_and_jobs_change_the_snapshot() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", br#"<script>
        let log = '';
        function removed() { log += 'removed'; }
        window.addEventListener('DOMContentLoaded', function(e) {
            e.stopPropagation();
            queueMicrotask(function() { removeEventListener('DOMContentLoaded', removed, true); });
            queueMicrotask(function() { throw 1; });
            throw 2;
        }, true);
        window.addEventListener('DOMContentLoaded', removed, true);
        window.addEventListener('DOMContentLoaded', function() { log += 'next'; }, true);
        document.addEventListener('DOMContentLoaded', function() { log += 'document'; });
        window.addEventListener('DOMContentLoaded', function() { log += 'bubble'; });
        window.addEventListener('load', function() { log += 'load'; });
    </script>"#, &mut Inline).unwrap();
    verify(&page, "log === 'nextload'");
    assert_eq!(page.counters().unwrap().1, 5);
}

struct ParserResources { sheet: bool, fail: bool }

impl Host for ParserResources {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, name: &str, destination: web_page::Destination) -> Result<Resource<Self::Bytes>, Error> {
        use web_page::{Destination, Source};
        match (name, destination) {
            ("sheet.css", Destination::Style) => {
                self.sheet = true;
                Ok(Resource { path: "/sheet.css".into(), source: Source::Bytes(b"body { margin:0 }") })
            }
            ("last.js", Destination::ClassicScript) => {
                assert!(self.sheet);
                if self.fail { return Err(Error::Unavailable(name.into())); }
                Ok(Resource { path: "/last.js".into(), source: Source::Bytes(b"state += document.readyState;") })
            }
            _ => panic!("unexpected parser resource"),
        }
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

#[test]
fn blocking_resources_precede_dispatch_and_stops_abort_readiness() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = br#"<script>
        let state = '';
        window.addEventListener('DOMContentLoaded', function() { state += document.readyState; });
        window.addEventListener('load', function() { state += document.readyState; });
    </script><link rel="stylesheet" href="sheet.css"><script src="last.js"></script>"#;
    let mut resources = ParserResources { sheet: false, fail: true };
    assert_eq!(Page::load(&cx, "/", html, &mut resources).unwrap_err(), Error::Unavailable("last.js".into()));
    let page = Page::load(&cx, "/", html, &mut ParserResources { sheet: false, fail: false }).unwrap();
    verify(&page, "state === 'loadinginteractivecomplete'");
    let stop = br#"<script>
        addEventListener('DOMContentLoaded', function() { queueMicrotask(function() { new Event('stop'); }); });
        addEventListener('load', function() { document.title = 'late'; });
    </script>"#;
    assert_eq!(Page::load(&cx, "/", stop, &mut Inline).unwrap_err(), Error::Unsupported("script event construction"));
    assert_eq!(cx.take_stop(), None);
}

#[test]
fn termination_during_window_callback_propagates_past_page_exceptions() {
    struct CancelOnJob;

    impl js_engine::Host for CancelOnJob {
        fn job_queued(&self, cx: &Context) { cx.termination_flag().request(); }
    }

    let cx = Context::with_host(16 << 20, false, &CancelOnJob).unwrap();
    let html = br#"<script>
        window.addEventListener('DOMContentLoaded', function() {
            try { queueMicrotask(function() {}); } catch (e) {}
        }, true);
        window.addEventListener('load', function() { new Event('late'); });
    </script>"#;
    assert_eq!(Page::load(&cx, "/", html, &mut Inline).unwrap_err(), Error::Interrupted);
    assert_eq!(cx.take_stop(), None);
    cx.run_jobs().unwrap();
}
