//! The engine's shell. Its command line and reports are specified in docs/shell.md.

mod host;

use js_engine::{Context, EvaluationError, Gc, Goal, JsError, JsResult, Stop, Throw, Value};
use std::process::ExitCode;

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        std::process::abort();
    }));
    match std::thread::Builder::new().stack_size(32 << 20).spawn(run) {
        Ok(agent) => agent.join().unwrap_or(ExitCode::FAILURE),
        Err(error) => usage(&error.to_string()),
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("vsh: {message}");
    ExitCode::from(2)
}

fn run() -> ExitCode {
    let mut sources = Vec::new();
    let mut limit = 1024;
    let mut stress = false;
    for argument in std::env::args_os().skip(1) {
        let Some(argument) = argument.to_str() else { return usage("an argument is not UTF-8"); };
        match argument.split_once('=') {
            Some((flag @ ("--script" | "--strict" | "--module"), path)) if !path.is_empty() => {
                let goal = match flag {
                    "--strict" => Goal::Strict,
                    "--module" => Goal::Module,
                    _ => Goal::Script,
                };
                sources.push((goal, path.to_owned()));
            }
            Some(("--max-heap", size)) => {
                let Ok(size @ 1..) = size.parse::<u32>() else { return usage("invalid heap size"); };
                limit = size;
            }
            None if argument == "--gc-stress" => stress = true,
            None if argument == "--no-can-block" => {}
            _ => return usage(&format!("unknown argument {argument}")),
        }
    }
    let cx = match Context::with_host((limit as usize) << 20, stress, &host::Shell) {
        Ok(cx) => cx,
        Err(error) => {
            if error.exception().is_ok() { return ExitCode::FAILURE; }
            return stopped(Stop::Memory);
        }
    };
    if let Err(error) = host::initialize(&cx) { return report(&cx, "runtime", error); }
    for (goal, path) in sources {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => return usage(&format!("{path}: {error}")),
        };
        let source: Vec<_> = text.encode_utf16().collect();
        match js_engine::evaluate(&cx, &source, goal) {
            Err(EvaluationError::Parse(error)) => return report(&cx, "parse", error),
            Err(EvaluationError::Runtime(error)) => return report(&cx, "runtime", error),
            Ok(_) => {}
        }
        if let Err(error) = cx.run_jobs().and_then(|_| cx.poll()) {
            return report(&cx, "runtime", error);
        }
    }
    ExitCode::SUCCESS
}

fn stopped(reason: Stop) -> ExitCode {
    match reason {
        Stop::Memory => { eprintln!("vsh: out of memory"); ExitCode::from(4) }
        Stop::Unsupported(name) => { eprintln!("vsh: unsupported {name}"); ExitCode::from(3) }
        Stop::Terminated => { eprintln!("vsh: terminated"); ExitCode::FAILURE }
    }
}

fn describe(cx: &Context, value: Value) -> JsResult<(String, String)> {
    let text = |v| cx.with_str(cx.to_string(v)?, String::from_utf16_lossy);
    if let Some(error) = value.downcast::<JsError>().and_then(Gc::borrow) {
        return Ok((text(error.name.get())?, text(error.message.get())?));
    }
    let name = if value.downcast::<js_engine::Object>().is_some() {
        let constructor = cx.get(value, cx.key("constructor")?)?;
        text(cx.get(constructor, cx.key("name")?)?)?
    } else { cx.type_of(value).to_owned() };
    Ok((name, text(value)?))
}

fn report(cx: &Context, phase: &str, error: Throw) -> ExitCode {
    if let Some(stop) = cx.take_stop() { return stopped(stop); }
    let Ok(value) = error.exception() else { return stopped(Stop::Memory); };
    let (name, message) = match describe(cx, value) {
        Ok(description) => description,
        Err(error) => {
            if let Some(stop) = cx.take_stop() { return stopped(stop); }
            if error.exception().is_err() { return stopped(Stop::Memory); }
            ("Object".to_owned(), "<unprintable>".to_owned())
        }
    };
    eprintln!("vsh: uncaught {phase} {name}: {}", message.escape_debug());
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_frames_alternate_realms_without_native_recursion() {
        std::thread::Builder::new().stack_size(16 << 20).spawn(|| {
            let cx = Context::with_host(32 << 20, false, &host::Shell).unwrap();
            host::initialize(&cx).unwrap();
            let source = r#"
                function descend(n, obj) { return n ? descend(n - 1, obj) : obj }
                var token = {};
                if (descend(4096, token) !== token) throw 0;
                try { descend(Infinity, token); throw 0 } catch (e) { if (!(e instanceof RangeError)) throw e }
                const next = $262.createRealm();
                var value = 1;
                function read() { return value }
                next.evalScript("var value = 2; function read() { return value }");
                if (read() !== 1 || next.global.read() !== 2 || read() !== 1) throw 1;
                next.global.value = 3;
                if (next.global.read() !== 3 || read() !== 1) throw 2;
                next.evalScript("function other(n, f) { if (!n) throw this; return f(n-1, other) }");
                function first(n, f) { return f(n-1, first) }
                try { first(2001, next.global.other) }
                catch (error) { error === next.global && globalThis === this }
            "#;
            let units: Vec<_> = source.encode_utf16().collect();
            let result = js_engine::evaluate(&cx, &units, Goal::Script).unwrap();
            assert_eq!(result.as_bool(), Some(true));
            assert_eq!(cx.heap().registers().top(), 0);
        }).unwrap().join().unwrap();
    }

    #[test]
    fn compilation_policy_precedes_parsing_the_dynamic_body() {
        struct Deny;
        impl js_engine::Host for Deny {
            fn may_compile_strings(&self, _: &Context, kind: js_engine::Compilation, _: Value) -> JsResult<bool> {
                assert_eq!(kind, js_engine::Compilation::Function);
                Ok(false)
            }
        }
        std::thread::Builder::new().stack_size(16 << 20).spawn(|| {
            let cx = Context::with_host(8 << 20, false, &Deny).unwrap();
            host::initialize(&cx).unwrap();
            let source = "try { Function(')') } catch (e) { e instanceof EvalError }";
            let units: Vec<_> = source.encode_utf16().collect();
            let result = js_engine::evaluate(&cx, &units, Goal::Script).unwrap();
            assert_eq!(result.as_bool(), Some(true));
        }).unwrap().join().unwrap();
    }

    #[test]
    fn dynamic_functions_use_global_scope_and_respect_source_boundaries() {
        std::thread::Builder::new().stack_size(16 << 20).spawn(|| {
            let cx = Context::with_host(8 << 20, false, &host::Shell).unwrap();
            host::initialize(&cx).unwrap();
            for source in [
                "let x = 1; function f(x) { return Function('return x')() } f(2) === 1",
                "try { Function('a) {} function other(', '') } catch (e) { e instanceof SyntaxError }",
                "try { Function('} function other() {') } catch (e) { e instanceof SyntaxError }",
                "function defaults(x, y = x, ...rest) { return y + rest[0] } \
                 defaults(2, undefined, 5) === 7 && defaults.length === 1",
                "try { (function(a=b,b=3) {})() } catch (e) { e instanceof ReferenceError }",
                "var sparse = [1,,3].slice(-2); !(0 in sparse) && sparse[1] === 3",
            ] {
                let units: Vec<_> = source.encode_utf16().collect();
                let result = js_engine::evaluate(&cx, &units, Goal::Script).unwrap();
                assert_eq!(result.as_bool(), Some(true), "{source}");
            }
        }).unwrap().join().unwrap();
    }
}
