use crate::scripts::Scripts;
use crate::{Error, TextResponse};
use js_engine::Context;

#[test]
fn parser_loads_and_asynchronous_receipts_use_one_budget() {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_dom::Tree::new(&cx).unwrap();
    let window = Scripts::new(&cx, &tree).unwrap();
    let send = "var x = new XMLHttpRequest(); x.open('GET', '/'); x.send()";
    window.execute(&cx, send, None).unwrap();
    let queue = window.requests();
    queue.charge_load(2, 4).unwrap();
    let complete = |serial, text| {
        queue.complete(&cx, window.realm(), serial, Ok(TextResponse { status: 200, text }))
    };
    let first = queue.take(&cx).unwrap().unwrap();
    complete(first.serial, "雪").unwrap();
    window.execute(&cx, send, None).unwrap();
    let second = queue.take(&cx).unwrap().unwrap();
    assert_eq!(complete(second.serial, "xx"), Err(Error::Limit));
    complete(second.serial, "x").unwrap();
    window.execute(&cx, send, None).unwrap();
    assert_eq!(queue.take(&cx), Ok(None));
}
