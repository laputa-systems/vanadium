//! ScriptEvaluation through the public engine, including abrupt completion.

use js_engine::{Buf, Context, EvaluationError, Goal, JsResult, Stop, Value};

fn script(cx: &Context, source: &str) -> Result<Value, EvaluationError> {
    let mut units = Buf::new();
    for unit in source.encode_utf16() { units.push(unit); }
    js_engine::evaluate(cx, units.as_slice(), Goal::Script)
}

fn check(cx: &Context, cases: &[(&str, Value)]) -> JsResult<()> {
    for &(source, expected) in cases {
        let actual = script(cx, source)?;
        assert!(actual.same_bits(expected), "{source} gave {actual:?}, expected {expected:?}");
    }
    Ok(())
}

#[test]
fn statement_lists_distinguish_empty_from_undefined() -> JsResult<()> {
    let cx = Context::new(8 << 20, false)?;
    js_engine::initialize(&cx)?;
    check(&cx, &[
        ("", Value::undefined()),
        (";;;{}", Value::undefined()),
        ("function f(){return 1}", Value::undefined()),
        ("var x = 10", Value::undefined()),
        ("4; { var x=3; { let y=x; const z=5; } } debugger;", Value::number(4.)),
        ("x; function declared(){}; {}", Value::number(3.)),
        ("1; { 2; {3; var y = 5} }", Value::number(3.)),
        ("7; void 0; var x=2", Value::undefined()),
        ("1; if (false) 9", Value::undefined()),
        ("1; if (true) { let z=8 } else 9", Value::undefined()),
        ("1; if (false) 9; else { 4; var x = 8 }", Value::number(4.)),
        ("10; if (true) { if(false) 11; }", Value::undefined()),
        ("-0; ; var x=9", Value::number(-0.)),
        ("false; let lexical = 3", Value::bool(false)),
        ("null; const constant = 5", Value::null()),
        ("true; (function(){8;})();", Value::undefined()),
        ("var count = 0; ++count; var effects = count++;", Value::number(1.)),
        ("count", Value::number(2.)),
        ("(function(){try{return 4}finally{9}})()", Value::number(4.)),
        ("(function(){try{return 4}finally{return 9}})()", Value::number(9.)),
    ])
}

#[test]
fn loops_and_switch_carry_values_across_empty_and_abrupt_exits() -> JsResult<()> {
    let cx = Context::new(8 << 20, false)?;
    js_engine::initialize(&cx)?;
    check(&cx, &[
        ("3; while(false) 9", Value::undefined()),
        ("3; for(var i=0;i<0;i++) 8;", Value::undefined()),
        ("3; for(;false;){}", Value::undefined()),
        ("for(var i=0;i<3;i++) { i; var z = 8; }", Value::number(2.)),
        ("var i = 0; while(i++ < 2) { i; continue; }", Value::number(2.)),
        ("do { 42; var i=4; } while(false);", Value::number(42.)),
        ("while(true){5; { var x=2; break; }}", Value::number(5.)),
        ("while(true){5; if(true) break;}", Value::undefined()),
        ("3; for(var k in {}) 4;", Value::undefined()),
        ("for(var k in {a:2,b:3}) { 9; var v=k; }", Value::number(9.)),
        ("2; switch(5) { case 3: 6; }", Value::undefined()),
        ("switch(5){ case 5: 7; case 8: var x=42; break; default: 8; }", Value::number(7.)),
        ("for(var i=0;i<2;i++){switch(i){case 0: 9; default: continue;}}", Value::undefined()),
    ])
}

#[test]
fn handlers_replace_or_resume_the_pending_completion() -> JsResult<()> {
    let cx = Context::new(8 << 20, false)?;
    js_engine::initialize(&cx)?;
    check(&cx, &[
        ("1; try{}finally{9}", Value::undefined()),
        ("1; try{7;throw 2}catch(e){var x=e}", Value::undefined()),
        ("try{7;throw 2}catch{3}finally{8}", Value::number(3.)),
        ("try{7;var x=2}finally{try{8}finally{9}}", Value::number(7.)),
        ("while(true){try{7;break}finally{9}}", Value::number(7.)),
        ("while(true){try{7}finally{break}}", Value::undefined()),
        ("for(var i=0;i<2;++i){if(i){try{throw 1}catch(e){}finally{break}} 9;}", Value::undefined()),
        ("while(true){try{throw 8}finally{6;break}}", Value::number(6.)),
        ("for(var i=0;i<2;i++){try{i;continue}finally{42}}", Value::number(1.)),
        ("for(var i=0;i<2;i++){try{9}finally{i;continue}}", Value::number(1.)),
    ])?;
    let Err(EvaluationError::Runtime(thrown)) = script(&cx, "try {1;throw 2} finally {3}") else {
        panic!("expected throw through finally");
    };
    assert_eq!(thrown.exception()?.as_number(), Some(2.));
    Ok(())
}

#[test]
fn script_value_stays_rooted_and_stops_still_bypass_catch() -> JsResult<()> {
    let cx = Context::new(16 << 20, true)?;
    js_engine::initialize(&cx)?;
    let collect = cx.native_function(|cx, _| {
        cx.heap().collect();
        Ok(Value::undefined())
    }, &[])?;
    cx.define(cx.global(), cx.key("collect")?, collect)?;
    let result = script(&cx, "try { ({a:42}); var x=collect() } finally { ({a:3}); collect() }")?;
    assert_eq!(cx.get(result, cx.key("a")?)?.as_number(), Some(42.));
    let stop = cx.native_function(|cx, _| {
        cx.termination_flag().request();
        cx.poll()?;
        Ok(Value::undefined())
    }, &[])?;
    cx.define(cx.global(), cx.key("stopNow")?, stop)?;
    assert!(matches!(script(&cx, "try { 5; stopNow() } catch(e) { 6 } finally { 7 }"),
        Err(EvaluationError::Runtime(_))));
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert_eq!(cx.heap().registers().top(), 0);
    assert!(script(&cx, "var x=1")?.same_bits(Value::undefined()));
    Ok(())
}
