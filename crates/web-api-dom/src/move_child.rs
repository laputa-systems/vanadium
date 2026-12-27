//! Connected-node insertion for a completed HTML document.

use js_engine::{Args, Attributes, Builtin, Context, JsResult, Value};
use web_dom::{Data, Index, MoveError, Node};

use super::{exception, index, node, nodes};

pub(super) fn install(cx: &Context, prototype: Value, exception: Value) -> JsResult<()> {
    // Web IDL exceptions belong to the method's realm even on borrowed calls.
    for (name, length, callback) in [
        ("appendChild", 1, append as Builtin),
        ("insertBefore", 2, insert as Builtin),
    ] {
        let method = cx.native_function(callback, &[exception])?;
        cx.name_function(method, name, length)?;
        nodes::define(cx, prototype, name, method, Attributes::ORDINARY)?;
    }
    Ok(())
}

fn append(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, parent) = nodes::receiver(cx, args.this())?;
    let (_, child) = nodes::receiver(cx, args.get(0))?;
    move_child(cx, args, &index(document), &parent, &child, None)
}

fn insert(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, parent) = nodes::receiver(cx, args.this())?;
    if args.count() < 2 { return Err(cx.type_error("2 arguments required")); }
    let (_, child) = nodes::receiver(cx, args.get(0))?;
    let reference = if nodes::nullish(args.get(1)) { None } else { Some(nodes::receiver(cx, args.get(1))?.1) };
    move_child(cx, args, &index(document), &parent, &child, reference.as_deref())
}

fn move_child(cx: &Context, args: Args<'_>, index: &Index, parent: &Node, child: &Node, before: Option<&Node>)
    -> JsResult<Value> {
    let checked = |result| match result {
        Ok(()) => Ok(()),
        Err(MoveError::Hierarchy) => Err(cx.throw(exception::hierarchy(cx, args.captured(0))?)),
        Err(MoveError::NotFound) => Err(cx.throw(exception::not_found(cx, args.captured(0))?)),
        Err(MoveError::Foreign) => Err(cx.unsupported("cross-document adoption")),
        Err(MoveError::Incomplete) => Err(cx.unsupported("DOM move during parsing")),
        Err(MoveError::Stopped) => Err(cx.poll().expect_err("a stopped move leaves the execution stop pending")),
        Err(MoveError::Limit) => {
            cx.poll()?;
            Err(cx.range_error("DOM move limit"))
        }
    };
    checked(index.validate_move(cx, parent, child, before))?;
    check_html(cx, index, parent, child)?;
    checked(index.move_before(cx, parent, child, before))?;
    Ok(args.get(0))
}

fn active(node: &Node) -> bool {
    matches!(&*node.data(), Data::Element(e)
        if matches!(e.tag.as_str(), "style" | "script" | "link" | "meta" | "iframe"))
}

fn check_html(cx: &Context, index: &Index, parent: &Node, child: &Node) -> JsResult<()> {
    let source = child.parent().expect("only connected non-document nodes pass pre-insertion");
    if active(parent) || active(&node(index, source)) {
        return Err(cx.unsupported("active element contents"));
    }
    if let Data::Element(target) = &*parent.data() {
        if matches!(target.tag.as_str(), "br" | "hr" | "wbr" | "input" | "img" | "source" | "col") {
            return Err(cx.unsupported("void element contents"));
        }
        if target.tag != "html"
            && matches!(&*child.data(), Data::Element(e) if matches!(e.tag.as_str(), "head" | "body")) {
            return Err(cx.unsupported("document structure change"));
        }
    }
    // Disconnecting an ancestor also disconnects all of its active descendants.
    let start = index.position(child).expect("the validated subtree belongs to this index");
    for number in start..child.end() {
        cx.poll()?;
        if active(&node(index, number)) {
            return Err(cx.unsupported("active subtree move"));
        }
    }
    Ok(())
}
