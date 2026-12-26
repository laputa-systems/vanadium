use js_engine::{Buf, Context, Value};
use web_page::{Answer, Error, FormResponse, Host, NavigatorIdentity, Page, Resource};

struct Inline;

impl Host for Inline {
    type Bytes = &'static [u8];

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

#[test]
fn page_returns_the_script_result_and_keeps_declarations_in_the_realm() {
    let cx = Context::new(16 << 20, false).unwrap();
    let id = NavigatorIdentity::new("Example", "Linux", &["en-US", "en"]).unwrap();
    let page = Page::load_with_identity(&cx, "/", b"<body>", &mut Inline, &[], id).unwrap();
    // Sequential evaluations in one realm, as observed in two Hydrogen profiles.
    let cases = [
        ("var a=42;", Value::undefined()),
        ("4; var b=3;", Value::number(4.)),
        ("var held=navigator, defaults=held.languages", Value::undefined()),
        ("held===navigator && defaults.length===2", Value::bool(true)),
        ("let c=23", Value::undefined()),
        ("10; if(false){5;}", Value::undefined()),
        ("a+b+c", Value::number(68.)),
    ];
    for (script, expected) in cases {
        let value = page.evaluate(source(script).as_slice()).unwrap();
        assert!(value.same_bits(expected), "{script} gave {value:?}, expected {expected:?}");
    }
}

#[test]
fn the_job_checkpoint_preserves_the_script_object_result() {
    let cx = Context::new(16 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    let script = source("({key: 17}); var pending = queueMicrotask(function(){ document.body.id='done'; })");
    let result = page.evaluate(script.as_slice()).unwrap();
    assert!(page.serialize().unwrap().contains("id=\"done\""));
    assert_eq!(cx.get(result, cx.key("key").unwrap()).unwrap().as_number(), Some(17.));
}
