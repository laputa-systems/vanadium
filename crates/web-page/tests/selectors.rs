use js_engine::{Buf, Context, Stop};
use web_page::{Answer, Error, FormResponse, Host, Page, Resource};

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

fn check(page: &Page<'_>, script: &str) {
    assert_eq!(page.evaluate(source(script).as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

#[test]
fn partial_scope_and_tree_order_survive_collection() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = concat!(
        "<body><div id=panel>text<p id=first data-x='A,b'></p><!--gap--><script>",
        "let panel = document.querySelector('body > #panel'); let first = panel.querySelector('p');",
        "let partial = panel.querySelector('#later') === null && ",
        "panel.querySelector(':scope > script:last-child') === panel.lastElementChild;",
        "</script><p id=later></p></div><p id=outside></p>"
    );
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    cx.heap().collect();
    check(&page, "partial && document.querySelector(':scope') === document.documentElement && \
        document.querySelector('#later, #first') === first && first === document.getElementById('first')");
    check(&page, "panel.querySelector(':scope') === null && panel.querySelector('#outside') === null && \
        panel.querySelector('body p') === first && panel.querySelector(':scope > script:last-child') === null && \
        panel.querySelector(':scope > p:nth-child(3)') === document.getElementById('later')");
    check(&page, r#"first.matches(":scope:first-child[DATA-x='a,B' i], #absent") && !first.matches('p p') &&
        first.closest(':scope') === first && first.closest('body, #panel') === panel &&
        first.closest(':scope > div') === null && first.closest('#later') === null"#);
    check(&page, "first.className = 'chosen'; first.removeAttribute('data-x'); \
        !first.matches('[data-x]') && panel.querySelector('.chosen') === first");
    cx.heap().collect();
    check(&page, "document.querySelector({toString() { first.id = 'new'; return '#new' }}) === first && \
        document.querySelector('#first') === null && first.matches('#new.chosen')");
}

#[test]
fn parses_the_whole_list_and_checks_the_receiver_before_conversion() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "let hits = 0; let arg = {toString() { hits++; return 'body' }}; \
        try { document.querySelector.call(document.body, arg); false } catch (e) { e instanceof TypeError && hits === 0 }");
    check(&page, "try { document.body.closest(); false } catch (e) { e instanceof TypeError }");
    check(&page, "try { document.body.matches({toString() { throw 7 }}); false } catch (e) { e === 7 }");
    for script in [
        "document.querySelector('html,')",
        "document.body.querySelector('')",
        "document.body.matches('body, :hover')",
        "document.body.closest('body { color:red }')",
        "document.querySelector('p[title=\"broken]')",
    ] {
        assert!(page.evaluate(source(script).as_slice()).is_err(), "{script}");
        assert!(matches!(cx.take_stop(), Some(Stop::Unsupported(_))), "{script}");
        check(&page, "document.querySelector('body') === document.body");
    }
}

#[test]
fn one_budget_covers_all_candidates_and_list_members() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = format!("<div data-x='{}'></div>", "a".repeat(18_000)).repeat(2);
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let selector = format!("[data-x*='{}b']", "a".repeat(1023));
    check(&page, &format!(r#"!document.querySelector('div').matches("{selector}")"#));
    for query in [
        format!(r#"document.querySelector("{selector}")"#),
        format!(r#"document.querySelector('div').matches("{selector},{selector}")"#),
        format!("document.querySelector('{}html')", "body,".repeat(64)),
    ] {
        check(&page, &format!("try {{ {query}; false }} catch (e) {{ e instanceof RangeError }}"));
    }
    check(&page, "document.querySelector('div') === document.body.firstElementChild");
}

#[test]
fn query_and_render_agree_after_attribute_changes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let selector = ":scope > body/**/:last-child[data-theme='Blue,green' i], .absent";
    let html = format!("<style>body {{ margin:0; background:red }} {selector} {{ background:blue }}</style><body>");
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let view = web_page::Viewport { width: 4, height: 4, scale: 1 };
    for (script, matched, expected) in [
        ("document.body.setAttribute('data-theme', 'blue,GREEN')", "document.body", [0, 0, 255, 255]),
        ("document.body.removeAttribute('data-theme')", "null", [255, 0, 0, 255]),
    ] {
        check(&page, &format!(r#"{script}; document.querySelector("{selector}") === {matched}"#));
        cx.heap().collect();
        let frame = page.render(view).unwrap();
        assert_eq!(frame.as_slice().len(), 64);
        assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == expected));
    }
}
