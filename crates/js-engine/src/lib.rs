mod builtins;

#[doc(inline)]
pub use js_parser::Goal;
pub use js_runtime::*;

fn print(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let text = cx.to_string(args.get(0))?;
    cx.with_str(text, |s| cx.console(s))?;
    Ok(Value::undefined())
}

pub fn initialize(cx: &Context) -> JsResult<()> {
    builtins::initialize(cx)?;
    cx.set_hooks(js_interpreter::hooks());
    for (name, value) in [("undefined", Value::undefined()), ("NaN", Value::number(f64::NAN)), ("Infinity", Value::number(f64::INFINITY))] {
        cx.define_property(cx.global(), cx.key(name)?, Descriptor::data(value, Attributes::CONSTANT))?;
    }
    cx.define_property(cx.global(), cx.key("globalThis")?, Descriptor::data(cx.global_this(), Attributes::METHOD))?;
    cx.install(cx.global(), &[method("print", 1, print)])
}

pub fn evaluate(cx: &Context, source: &[u16], goal: Goal, phase: &mut &'static str) -> JsResult<Value> {
    use js_parser::ErrorKind;
    *phase = "parse";
    let parsed = js_parser::parse(source, goal, 48,
        |pattern, flags| js_regexp::Regex::compile(pattern, flags, 32, || cx.poll()).map(|_| ()).map_err(|e| match e {
            js_regexp::Error::Syntax { reason, .. } => ErrorKind::Syntax(reason.as_str()),
            js_regexp::Error::Unsupported(feature) => ErrorKind::Unsupported(feature.as_str()),
            js_regexp::Error::Limit(limit) => ErrorKind::Unsupported(limit.as_str()),
            js_regexp::Error::Stop(_) => ErrorKind::Stopped,
        }),
        || cx.poll().map_err(|_| ErrorKind::Stopped));
    cx.poll()?;
    let program = parsed.map_err(|error| match error.kind {
        ErrorKind::Unsupported(name) => cx.unsupported(name),
        ErrorKind::Syntax(message) => cx.syntax_error(message),
        ErrorKind::Limit => cx.range_error("Maximum call stack size exceeded"),
        ErrorKind::Stopped => cx.unsupported("parse interrupted"),
    })?;
    *phase = "runtime";
    if goal == Goal::Module { return Err(cx.unsupported("modules")); }
    js_interpreter::evaluate(cx, &program, cx.utf16(source)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(cx: &Context, text: &str) -> JsResult<Value> {
        let mut source = Buf::new();
        for c in text.encode_utf16() { source.push(c); }
        evaluate(cx, source.as_slice(), Goal::Script, &mut "parse")
    }

    #[test]
    fn console_calls_and_exceptions_share_one_realm() -> JsResult<()> {
        let cx = Context::new(4 << 20, true)?;
        initialize(&cx)?;
        cx.set_console(|cx, units| cx.set_state(cx.utf16(units).unwrap()));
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
