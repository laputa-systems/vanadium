//! Intrinsic tables for regexp.

use js_runtime::{
    Args, Constructor, Context, Entry, Gc, JsResult, Object, RegExp, Symbol, Value, accessor,
    constant, constructor, getter, method, unsupported_method,
};

const REG_EXP_STATICS: &[Entry] = &[
    accessor("input", Some(|cx, _| Err(cx.unsupported("RegExp.input"))), Some(|cx, _| Err(cx.unsupported("RegExp.input")))),
    accessor("$_", Some(|cx, _| Err(cx.unsupported("RegExp.$_"))), Some(|cx, _| Err(cx.unsupported("RegExp.$_")))),
    accessor("lastMatch", Some(|cx, _| Err(cx.unsupported("RegExp.lastMatch"))), Some(|cx, _| Err(cx.unsupported("RegExp.lastMatch")))),
    accessor("$&", Some(|cx, _| Err(cx.unsupported("RegExp.$&"))), Some(|cx, _| Err(cx.unsupported("RegExp.$&")))),
    accessor("lastParen", Some(|cx, _| Err(cx.unsupported("RegExp.lastParen"))), Some(|cx, _| Err(cx.unsupported("RegExp.lastParen")))),
    accessor("$+", Some(|cx, _| Err(cx.unsupported("RegExp.$+"))), Some(|cx, _| Err(cx.unsupported("RegExp.$+")))),
    accessor("leftContext", Some(|cx, _| Err(cx.unsupported("RegExp.leftContext"))), Some(|cx, _| Err(cx.unsupported("RegExp.leftContext")))),
    accessor("$`", Some(|cx, _| Err(cx.unsupported("RegExp.$`"))), Some(|cx, _| Err(cx.unsupported("RegExp.$`")))),
    accessor("rightContext", Some(|cx, _| Err(cx.unsupported("RegExp.rightContext"))), Some(|cx, _| Err(cx.unsupported("RegExp.rightContext")))),
    accessor("$'", Some(|cx, _| Err(cx.unsupported("RegExp.$'"))), Some(|cx, _| Err(cx.unsupported("RegExp.$'")))),
    accessor("$1", Some(|cx, _| Err(cx.unsupported("RegExp.$1"))), Some(|cx, _| Err(cx.unsupported("RegExp.$1")))),
    accessor("$2", Some(|cx, _| Err(cx.unsupported("RegExp.$2"))), Some(|cx, _| Err(cx.unsupported("RegExp.$2")))),
    accessor("$3", Some(|cx, _| Err(cx.unsupported("RegExp.$3"))), Some(|cx, _| Err(cx.unsupported("RegExp.$3")))),
    accessor("$4", Some(|cx, _| Err(cx.unsupported("RegExp.$4"))), Some(|cx, _| Err(cx.unsupported("RegExp.$4")))),
    accessor("$5", Some(|cx, _| Err(cx.unsupported("RegExp.$5"))), Some(|cx, _| Err(cx.unsupported("RegExp.$5")))),
    accessor("$6", Some(|cx, _| Err(cx.unsupported("RegExp.$6"))), Some(|cx, _| Err(cx.unsupported("RegExp.$6")))),
    accessor("$7", Some(|cx, _| Err(cx.unsupported("RegExp.$7"))), Some(|cx, _| Err(cx.unsupported("RegExp.$7")))),
    accessor("$8", Some(|cx, _| Err(cx.unsupported("RegExp.$8"))), Some(|cx, _| Err(cx.unsupported("RegExp.$8")))),
    accessor("$9", Some(|cx, _| Err(cx.unsupported("RegExp.$9"))), Some(|cx, _| Err(cx.unsupported("RegExp.$9")))),
    unsupported_method("escape", 1, "RegExp.escape"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const REG_EXP_PROTOTYPE: &[Entry] = &[
    method("exec", 1, exec),
    getter("dotAll", |cx, _| Err(cx.unsupported("RegExp.prototype.dotAll"))),
    getter("flags", |cx, _| Err(cx.unsupported("RegExp.prototype.flags"))),
    getter("global", |cx, _| Err(cx.unsupported("RegExp.prototype.global"))),
    getter("hasIndices", |cx, _| Err(cx.unsupported("RegExp.prototype.hasIndices"))),
    getter("ignoreCase", |cx, _| Err(cx.unsupported("RegExp.prototype.ignoreCase"))),
    getter("multiline", |cx, _| Err(cx.unsupported("RegExp.prototype.multiline"))),
    getter("source", |cx, _| Err(cx.unsupported("RegExp.prototype.source"))),
    getter("sticky", |cx, _| Err(cx.unsupported("RegExp.prototype.sticky"))),
    getter("unicode", |cx, _| Err(cx.unsupported("RegExp.prototype.unicode"))),
    getter("unicodeSets", |cx, _| Err(cx.unsupported("RegExp.prototype.unicodeSets"))),
    unsupported_method("compile", 2, "RegExp.prototype.compile"),
    unsupported_method("toString", 0, "RegExp.prototype.toString"),
    method("test", 1, test),
    unsupported_method("", 1, "RegExp.prototype.Symbol.match").symbol(Symbol::Match),
    unsupported_method("", 1, "RegExp.prototype.Symbol.matchAll").symbol(Symbol::MatchAll),
    unsupported_method("", 2, "RegExp.prototype.Symbol.replace").symbol(Symbol::Replace),
    unsupported_method("", 1, "RegExp.prototype.Symbol.search").symbol(Symbol::Search),
    unsupported_method("", 2, "RegExp.prototype.Symbol.split").symbol(Symbol::Split),
];

pub const REG_EXP: Constructor = constructor("RegExp", 2, |cx, _| Err(cx.unsupported("RegExp")),
    REG_EXP_STATICS, REG_EXP_PROTOTYPE);

fn test(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let receiver = args.this();
    if receiver.downcast::<Object>().is_none() {
        return Err(cx.incompatible("RegExp.prototype.test", receiver));
    }
    let input = cx.to_string(args.get(0))?;
    let exec = cx.get(receiver, cx.key("exec")?)?;
    let result = if cx.is_callable(exec) {
        cx.call(exec, receiver, &[input])?
    } else {
        let regexp = receiver.downcast::<RegExp>().and_then(Gc::borrow)
            .ok_or_else(|| cx.incompatible("RegExp.prototype.exec", receiver))?;
        builtin_exec(cx, receiver, &regexp, input)?
    };
    if result.same_bits(Value::null()) { return Ok(Value::bool(false)); }
    if result.downcast::<Object>().is_none() {
        return Err(cx.type_error("RegExp exec method returned something other than an Object or null"));
    }
    Ok(Value::bool(true))
}

fn exec(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let regexp = args.this().downcast::<RegExp>().and_then(Gc::borrow)
        .ok_or_else(|| cx.incompatible("RegExp.prototype.exec", args.this()))?;
    builtin_exec(cx, args.this(), &regexp, cx.to_string(args.get(0))?)
}

fn builtin_exec(cx: &Context, object: Value, regexp: &RegExp, input: Value) -> JsResult<Value> {
    use js_regexp::Error;
    let key = cx.key("lastIndex")?;
    let offset = cx.to_length(cx.get(object, key)?)?;
    let (advance, indices) = cx.with_str(regexp.flags.get(), |s| {
        (s.contains(&u16::from(b'g')) || s.contains(&u16::from(b'y')), s.contains(&u16::from(b'd')))
    })?;
    let start = if advance { offset } else { 0 };
    let compiled = regexp.compiled.get().get();
    let matched = cx.with_str(input, |s| {
        if start > s.len() { return Ok(None); }
        compiled.exec(s, start, || cx.poll())
    })?.map_err(|error| match error {
        Error::Syntax { reason, .. } => cx.syntax_error(reason.as_str()),
        Error::Unsupported(feature) => cx.unsupported(feature.as_str()),
        Error::Limit(limit) => cx.unsupported(limit.as_str()),
        Error::Stop(stop) => stop,
    })?;
    let Some(matched) = matched else {
        if advance { cx.set(object, key, Value::number(0.))?; }
        return Ok(Value::null());
    };
    let whole = matched.capture(0).expect("successful matches always contain capture zero");
    if advance { cx.set(object, key, Value::number(whole.end as f64))?; }
    if indices { return Err(cx.unsupported("RegExp indices")); }
    let result = cx.array()?;
    let captures = cx.list();
    for i in 0..=compiled.capture_count() {
        cx.poll()?;
        let capture = if let Some(range) = matched.capture(i) {
            cx.with_str(input, |s| cx.utf16(s.get(range).expect("capture lies in the matched input")))??
        } else { Value::undefined() };
        captures.push(cx.heap(), capture)?;
        cx.define(result, cx.key(&i.to_string())?, capture)?;
    }
    cx.define(result, cx.key("index")?, Value::number(whole.start as f64))?;
    cx.define(result, cx.key("input")?, input)?;
    let mut groups = Value::undefined();
    for (name, alternatives) in compiled.named_captures() {
        cx.poll()?;
        if groups.same_bits(Value::undefined()) { groups = cx.object_with_prototype(Value::null())?; }
        let mut value = Value::undefined();
        for &i in alternatives {
            cx.poll()?;
            if matched.capture(i).is_some() {
                value = captures.get(i).expect("named groups refer to numbered captures");
                break;
            }
        }
        cx.define(groups, cx.key(name)?, value)?;
    }
    cx.define(result, cx.key("groups")?, groups)?;
    Ok(result)
}

pub const ITERATOR: &[Entry] = &[
    unsupported_method("next", 0, "RegExp String Iterator.next"),
    constant(Symbol::ToStringTag, "RegExp String Iterator"),
];
