use js_engine::{Buf, Context, EvaluationError, Object, Stop, Value};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use web_page::{Answer, Error, FormResponse, Host, Page, Resource, StorageError, StorageHooks, TextResponse, Viewport};
use web_page::text::{self, Font, Glyph, Metrics};
use web_protocol::{InspectorValue, MAX_STORAGE_BYTES, MAX_STORAGE_KEYS, MouseAction, MouseInput, ValueFailure};

struct Browser(Option<StorageHooks>);

impl Host for Browser {
    type Bytes = &'static [u8];

    fn storage_hooks(&self) -> Option<StorageHooks> { self.0 }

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

fn units(iter: impl IntoIterator<Item = u16>) -> Buf<u16> {
    let mut text = Buf::new();
    for unit in iter { text.push(unit); }
    text
}

fn check(page: &Page<'_>, script: &str) {
    let result = page.evaluate(units(script.encode_utf16()).as_slice());
    assert_eq!(result.unwrap_or_else(|error| panic!("{script}: {error}")).as_bool(), Some(true), "{script}");
}

fn stopped(page: &Page<'_>, script: &str, expected: StorageError) {
    let result = page.evaluate(units(script.encode_utf16()).as_slice());
    assert!(matches!(result, Err(EvaluationError::Runtime(error)) if error.exception().is_err()), "{script}");
    assert_eq!(page.storage_error(), Some(expected), "{script}");
    assert_eq!(page.cookie_error(), None);
}

const EMPTY: StorageHooks = StorageHooks {
    length: || Ok(0),
    key: |_| Ok(None),
    get: |_| Ok(None),
    set: |_, _| panic!("unexpected write"),
    remove: |_| panic!("unexpected removal"),
    clear: || panic!("unexpected clear"),
};

#[test]
fn storage_survives_turns_replacement_and_collection_with_the_hosts_key_order() {
    struct Entry { key: Buf<u16>, value: Buf<u16> }
    static STORE: Mutex<[Option<Entry>; 8]> = Mutex::new([const { None }; 8]);
    let mut browser = Browser(Some(StorageHooks {
        length: || Ok(STORE.lock().unwrap().iter().flatten().count() as u32),
        key: |index| Ok(STORE.lock().unwrap().iter().rev().flatten().nth(index as usize)
            .map(|entry| units(entry.key.as_slice().iter().copied()))),
        get: |key| Ok(STORE.lock().unwrap().iter().flatten().find(|e| e.key.as_slice() == key)
            .map(|entry| units(entry.value.as_slice().iter().copied()))),
        set: |key, value| {
            let mut store = STORE.lock().unwrap();
            let pos = store.iter().position(|entry| entry.as_ref().is_some_and(|e| e.key.as_slice() == key))
                .or_else(|| store.iter().position(Option::is_none)).unwrap();
            store[pos] = Some(Entry { key: units(key.iter().copied()), value: units(value.iter().copied()) });
            Ok(())
        },
        remove: |key| {
            for entry in STORE.lock().unwrap().iter_mut() {
                if entry.as_ref().is_some_and(|e| e.key.as_slice() == key) { *entry = None; }
            }
            Ok(())
        },
        clear: || { *STORE.lock().unwrap() = [const { None }; 8]; Ok(()) },
    }));
    let cx = Context::new(32 << 20, false).unwrap();
    let preload = units("let saved = localStorage; saved.setItem('tea', 1)".encode_utf16());
    let html = br#"<script>saved.setItem('milk',null); saved.setItem('',false);
        saved.setItem('sugar',undefined); saved.setItem('tea',3)</script>"#;
    let first = Page::load_with_scripts(&cx, "/", html, &mut browser, &[preload.as_slice()]).unwrap();
    cx.heap().collect();
    check(&first, "saved === window.localStorage && saved instanceof Storage && saved.length === 4 && \
        Object.prototype.toString.call(saved) === '[object Storage]' && saved.getItem('tea') === '3' && \
        saved.getItem('milk') === 'null' && saved.getItem('') === 'false' && saved.getItem('sugar') === 'undefined'");
    check(&first, "saved.key(1.9) === '' && saved.key(4294967296) === 'sugar' && saved.key(-1) === null && \
        saved.key(NaN) === 'sugar' && saved.key(Infinity) === 'sugar' && saved.key(4) === null");
    check(&first, r"saved.setItem('\ud801', '\udc02\x00x') === undefined && saved.key(0) === '\ud801'");
    let peer = Page::load(&cx, "/", b"", &mut browser).unwrap();
    check(&peer, r"localStorage.getItem('\ud801') === '\udc02\x00x' && localStorage.removeItem('tea') === undefined");
    check(&first, "saved.getItem('tea') === null && saved.length === 4");
    drop(first);
    let replacement = Page::load(&cx, "/next", b"", &mut browser).unwrap();
    let other = Page::load(&cx, "/", b"", &mut Browser(Some(EMPTY))).unwrap();
    cx.heap().collect();
    check(&other, "localStorage.getItem('milk') === null && localStorage.length === 0");
    check(&replacement, "localStorage.getItem('milk') === 'null' && localStorage.clear() === undefined");
    check(&peer, "localStorage.length === 0");
}

#[test]
fn receiver_arity_and_reentrant_conversion_precede_the_host_call() {
    static SETS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(16 << 20, true).unwrap();
    let mut host = Browser(Some(StorageHooks {
        set: |key, value| {
            let expected = [("inner", "1"), ("outer", "3")][SETS.fetch_add(1, Ordering::Relaxed)];
            assert!(key.iter().copied().eq(expected.0.encode_utf16()));
            assert!(value.iter().copied().eq(expected.1.encode_utf16()));
            Ok(())
        },
        ..EMPTY
    }));
    let page = Page::load(&cx, "/", b"", &mut host).unwrap();
    check(&page, "let area = localStorage; let reads = 0; let arg = {toString(){reads++; return 'x'}}; \
        area.getItem.length === 1 && area.setItem.length === 2 && area.removeItem.length === 1 && \
        area.clear.length === 0 && area.key.length === 1");
    for script in [
        "new Storage()", "area.key()", "area.getItem()", "area.setItem(arg)", "area.removeItem()",
        "area.setItem.call({},arg,arg)", "area.getItem.call({},arg)", "area.removeItem.call({},arg)",
        "area.key.call({},arg)", "area.clear.call({})", "area.getItem(Symbol())",
        "Object.getOwnPropertyDescriptor(Storage.prototype,'length').get.call({})",
        "Object.getOwnPropertyDescriptor(window,'localStorage').get.call({})",
    ] {
        check(&page, &format!("try {{ {script}; false }} catch (e) {{ e instanceof TypeError && reads === 0 }}"));
    }
    check(&page, "try { area.setItem({toString(){throw 7}},arg); false } catch(e){ e === 7 && reads === 0 }");
    cx.heap().collect();
    check(&page, "area.setItem({toString(){area.setItem('inner',1); reads++; return 'outer'}}, \
        {toString(){return reads + 2}}); reads === 1");
    assert_eq!(SETS.load(Ordering::Relaxed), 2);
}

#[test]
fn every_getter_checks_access_and_catchable_errors_keep_the_original_brand() {
    static LENGTHS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Browser(Some(StorageHooks {
        length: || if LENGTHS.fetch_add(1, Ordering::Relaxed) == 0 { Ok(0) } else { Err(StorageError::Denied) },
        get: |_| Err(StorageError::Denied),
        ..EMPTY
    }));
    let page = Page::load(&cx, "/", b"", &mut host).unwrap();
    check(&page, "let area = localStorage; let Original = DOMException; \
        Object.defineProperty(window,'DOMException',{get(){throw 42}}); true");
    for script in ["localStorage", "window.localStorage", "area.length", "area.getItem('')"] {
        check(&page, &format!("try {{ {script}; false }} catch (e) {{ e instanceof Original && \
            e.code === 18 && e.name === 'SecurityError' && e.code === Original.SECURITY_ERR }}"));
        assert_eq!(page.storage_error(), None);
    }
    assert_eq!(LENGTHS.load(Ordering::Relaxed), 4);
    let missing = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    assert!(missing.evaluate(units("localStorage".encode_utf16()).as_slice()).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("localStorage")));
}

#[test]
fn exact_quota_and_rejected_writes_leave_committed_data_intact() {
    static SAVED: Mutex<Option<Buf<u16>>> = Mutex::new(None);
    static WRITES: AtomicUsize = AtomicUsize::new(0);
    const CAPACITY: usize = MAX_STORAGE_BYTES / 2;
    let cx = Context::new(96 << 20, false).unwrap();
    let mut host = Browser(Some(StorageHooks {
        set: |key, value| {
            WRITES.fetch_add(1, Ordering::Relaxed);
            if key != [b'x' as u16] { return Err(StorageError::Quota); }
            assert_eq!(value.len(), CAPACITY - 1);
            *SAVED.lock().unwrap() = Some(units(value.iter().copied()));
            Ok(())
        },
        get: |key| {
            if key == [b'x' as u16] {
                return Ok(SAVED.lock().unwrap().as_ref().map(|text| units(text.as_slice().iter().copied())));
            }
            Ok(Some(units(std::iter::repeat_n(65, CAPACITY - 1))))
        },
        ..EMPTY
    }));
    let page = Page::load(&cx, "/", b"", &mut host).unwrap();
    check(&page, "let area = localStorage; let full = area.getItem('source'); \
        area.setItem('x',full); area.getItem('x').length === 5242879");
    for script in ["area.setItem('x',full+'!')", "area.setItem('another','')"] {
        check(&page, &format!("try {{ {script}; false }} catch(e) {{ e instanceof DOMException && \
            e.name === 'QuotaExceededError' && e.code === 22 && e.code === DOMException.QUOTA_EXCEEDED_ERR }}"));
        assert_eq!(page.storage_error(), None);
        check(&page, "area.getItem('x') === full");
    }
    assert_eq!(WRITES.load(Ordering::Relaxed), 2);
    check(&page, "let huge = full + '!!'; try {area.setItem(huge,{toString(){throw 23}}); false} catch(e){e===23}");
    stopped(&page, "area.removeItem(huge)", StorageError::Limit);
    stopped(&page, "queueMicrotask(() => area.setItem('late','write')); area.getItem(huge)", StorageError::Limit);
    check(&page, "1 + 1 === 2");
    assert_eq!(WRITES.load(Ordering::Relaxed), 2);
    *SAVED.lock().unwrap() = None;
}

#[test]
fn host_and_transport_failures_abort_evaluation_jobs_and_result_getters() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, false).unwrap();
    let mut host = Browser(Some(StorageHooks {
        length: || Ok(0),
        key: |_| Err(StorageError::Limit),
        get: |_| match READS.fetch_add(1, Ordering::Relaxed) {
            0 | 1 => Err(StorageError::Internal),
            2 => Ok(Some(units(std::iter::repeat_n(0, MAX_STORAGE_BYTES / 2 + 1)))),
            _ => Ok(None),
        },
        ..EMPTY
    }));
    let page = Page::load(&cx, "/", b"", &mut host).unwrap();
    stopped(&page, "let caught = false; try {localStorage.getItem('x')} catch(e){caught = true}", StorageError::Internal);
    check(&page, "!caught");
    assert_eq!(page.storage_error(), None);
    let result = page.evaluate(units("({get answer(){ return localStorage.getItem('x') }})".encode_utf16()).as_slice()).unwrap();
    assert!(cx.get(result, cx.key("answer").unwrap()).unwrap_err().exception().is_err());
    assert_eq!(page.storage_error(), Some(StorageError::Internal));
    stopped(&page, "queueMicrotask(() => localStorage.key(1))", StorageError::Limit);
    stopped(&page, "localStorage.getItem('x')", StorageError::Limit);
    check(&page, "!caught && localStorage.getItem('x') === null");
    assert_eq!(page.storage_error(), None);
    assert_eq!(cx.take_stop(), None);
    host.0 = Some(StorageHooks { length: || Ok(MAX_STORAGE_KEYS + 1), ..EMPTY });
    let initial = units("localStorage".encode_utf16());
    assert!(matches!(Page::load_with_scripts(&cx, "/", b"", &mut host, &[initial.as_slice()]), Err(Error::Limit)));
    host.0 = Some(StorageHooks { length: || Err(StorageError::Internal), ..EMPTY });
    let html = b"<script>try {window.localStorage} catch(e){}</script>";
    let error = Page::load(&cx, "/", html, &mut host).unwrap_err();
    assert_eq!(error, Error::StorageHost);
    assert_eq!(error.to_string(), StorageError::Internal.message());
    let cause = std::error::Error::source(&error).unwrap();
    assert_eq!(cause.downcast_ref::<StorageError>(), Some(&StorageError::Internal));
    cx.termination_flag().request();
    assert_eq!(Page::load(&cx, "/", html, &mut host).unwrap_err(), Error::Interrupted);
}

#[test]
fn resumed_jobs_predating_a_storage_failure_survive_collection() {
    let cx = Context::new(32 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(StorageHooks {
        get: |_| Err(StorageError::Internal), ..EMPTY
    }))).unwrap();
    let source = units("let log = ''; queueMicrotask(() => log += 'a'); document.cookie".encode_utf16());
    assert!(page.evaluate(source.as_slice()).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("document.cookie")));
    stopped(&page, "queueMicrotask(() => log += 'b'); localStorage.getItem('x')", StorageError::Internal);
    cx.heap().collect();
    check(&page, "queueMicrotask(() => log += 'c'); log === ''");
    check(&page, "log === 'ac'");
    assert_eq!(cx.take_stop(), None);
}

fn result(page: &Page<'_>, script: &str) -> Value {
    page.evaluate(units(script.encode_utf16()).as_slice()).unwrap_or_else(|error| panic!("{script}: {error}"))
}

#[test]
fn inspection_does_not_enter_getters_after_a_storage_stop() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(StorageHooks {
        get: |_| Err(StorageError::Internal),
        key: |_| { CALLS.fetch_add(1, Ordering::Relaxed); Err(StorageError::Limit) },
        ..EMPTY
    }))).unwrap();
    let value = result(&page, "({get x(){return localStorage.key(0)}})");
    let _pin = value.downcast::<Object>().unwrap().borrow().unwrap();
    stopped(&page, "localStorage.getItem('x')", StorageError::Internal);
    assert_eq!(page.inspect_value(value), Err(ValueFailure::Internal));
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
    assert_eq!(page.storage_error(), Some(StorageError::Internal));
    cx.termination_flag().request();
    assert_eq!(page.inspect_value(value), Err(ValueFailure::Internal));
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert_eq!(page.storage_error(), Some(StorageError::Internal));
}

fn check_inspection_stop(script: &str) {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(StorageHooks {
        get: |_| Err(StorageError::Internal),
        key: |_| Err(StorageError::Limit),
        ..EMPTY
    }))).unwrap();
    let value = result(&page, script);
    assert_eq!(page.inspect_value(value), Err(ValueFailure::Internal));
    assert_eq!(page.storage_error(), Some(StorageError::Internal));
    assert_eq!(page.cookie_error(), None);
    assert_eq!(cx.take_stop(), None);
    check(&page, "queueMicrotask(() => { window.recovered = true }); true");
    check(&page, "window.recovered === true");
}

#[test]
fn inspection_storage_failure_in_a_getter_prevents_later_getters_and_jobs() {
    check_inspection_stop("({get x(){
        queueMicrotask(() => localStorage.key(0));
        try {return localStorage.getItem('x')} catch(e){return 2}
    },get y(){return localStorage.key(0)}})");
}

#[test]
fn inspection_storage_failure_in_a_job_stops_the_checkpoint() {
    check_inspection_stop("({get x(){
        queueMicrotask(() => localStorage.getItem('x'));
        queueMicrotask(() => localStorage.key(0));
        return 1
    }})");
}

#[test]
fn inspection_allows_catchable_storage_exceptions_and_success_under_collection() {
    let cx = Context::new(32 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(StorageHooks {
        get: |key| if key.is_empty() { Err(StorageError::Denied) } else { Ok(Some(units([0xd800]))) },
        set: |_, _| Err(StorageError::Quota),
        ..EMPTY
    }))).unwrap();
    let value = result(&page, "({
        get a(){try {localStorage.getItem('')} catch(e){return e.name === 'SecurityError'}},
        get b(){try {localStorage.setItem('x','y')} catch(e){return e.name === 'QuotaExceededError'}},
        get c(){return localStorage.getItem('x')}
    })");
    use InspectorValue::{Boolean, String};
    assert_eq!(page.inspect_value(value), Ok(InspectorValue::Object([
        ([97].into(), Boolean(true)), ([98].into(), Boolean(true)), ([99].into(), String([0xd800].into())),
    ].into())));
    assert_eq!(page.storage_error(), None);
    assert_eq!(cx.take_stop(), None);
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
fn input_and_request_callbacks_propagate_storage_stops_and_allow_fresh_turns() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Browser(Some(StorageHooks {
        length: || match READS.fetch_add(1, Ordering::Relaxed) {
            0 | 1 => Err(StorageError::Internal),
            2 => Err(StorageError::Limit),
            _ => Ok(0),
        },
        ..EMPTY
    }));
    let html = br#"<body style="margin:0"><script>
        let effects = 0;
        let xhr = new XMLHttpRequest();
        function update() { queueMicrotask(() => effects++); localStorage; effects++ }
        xhr.onload = update;
        xhr.open('GET', '/x'); xhr.send();
        document.addEventListener('mousemove', update);
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut host).unwrap();
    let pending = page.take_request().unwrap().unwrap();
    assert_eq!(page.complete_request(pending.serial, Ok(TextResponse { status: 200, text: "" })), Err(Error::StorageHost));
    let view = Viewport { width: 100, height: 80, scale: 1 };
    let input = MouseInput::new(10., 10., MouseAction::Move).unwrap();
    assert_eq!(page.mouse(view, &mut Face, input), Err(Error::StorageHost));
    assert_eq!(page.mouse(view, &mut Face, input), Err(Error::Limit));
    page.mouse(view, &mut Face, input).unwrap();
    assert_eq!(page.storage_error(), None);
    check(&page, "effects === 2");
}
