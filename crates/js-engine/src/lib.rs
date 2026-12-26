//! Create a realm, evaluate UTF-16 sources, and drain its jobs explicitly.
//!
//! ```
//! use js_engine::{Context, Goal, evaluate, initialize};
//! let cx = Context::new(4 << 20, false)?;
//! initialize(&cx)?;
//! let result = evaluate(&cx, &[49, 43, 50], Goal::Script)?;
//! assert_eq!(result.as_number(), Some(3.));
//! cx.run_jobs()?;
//! # Ok::<(), js_engine::Throw>(())
//! ```
//!
//! A native object can belong to a separate realm and keep traced children.
//!
//! ```
//! use js_engine::{Context, Intrinsic, List, Object, Value, cell, initialize};
//! cell! { struct Element: Object { children: List, text: Value } }
//! let cx = Context::new(8 << 20, true)?;
//! let page = cx.new_realm()?;
//! cx.in_realm(page, || {
//!     initialize(&cx)?;
//!     let base = cx.object_base(cx.intrinsic(Intrinsic::ObjectPrototype), None)?;
//!     let node = Element::new(base, cx.list(), cx.string("page")?);
//!     let root = cx.heap().try_alloc(node)?;
//!     cx.define(cx.global(), cx.key("document")?, root.into())?;
//!     cx.heap().collect();
//!     let value = cx.get(cx.global(), cx.key("document")?)?;
//!     assert!(value.downcast::<Element>().is_some());
//!     Ok(())
//! })?;
//! # Ok::<(), js_engine::Throw>(())
//! ```

mod builtins;

#[doc(inline)]
pub use js_parser::Goal;
#[doc(inline)]
pub use js_runtime::{
    Args, Array, ArrayBuffer, Attributes, BigInt, BoundFunction, Buf, Builtin, Bytes, Compilation,
    Constructor, Context, DataView, Date, Derived, Descriptor, ElementType, Entry, EntryKey, EntryValue,
    Field, Flat, Function, FunctionDetails, Gc, Generator, Heap, Hint, Hooks, Host, Intrinsic, IteratorRecord,
    JsError, JsResult, JsString, JsSymbol, Key, Lease, Limit, List, MAX_STRING_LENGTH, Map, ModuleNamespace,
    ModuleRequest, Object, ObjectKind, Plain, PrimitiveWrapper, Promise, Proxy, Realm, RegExp, Rejection,
    Registers, Set, Shared, Slots, Stop, Symbol, TerminationFlag, Throw, Trace, Tracer, TypedArray, Value,
    Weak, WeakTable, ZoneInterval, accessor, alias, cell, constant, constructor, getter, method, unsupported_method,
};

fn print(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let text = cx.to_string(args.get(0))?;
    cx.with_str(text, |s| cx.host().console(cx, s))??;
    Ok(Value::undefined())
}

/// Install the standard globals and the shell's `print` function.
///
/// # Errors
/// Returns the first abrupt completion during setup.
pub fn initialize(cx: &Context) -> JsResult<()> {
    initialize_standard(cx)?;
    cx.install(cx.global(), &[method("print", 1, print)])
}

/// Populate a fresh realm with ECMAScript globals and interpreter hooks.
/// Set the realm's global `this` before calling this function.
///
/// # Errors
/// Returns the first abrupt completion during setup.
pub fn initialize_standard(cx: &Context) -> JsResult<()> {
    builtins::initialize(cx)?;
    cx.set_hooks(js_interpreter::hooks(|cx, args| {
        js_interpreter::compile_function(cx, args, |source| parse(cx, source, Goal::Script))
    }));
    for (name, value) in [("undefined", Value::undefined()), ("NaN", Value::number(f64::NAN)), ("Infinity", Value::number(f64::INFINITY))] {
        cx.define_property(cx.global(), cx.key(name)?, Descriptor::data(value, Attributes::CONSTANT))?;
    }
    cx.define_property(cx.global(), cx.key("globalThis")?, Descriptor::data(cx.global_this(), Attributes::METHOD))?;
    Ok(())
}

/// An abrupt completion tagged with the stage at which it occurred.
#[derive(Debug)]
pub enum EvaluationError { Parse(Throw), Runtime(Throw) }

impl std::fmt::Display for EvaluationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "parse: {error}"),
            Self::Runtime(error) => write!(f, "runtime: {error}"),
        }
    }
}

impl std::error::Error for EvaluationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self { Self::Parse(error) | Self::Runtime(error) => Some(error) }
    }
}

impl From<EvaluationError> for Throw {
    fn from(value: EvaluationError) -> Self {
        match value { EvaluationError::Parse(error) | EvaluationError::Runtime(error) => error }
    }
}

fn parse(cx: &Context, source: &[u16], goal: Goal) -> JsResult<js_parser::Program> {
    use js_parser::ErrorKind;
    cx.poll()?;
    let parsed = js_parser::parse(source, goal, 48,
        |pattern, flags| js_regexp::Regex::compile(pattern, flags, 32, || cx.poll()).map(|_| ()).map_err(|e| match e {
            js_regexp::Error::Syntax { reason, .. } => ErrorKind::Syntax(reason.as_str()),
            js_regexp::Error::Unsupported(feature) => ErrorKind::Unsupported(feature.as_str()),
            js_regexp::Error::Limit(_) => ErrorKind::Limit,
            js_regexp::Error::Stop(_) => ErrorKind::Stopped,
        }),
        || cx.poll().map_err(|_| ErrorKind::Stopped));
    parsed.map_err(|error| match error.kind {
        ErrorKind::Unsupported(name) => cx.unsupported(name),
        ErrorKind::Syntax(message) => cx.syntax_error(message),
        ErrorKind::Limit => cx.range_error("Maximum call stack size exceeded"),
        ErrorKind::Stopped => cx.poll().expect_err("both parser callbacks stop only on a pending stop"),
    })
}

/// Run one source in the current realm. The host controls the next job checkpoint.
/// A script returns its completion value, or undefined for an empty result.
/// For example, `4; var x = 3` returns 4 and `var x = 3` returns undefined.
///
/// # Errors
/// Preserves the phase of an exception or uncatchable stop. At the outermost
/// boundary check [`Context::take_stop`] before describing any exception.
pub fn evaluate(cx: &Context, source: &[u16], goal: Goal) -> Result<Value, EvaluationError> {
    let program = parse(cx, source, goal).map_err(EvaluationError::Parse)?;
    let run = || {
        cx.poll()?;
        let source = cx.utf16(source)?;
        let value = if goal == Goal::Module {
            js_interpreter::evaluate_module(cx, &program, source)?
        } else {
            js_interpreter::evaluate(cx, &program, source)?
        };
        cx.poll()?;
        Ok(value)
    };
    run().map_err(EvaluationError::Runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(cx: &Context, text: &str) -> JsResult<Value> {
        let mut source = Buf::new();
        for c in text.encode_utf16() { source.push(c); }
        evaluate(cx, source.as_slice(), Goal::Script).map_err(Throw::from)
    }

    #[test]
    fn host_clock_policy_and_jobs_are_explicit() -> JsResult<()> {
        struct Page;
        impl Host for Page {
            fn now(&self, _: &Context) -> JsResult<i128> { Ok(123_456_789) }
            fn may_compile_strings(&self, _: &Context, _: Compilation, _: Value) -> JsResult<bool> { Ok(false) }
            fn job_queued(&self, cx: &Context) { cx.set_state(Value::number(1.)); }
        }
        let cx = Context::with_host(4 << 20, true, &Page)?;
        initialize(&cx)?;
        assert_eq!(script(&cx, "Date.now()")?.as_number(), Some(123.));
        assert_eq!(script(&cx, "eval(42)")?.as_number(), Some(42.));
        assert_eq!(script(&cx, "try { eval('0') } catch (e) { e instanceof EvalError }")?.as_bool(), Some(true));
        cx.enqueue_job(|cx, _| { cx.set_state(Value::number(2.)); Ok(Value::undefined()) }, &[])?;
        assert_eq!(cx.state().as_number(), Some(1.));
        cx.run_jobs()?;
        assert_eq!(cx.state().as_number(), Some(2.));
        assert!(cx.host().random_seed(&cx).unwrap_err().exception().is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("host random seed")));
        Ok(())
    }

    #[test]
    fn distinguish_parse_failures_runtime_exceptions_and_stops() -> JsResult<()> {
        let cx = Context::new(4 << 20, false)?;
        initialize(&cx)?;
        let run = |text: &str| {
            let mut source = Buf::new();
            for c in text.encode_utf16() { source.push(c); }
            evaluate(&cx, source.as_slice(), Goal::Script)
        };
        assert!(matches!(run("var ;"), Err(EvaluationError::Parse(_))));
        assert!(matches!(run("throw 'bad'"), Err(EvaluationError::Runtime(_))));
        cx.set_hooks(Hooks { eval: |cx, _| Err(cx.unsupported("evaluation disabled")), ..cx.hooks() });
        let failure = run("try { eval('') } catch (e) {}").unwrap_err();
        assert!(Throw::from(failure).exception().is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("evaluation disabled")));
        assert_eq!(run("1 + 1")?.as_number(), Some(2.));
        Ok(())
    }

    #[test]
    fn console_calls_and_exceptions_share_one_realm() -> JsResult<()> {
        struct Recorder;
        impl Host for Recorder {
            fn console(&self, cx: &Context, units: &[u16]) -> JsResult<()> {
                cx.set_state(cx.utf16(units)?);
                Ok(())
            }
        }
        let cx = Context::with_host(4 << 20, true, &Recorder)?;
        initialize(&cx)?;
        script(&cx, "print(1 + 2)")?;
        assert!(cx.strict_equals(cx.state(), cx.string("3")?));
        script(&cx, "function add(a, b) { return a + b; }")?;
        assert_eq!(script(&cx, "add(4, 5)")?.as_number(), Some(9.));
        let error = script(&cx, "function fail() { throw 'boom'; } fail()").unwrap_err();
        assert!(cx.strict_equals(error.exception()?, cx.string("boom")?));
        script(&cx, "try { fail() } catch (e) { print(e) }")?;
        assert!(cx.strict_equals(cx.state(), cx.string("boom")?));
        assert_eq!(cx.heap().registers().top(), 0);
        Ok(())
    }

    #[test]
    fn array_species_skips_only_the_other_realms_intrinsic() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        let foreign = cx.in_realm(cx.new_realm()?, || {
            initialize(&cx)?;
            Ok(cx.global())
        })?;
        cx.define(cx.global(), cx.key("other")?, foreign)?;
        for source in [
            "var original = other.Array, src = [1], log = ''; \
             Object.defineProperty(src, 'constructor', { get() { log += 'C'; return original } }); \
             Object.defineProperty(original, Symbol.species, { get() { throw 42 } }); \
             Object.defineProperty(Array, Symbol.species, { get() { log += 'S'; return Array } }); \
             var result = src.map(x => { log += 'M'; return x }); \
             log === 'CM' && Object.getPrototypeOf(result) === Array.prototype",
            "log = ''; [1].map(x => { log += 'M'; return x }); log === 'SM'",
            "other.Array = other.Object; log = ''; var result = src.slice(); \
             log === 'C' && Object.getPrototypeOf(result) === Array.prototype",
            "function Custom(n) { log += 'N' + n } \
             Object.defineProperty(other.Object, Symbol.species, { get() { log += 'S'; return Custom } }); \
             var a = [1]; Object.defineProperty(a, 'constructor', { get() { log += 'C'; return other.Object } }); \
             log = ''; var result = a.map(x => { log += 'M'; return x }); \
             log === 'CSN1M' && Object.getPrototypeOf(result) === Custom.prototype",
            "log = ''; var result = original.prototype.concat.call([1]); \
             log === '' && Object.getPrototypeOf(result) === original.prototype",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn spread_observes_iterator_effects_and_holes() -> JsResult<()> {
        let cx = Context::new(4 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "var a = [,...[,2],,3]; a.length === 5 && !(0 in a) && (1 in a) && !(3 in a)",
            "function args(a,b,c) { return this.x + a + b + c } ({x: 4, args}).args(1,...[2],3) === 10",
            "var i = [1].values(); i.next().value === 1 && i.next().done && [...i].length === 0",
            "var it = { [Symbol.iterator]() { return this }, next() { throw 8 } }; \
             try { [...it] } catch (e) { e === 8 }",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }


    #[test]
    fn global_declarations_are_checked_before_creating_bindings() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        script(&cx, "var taken; let lexical; globalThis.existing = 1;")?;
        script(&cx, "var existing;")?;
        for source in [
            "let undefined;",
            "var a; let taken;",
            "let b; var lexical;",
            "let c; function lexical() {}",
            "let existing;",
        ] {
            let error = script(&cx, source).unwrap_err().exception()?;
            assert!(cx.get(error, cx.key("constructor")?)?.same_bits(cx.intrinsic(Intrinsic::SyntaxError)), "{source}");
        }
        assert_eq!(script(&cx, "let a, b, c; !('a' in globalThis)")?.as_bool(), Some(true));
        assert_eq!(script(&cx, "delete existing")?.as_bool(), Some(true));
        script(&cx, "let existing;")?;
        let error = script(&cx, "let untouched; function undefined() {}").unwrap_err().exception()?;
        assert!(cx.get(error, cx.key("constructor")?)?.same_bits(cx.intrinsic(Intrinsic::TypeError)));
        script(&cx, "let untouched; globalThis.configurable = 3; let configurable = 4")?;
        assert_eq!(script(&cx, "configurable + globalThis.configurable")?.as_number(), Some(7.));
        Ok(())
    }

    #[test]
    fn switch_declarations_span_clauses_and_expire_on_break() -> JsResult<()> {
        let cx = Context::new(8 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "switch (0) { default: const hidden = 1; } typeof hidden === 'undefined'",
            "let x = 1, select, before; switch ((before = () => x, 1)) { \
             case (select = () => x, 1): let x = 2; { let inner = 3; break } } \
             x === 1 && before() === 1 && select() === 2 && typeof inner === 'undefined'",
            "try { switch (1) { case typeof x: break; default: let x } } catch (e) { e instanceof ReferenceError }",
            "'use strict'; var result; switch (2) { case value(): result = value(); break; \
             default: function value() { return 2 } } result === 2 && typeof value === 'undefined'",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn loop_heads_have_distinct_uninitialized_environments() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        for source in [
            "let k = 1; try { for (let k in { k }) {} } catch (e) { e instanceof ReferenceError }",
            "var probe; for (const k in { p: probe = () => typeof k }) {} \
             try { probe() } catch (e) { e instanceof ReferenceError }",
            "try { for (let k = k; false;) {} } catch (e) { e instanceof ReferenceError }",
            "var read; for (let k = 1, p = read = () => k; k === 1;) { k = 2 } read() === 1 && k === 1",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn property_references_convert_the_key_at_each_access() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        for source in [
            "var log = '', obj = {}, key = { toString() { log += 'K'; return 'x' } }; \
             (log += 'B', obj)[(log += 'P', key)] = (log += 'V', 4); log === 'BPVK' && obj.x === 4",
            "function f() { 'use strict'; var n = 0, obj = { x: 7 }, \
             key = { toString() { return ++n === 1 ? 'x' : 'y' } }; \
             obj[key] += 2; return n === 2 && obj.x === 7 && obj.y === 9 } f()",
            "var n = 0, obj = { x: 1 }, key = { toString() { n++; return 'x' } }; \
             obj[key] ||= 42; var old = obj[key]++; n === 3 && old === 1 && obj.x === 2",
            "function f() { var n = 0, key = { toString() { throw 42 } }; \
             try { null[key] = ++n } catch (e) { return e instanceof TypeError && n === 1 } } f()",
            "function f() { 'use strict'; var key = { toString() { throw 42 } }; \
             try { undefined[key] = (() => { throw 7 })() } catch (e) { return e === 7 } } f()",
            "function f() { var obj = { x: 3 }, n = 0, key = { toString() { if (++n === 2) throw 9; return 'x' } }; \
             try { obj[key] *= 3 } catch (e) { return e === 9 && obj.x === 3 } } f()",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn property_names_use_the_evaluated_key_for_anonymous_definitions() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        for source in [
            "var obj = {}; obj.a = function() {}; obj.a.name === ''",
            "var n = 0, key = { toString() { n++; return 'a' } }; \
             var obj = { [key]: (function() {}), b: function named() {}, c: (0, function() {}), 7: () => 3 }; \
             n === 1 && obj.a.name === 'a' && obj.b.name === 'named' && obj.c.name === '' && obj[7].name === '7'",
            "var sym = Symbol(''), other = Symbol(), obj = { get [sym]() {}, set [other](v) {}, [Symbol.iterator]() {} }; \
             Object.getOwnPropertyDescriptor(obj, sym).get.name === 'get []' && \
             Object.getOwnPropertyDescriptor(obj, other).set.name === 'set ' && obj[Symbol.iterator].name === '[Symbol.iterator]'",
            "var obj = { ['\\ud800']: () => 1 }; var d = Object.getOwnPropertyDescriptor(obj['\\ud800'], 'name'); \
             d.value === '\\ud800' && !d.enumerable && !d.writable && d.configurable",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn property_ownership_operations_differ_in_conversion_order() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        let result = script(&cx, "var key = { toString() { throw 3 } }, first, second; \
            try { Object.hasOwn(null, key) } catch (e) { first = e instanceof TypeError } \
            try { Object.prototype.hasOwnProperty.call(null, key) } catch (e) { second = e === 3 } first && second")?;
        assert_eq!(result.as_bool(), Some(true));
        Ok(())
    }

    #[test]
    fn mapped_arguments_follow_only_supplied_last_parameters() -> JsResult<()> {
        let cx = Context::new(8 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "function expose(x) { return [arguments, () => x, y => x = y] } \
             var parts = expose(1, 2), args = parts[0]; parts[2](7); \
             var v = Object.getOwnPropertyDescriptor(args, '0').value; args[0] = 9; \
             parts[1]() === 9 && v === 7 && args[1] === 2",
            "function dup(x, x) { x = 4; arguments[0] = 3; return x === 4 && arguments[1] === 4 } dup(1, 2)",
            "function absent(x, x) { x = 4; return arguments[0] === 1 && !(1 in arguments) } absent(1)",
            "function child(x) { var o = Object.create(arguments); o[0] = 2; x = 3; \
             return o[0] === 2 && arguments[0] === 3 } child(1)",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn only_successful_redefinitions_sever_argument_aliases() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        for source in [
            "function f(a) { delete arguments[0]; arguments[0] = 2; return a === 1 } f(1)",
            "function f(a) { a = 4; Object.defineProperty(arguments, '0', { writable: false }); \
             a = 5; return arguments[0] === 4 } f(1)",
            "function f(a) { Object.defineProperty(arguments, '0', { value: 2, writable: false }); \
             var seen = a; a = 3; return seen === 2 && arguments[0] === 2 } f(1)",
            "function f(a) { Object.defineProperty(arguments, '0', { get() { return 8 } }); \
             a = 3; return arguments[0] === 8 } f(1)",
            "function f(a) { Object.defineProperty(arguments, '0', { configurable: false }); \
             if (delete arguments[0]) return false; \
             try { Object.defineProperty(arguments, '0', { value: 99, configurable: true, writable: false }); } \
             catch (e) { if (!(e instanceof TypeError) || a !== 1) return false; \
             a = 2; return arguments[0] === 2 } } f(1)",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn arguments_brand_descriptors_and_binding_visibility() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        for source in [
            "function f(x) { var a = arguments; var d = Object.getOwnPropertyDescriptor(a, 'callee'); \
             return d.value === f && !d.enumerable && d.configurable && d.writable && \
             a[Symbol.iterator] === Array.prototype.values && Object.prototype.toString.call(a) === '[object Arguments]' } f(1)",
            "function f(x) { 'use strict'; x = 9; var d = Object.getOwnPropertyDescriptor(arguments, 'callee'); \
             return d.get === d.set && !d.configurable && !d.enumerable && arguments[0] === 1 } f(1)",
            "function f(x = 2, ...tail) { x = 3; try { arguments.callee } catch (e) { \
             return e instanceof TypeError && arguments[0] === 1 && arguments.length === 2 } } f(1, 2)",
            "function f(x = () => arguments) { var arguments; var original = arguments; arguments = 3; \
             return x() === original && original.length === 0 } f()",
            "function f(x = arguments) { let arguments; return x.length === 0 && arguments === undefined } f()",
            "function f(x, ...rest) { x = 42; return arguments[0] === 1 && rest[0] === arguments[1] } f(1, 2)",
            "function f(a) { var d = Object.getOwnPropertyDescriptor(arguments, 'length'); \
             var it = Object.getOwnPropertyDescriptor(arguments, Symbol.iterator); \
             return d.value === 1 && d.writable && !d.enumerable && d.configurable && \
             it.writable && !it.enumerable && it.configurable } f(1)",
            "function f() { let arguments = 3; return arguments === 3 } f()",
            "function f() { return !(delete arguments) } f()",
            "function f() { arguments = 42 } f(); typeof arguments === 'undefined'",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn returned_frames_switch_realms_and_clear_call_state() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        let collect = cx.native_function(|cx, _| {
            cx.heap().collect();
            Ok(Value::undefined())
        }, &[])?;
        cx.define(cx.global(), cx.key("collect")?, collect)?;
        let foreign = cx.in_realm(cx.new_realm()?, || {
            initialize(&cx)?;
            script(&cx, "var name = 'other'; function read(callback) { return callback() + name } \
                function fail() { throw new Error(name) } globalThis")
        })?;
        cx.define(cx.global(), cx.key("foreign")?, foreign)?;
        for source in [
            "var name = 'here'; function read() { collect(); return name } \
             read() === 'here' && foreign.read(read) === 'hereother' && read() === 'here'",
            "function item(n) { this.n = n } function plain(x) { collect(); return x } \
             var a = new item(1); plain(2) === 2 && new item(3).n === 3 && a.n === 1",
            "function capture(n) { return () => ++n } var one = capture(1), two = capture(9); \
             one() === 2 && plain() === undefined && two(7, 8) === 10 && one() === 3",
            "function recover() { try { read(); foreign.fail() } catch (e) { \
             return e instanceof foreign.Error && e.message === 'other' && read() === 'here' } } recover()",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
            assert_eq!(cx.heap().registers().top(), 0);
        }
        Ok(())
    }

    #[test]
    fn returned_frames_leave_recursive_calls_bounded() -> JsResult<()> {
        let cx = Context::new(32 << 20, false)?;
        initialize(&cx)?;
        let result = script(&cx, "function descend(n) { return n ? descend(n - 1) : 17 } \
            var value = descend(2000), bounded = false; \
            try { descend(1000000) } catch (e) { bounded = e instanceof RangeError } \
            value === 17 && bounded && descend(3) === 17")?;
        assert_eq!(result.as_bool(), Some(true));
        assert_eq!(cx.heap().registers().top(), 0);
        Ok(())
    }

    #[test]
    fn parameter_slots_preserve_shadowing_and_captures() -> JsResult<()> {
        let cx = Context::new(4 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "function duplicate(x, x) { return x } duplicate(1) === undefined && duplicate(1, 2) === 2",
            "function select(a,b) { return b } select(1, 2, 3) === 2 && select(1) === undefined",
            "function shared(a,b) { a.x = 4; a = {}; return b.x } var obj0 = {}; shared(obj0, obj0) === 4",
            "function reordered(a,b) { return select(b,a) } reordered('first', 'second') === 'first'",
            "function counted(a) { return arguments.length + arguments[1] } counted(0, 3) === 5",
            "function increment(n) { n++; return n } increment(3) === 4",
            "function capture(x) { return function() { return ++x } } var next = capture(1); next() === 2 && next() === 3",
            "function scope(x) { { let x = 2; if (x !== 2) throw 0 } return x } scope(1) === 1",
            "function type(x) { return typeof x } type('s') === 'string' && type() === 'undefined'",
            "function construct(x) { return x } var obj = {}; new construct(obj) === obj",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn global_reads_follow_descriptors_and_lexical_shadowing() -> JsResult<()> {
        let cx = Context::new(8 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "function probe() { return typeof item } probe() === 'undefined'",
            "globalThis.item = 1; function read() { return item } probe() === 'number' && read() === 1",
            "item = 2; globalThis.more = 3; read() === 2",
            "Object.defineProperty(globalThis, 'item', {get() { return ++more }, configurable: true}); read() === 4 && read() === 5",
            "delete globalThis.item; Object.prototype.item = 6; read() === 6",
            "globalThis.item = 7; read() === 7",
            "function shadow() { let item = 8; return function() { return item } } shadow()() === 8 && read() === 7",
            "var raised = false; try { read() } catch (e) { raised = e instanceof ReferenceError } let item = 9; raised && read() === 9",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn regexp_exec_updates_state_and_obeys_overrides() -> JsResult<()> {
        let cx = Context::new(4 << 20, true)?;
        initialize(&cx)?;
        for source in [
            "var p = /(?<a>x)|(?<a>y)/g; var m = p.exec(' zy '); m.index === 2 && m.groups.a === 'y' && m[1] === undefined",
            "p.lastIndex === 3 && !p.test(' zy ') && p.lastIndex === 0",
            "p.exec = function(text) { return text === '3' ? {} : null }; p.test(3) && !p.test(4)",
            "p.exec = function() { return 0 }; try { p.test('') } catch (e) { e instanceof TypeError }",
            "'abc'.slice(-2, -1) === 'b' && 'abc'.slice(2, 1) === ''",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        Ok(())
    }

    #[test]
    fn iterator_math_and_pause_have_standard_descriptors() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        let atomics = cx.intrinsic(Intrinsic::Atomics);
        assert!(atomics.same_bits(cx.get(cx.global(), cx.key("Atomics")?)?));
        assert!(!cx.is_callable(atomics) && !cx.is_constructor(atomics));
        for (id, key) in [
            (Intrinsic::Iterator, "zip"), (Intrinsic::Iterator, "zipKeyed"),
            (Intrinsic::IteratorPrototype, "join"), (Intrinsic::IteratorPrototype, "includes"),
            (Intrinsic::Math, "sumPrecise"), (Intrinsic::Atomics, "pause"),
        ] {
            let method = cx.get(cx.intrinsic(id), cx.key(key)?)?;
            assert!(cx.is_callable(method) && !cx.is_constructor(method), "{key}");
        }
        let descriptors = script(&cx, r#"
            function data(owner, key, value, writable) {
                var d = Object.getOwnPropertyDescriptor(owner, key);
                return d && d.value === value && d.writable === writable && !d.enumerable && d.configurable;
            }
            function method(owner, key, length) {
                var f = owner[key];
                return typeof f === "function" && data(owner, key, f, true) &&
                    data(f, "name", key, false) && data(f, "length", length, false);
            }
            method(Iterator, "zip", 1) && method(Iterator, "zipKeyed", 1) &&
            method(Iterator.prototype, "join", 1) && method(Iterator.prototype, "includes", 1) &&
            method(Math, "sumPrecise", 1) && method(Atomics, "pause", 0) &&
            data(globalThis, "Atomics", Atomics, true) &&
            data(Atomics, Symbol.toStringTag, "Atomics", false) &&
            Object.getPrototypeOf(Atomics) === Object.prototype &&
            typeof Atomics === "object" && typeof SharedArrayBuffer === "undefined" &&
            !("wait" in Atomics) && !("notify" in Atomics)
        "#)?;
        assert_eq!(descriptors.as_bool(), Some(true));
        Ok(())
    }

    #[test]
    fn missing_methods_can_falsely_satisfy_a_type_error_check() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        let receiver = cx.object()?;
        cx.define(cx.global(), cx.key("receiver")?, receiver)?;
        let check = "try { receiver.pending() } catch (e) { e instanceof TypeError }";
        assert_eq!(script(&cx, check)?.as_bool(), Some(true));
        const TABLE: &[Entry] = &[unsupported_method("pending", 1, "receiver.pending")];
        cx.defer(receiver, TABLE)?;
        assert!(script(&cx, check).unwrap_err().exception().is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("receiver.pending")));
        Ok(())
    }

    #[test]
    fn hidden_prototypes_and_module_hooks_are_installed() -> JsResult<()> {
        let cx = Context::new(8 << 20, false)?;
        initialize(&cx)?;
        cx.set_hooks(Hooks {
            resume: |_, args| Ok(args.callee()),
            import: |_, args| Ok(args.get(0)),
            evaluate_module: |_, args| Ok(args.get(0)),
            capture_stack: |_, args| Ok(args.get(0)),
            ..cx.hooks()
        });
        for source in [
            "var desc = Object.getOwnPropertyDescriptor; var d = desc(Iterator.prototype, 'constructor'); \
             d.configurable && !d.enumerable && d.get() === Iterator && d.set.length === 1",
            "var t = Object.getPrototypeOf(Uint8Array.prototype); var lengthDesc = desc(t, 'length'); \
             lengthDesc.configurable && !lengthDesc.enumerable && typeof lengthDesc.get === 'function'",
            "t.toString === Array.prototype.toString",
            "Temporal.Now[Symbol.toStringTag] === 'Temporal.Now' && Temporal.Now.plainDateISO.length === 0",
            "function rest() { return [...arguments] } rest(2, 3)[1] === 3",
            "function strict() { 'use strict'; return arguments.callee } try { strict() } catch(e) { e instanceof TypeError }",
            "Error.captureStackTrace(true)",
            "import('source') === 'source'",
        ] {
            assert_eq!(script(&cx, source)?.as_bool(), Some(true), "{source}");
        }
        let module = evaluate(&cx, &[49], Goal::Module)?;
        assert!(cx.strict_equals(module, cx.string("1")?));
        for (function, proto, next) in [
            (Intrinsic::GeneratorFunctionPrototype, Intrinsic::GeneratorPrototype, Intrinsic::GeneratorNext),
            (Intrinsic::AsyncGeneratorFunctionPrototype, Intrinsic::AsyncGeneratorPrototype, Intrinsic::AsyncGeneratorNext),
        ] {
            assert!(cx.get(cx.intrinsic(function), cx.key("prototype")?)?.same_bits(cx.intrinsic(proto)));
            let method = cx.get(cx.intrinsic(proto), cx.key("next")?)?;
            assert!(cx.call(method, cx.intrinsic(proto), &[])?.same_bits(cx.intrinsic(next)));
        }
        Ok(())
    }

    #[test]
    fn direct_calls_capture_environment_only_for_intrinsic_eval() -> JsResult<()> {
        let cx = Context::new(4 << 20, false)?;
        initialize(&cx)?;
        cx.set_hooks(Hooks {
            eval: |_, args| Ok(Value::bool(!args.captured(0).same_bits(Value::undefined()))),
            compile_function: |_, args| Ok(args.get(0)),
            ..cx.hooks()
        });
        for (source, expected) in [
            ("eval('')", true),
            ("(0, eval)('')", false),
            ("function local(eval) { return eval('') } local(function() { return false; })", false),
            ("Function(true)", true),
            ("function ret() { try { return 1; } finally { return 2; } } ret() === 2", true),
            ("var n = 0; for (;;) { try { if (!n) continue; break; } finally { n++; } } n === 2", true),
            ("try { try { throw 3; } finally { n++; } } catch (e) { n === e; }", true),
            ("var o = { x: true, getX() { return this.x } }; (o?.getX)?.()", true),
            ("delete o?.x && !('x' in o)", true),
            ("function literal() { return /foo/g; } literal() !== literal()", true),
        ] {
            let result = script(&cx, source)?;
            assert_eq!(result.as_bool(), Some(expected), "{source}");
        }
        Ok(())
    }
}
