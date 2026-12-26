use js_engine::{Buf, Context, Key, Object as JsObject, Stop, Value};
use web_page::{Answer, CookieError, CookieHooks, Error, FormResponse, Host, Page, Resource};
use web_protocol::{InspectorValue, MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES, ValueFailure, encode_value};
use InspectorValue::{Array, Boolean, Null, Number, Object, String};
use ValueFailure::{Chain, Internal, Unsupported};

struct Browser(Option<CookieHooks>);

impl Host for Browser {
    type Bytes = &'static [u8];

    fn cookie_hooks(&self) -> Option<CookieHooks> { self.0 }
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

fn evaluate(page: &Page<'_>, script: &str) -> Value {
    page.evaluate(source(script).as_slice()).unwrap_or_else(|error| panic!("{script}: {error}"))
}

fn inspect(page: &Page<'_>, script: &str) -> Result<InspectorValue, ValueFailure> {
    page.inspect_value(evaluate(page, script))
}

fn object<const N: usize>(fields: [(&str, InspectorValue); N]) -> InspectorValue {
    Object(fields.into_iter().map(|(key, value)| (key.encode_utf16().collect(), value)).collect())
}

#[test]
fn shadowdriver_tab_readiness() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    // Shadowdriver generated crawler/tab_readiness.js.
    let script = r#"
"use strict";
(() => {
    const snapshot = window.__grabReadinessSnapshot ? window.__grabReadinessSnapshot() : undefined;
    return {
        documentReady: document.readyState === "complete",
        lastMutation: snapshot?.lastMutation ?? 0,
        pendingAnimationFrames: snapshot?.pendingAnimationFrames ?? 0,
        pendingNetwork: snapshot?.pendingNetwork ?? 0,
        pendingTimers: snapshot?.pendingTimers ?? 0,
        pendingXhr: snapshot?.pendingXhr ?? 0,
    };
})();
"#;
    assert_eq!(inspect(&page, script), Ok(object([
        ("documentReady", Boolean(true)), ("lastMutation", Number(0.)),
        ("pendingAnimationFrames", Number(0.)), ("pendingNetwork", Number(0.)),
        ("pendingTimers", Number(0.)), ("pendingXhr", Number(0.)),
    ])));
}

#[test]
fn detached_tree_preserves_own_key_order_and_code_units() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    assert_eq!(inspect(&page, r#"
        var obj = Object.create(null);
        obj.__proto__ = 1;
        obj["\ud800x"] = "\udf03";
        obj[3] = false;
        obj.zero = "\0";
        obj[Symbol()] = 2;
        obj[1] = null;
        obj.skip = undefined;
        Object.defineProperty(obj, 'hidden', {get(){throw 1}});
        obj
    "#), Ok(Object([
        ([49].into(), Null), ([51].into(), Boolean(false)),
        ("__proto__".encode_utf16().collect(), Number(1.)),
        ([0xd800, 120].into(), String([0xdf03].into())),
        ("zero".encode_utf16().collect(), String([0].into())),
    ].into())));
    assert_eq!(inspect(&page, "({toJSON(){throw 1},a:3})"),
        Ok(object([("toJSON", object([])), ("a", Number(3.))])));
    assert_eq!(inspect(&page, "Object.create({ inherited:1 })"), Ok(object([])));
}

#[test]
fn arrays_read_inherited_indices_and_snapshot_length() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    let result = inspect(&page, "
        var a = [undefined, , , -0, NaN, Infinity, -Infinity];
        Array.prototype[1] = 4;
        a.extra = true;
        Object.defineProperty(a, 0, {get(){ a.push(42); }});
        a
    ").unwrap();
    assert_eq!(result, Array([Null, Number(4.), Null, Number(0.), Null, Null, Null].into()));
    let Array(items) = result else { unreachable!() };
    assert!(matches!(items[3], Number(n) if n.is_sign_positive()));
}

#[test]
fn getters_reenter_under_collection_and_only_active_ancestors_are_cycles() {
    let cx = Context::new(32 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    let value = evaluate(&page, "
        var visits = 0, child = {get n(){return ++visits}};
        var parent = {
            get first(){delete this.next; this.added = 7; return {child:child}},
            next:4, second:child
        };
        parent
    ");
    let _pin = value.downcast::<JsObject>().unwrap().borrow().unwrap();
    cx.heap().collect();
    assert_eq!(page.inspect_value(value), Ok(object([
        ("first", object([("child", object([("n", Number(1.))]))])),
        ("second", object([("n", Number(2.))])),
    ])));
    assert_eq!(inspect(&page, "({get self(){visits++; return this}})"), Err(Chain));
    assert_eq!(evaluate(&page, "visits").as_number(), Some(3.));
}

#[test]
fn jobs_follow_the_last_getter_even_when_copy_fails() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    assert_eq!(inspect(&page, "
        var count = 0;
        ({get a(){queueMicrotask(() => count++);return count}, get b(){return count}})
    "), Ok(object([("a", Number(0.)), ("b", Number(0.))])));
    assert_eq!(evaluate(&page, "count").as_number(), Some(1.));
    assert_eq!(inspect(&page, "({get x(){queueMicrotask(() => count++);throw 1}})"), Err(Internal));
    assert_eq!(cx.take_stop(), None);
    assert_eq!(evaluate(&page, "count").as_number(), Some(2.));
    assert_eq!(inspect(&page, "({get x(){queueMicrotask(() => count++);return Symbol()}})"), Err(Unsupported));
    assert_eq!(evaluate(&page, "count").as_number(), Some(3.));
}

#[test]
fn primitive_roots_and_thrown_values_remain_with_the_evaluator() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    for script in ["undefined", "null", "false", "-0", "1n", "Symbol()", "'abc'"] {
        assert_eq!(inspect(&page, script), Err(Unsupported), "{script}");
    }
    for script in ["[Symbol()]", "({value:1n})"] {
        assert_eq!(inspect(&page, script), Err(Unsupported), "{script}");
    }
    let thrown = page.evaluate(source("throw -0").as_slice());
    assert!(matches!(thrown, Err(js_engine::EvaluationError::Runtime(e))
        if e.exception().unwrap().as_number().unwrap().is_sign_negative()));
    assert_eq!(cx.take_stop(), None);
}

#[test]
fn stops_and_host_errors_survive_inspection() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(CookieHooks {
        read: || Err(CookieError::Internal), write: |_| Err(CookieError::Limit),
    }))).unwrap();
    let value = evaluate(&page, "var called = false; ({get x(){called = true;return 1}})");
    cx.termination_flag().request();
    assert_eq!(page.inspect_value(value), Err(Internal));
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert_eq!(evaluate(&page, "called").as_bool(), Some(false));
    assert_eq!(inspect(&page, "({get x(){return document.cookie}})"), Err(Internal));
    assert_eq!(page.cookie_error(), Some(CookieError::Internal));
    assert_eq!(inspect(&page, "({get x(){queueMicrotask(() => document.cookie = 'x')}})"), Err(Internal));
    assert_eq!(page.cookie_error(), Some(CookieError::Limit));

    let other = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    assert_eq!(inspect(&other, "({get x(){return document.cookie}})"), Err(Internal));
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("document.cookie")));
}

#[test]
fn count_depth_and_wire_size_are_inclusive() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    let sparse = format!("var sparse = []; sparse.length = {}; sparse", MAX_VALUE_NODES - 1);
    assert!(matches!(inspect(&page, &sparse), Ok(Array(a)) if a.len() == MAX_VALUE_NODES - 1));
    assert_eq!(inspect(&page, "sparse.length++; sparse"), Err(Unsupported));
    assert_eq!(inspect(&page, "sparse.length = 4294967295; sparse"), Err(Unsupported));
    let deep = format!("var a = []; for(var i = 1; i < {MAX_VALUE_DEPTH}; i++) a = [a]; a");
    assert!(inspect(&page, &deep).is_ok());
    assert_eq!(inspect(&page, "[a]"), Err(Chain));
    let array = evaluate(&page, "[null,null]");
    let _pin = array.downcast::<JsObject>().unwrap().borrow().unwrap();
    let mut text = Buf::new();
    // 3 header bytes, 5 for the array, 5 for the string, 1 for null.
    for _ in 0..(MAX_VALUE_BYTES - 14) / 2 { text.push(0xd800); }
    let key = Key::index(0).unwrap();
    cx.define(array, key, cx.utf16(text.as_slice()).unwrap()).unwrap();
    assert_eq!(encode_value(&page.inspect_value(array).unwrap()).unwrap().len(), MAX_VALUE_BYTES);
    text.push(0);
    cx.define(array, key, cx.utf16(text.as_slice()).unwrap()).unwrap();
    assert_eq!(page.inspect_value(array), Err(Unsupported));
}

#[test]
fn skipped_keys_also_bound_repeated_snapshots() {
    let cx = Context::new(32 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(None)).unwrap();
    let script = format!("
        var o = {{}}, many = [];
        for (var i = 0; i < 32; i++) o[i] = undefined;
        for (var j = 0; j < {}; j++) many.push(o);
        many
    ", MAX_VALUE_NODES * 2 / 32);
    assert!(inspect(&page, &script).is_ok());
    assert_eq!(inspect(&page, "many.push(o); many"), Err(Unsupported));
}
