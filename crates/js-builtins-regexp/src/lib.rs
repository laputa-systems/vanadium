//! Intrinsic tables for regexp.

use js_runtime::*;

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
    unsupported_method("exec", 1, "RegExp.prototype.exec"),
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
    unsupported_method("test", 1, "RegExp.prototype.test"),
    unsupported_method("", 1, "RegExp.prototype.Symbol.match").symbol(Symbol::Match),
    unsupported_method("", 1, "RegExp.prototype.Symbol.matchAll").symbol(Symbol::MatchAll),
    unsupported_method("", 2, "RegExp.prototype.Symbol.replace").symbol(Symbol::Replace),
    unsupported_method("", 1, "RegExp.prototype.Symbol.search").symbol(Symbol::Search),
    unsupported_method("", 2, "RegExp.prototype.Symbol.split").symbol(Symbol::Split),
];

pub const REG_EXP: Constructor = constructor("RegExp", 2, |cx, _| Err(cx.unsupported("RegExp")),
    REG_EXP_STATICS, REG_EXP_PROTOTYPE);
