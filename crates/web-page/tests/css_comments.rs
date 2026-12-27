//! CSS comments in the stylesheet cascade and live selector APIs.

use js_engine::{Buf, Context};
use web_css::{SelectorError, SelectorQuery};
use web_page::{Answer, Destination, Error, FormResponse, Host, Page, Resource, Viewport};

struct Local;

impl Host for Local {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: Destination) -> Result<Resource<Self::Bytes>, Error> {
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

fn check(page: &Page<'_>, script: &str) {
    let mut source = Buf::new();
    for unit in script.encode_utf16() { source.push(unit); }
    assert_eq!(page.evaluate(source.as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

#[test]
fn a_comment_is_neither_a_descendant_space_nor_part_of_a_token() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body><p class=box id=probe x=A><span class=box id=kid></span></p><p id=other></p>";
    let page = Page::load(&cx, "/", html, &mut Local).unwrap();
    check(&page, "let rows; let p = document.getElementById('probe'); let kid = p.firstElementChild; !!kid");
    for (selector, ids) in [
        ("./**/box", &["probe", "kid"][..]), (":/**/is(.box)", &["probe", "kid"]),
        ("[x/**/~=a]", &[]), ("[x=a/**/i]", &["probe"]),
        ("p/**/ .box", &["kid"]), ("p /**/.box", &["kid"]),
        ("p/**//**/.box", &["probe"]), ("p/**/.box", &["probe"]),
        ("p >/**/ span", &["kid"]), ("p:/**/first-child", &["probe"]),
        ("p/*c*/#probe", &["probe"]), (":is(p/**/box, p/**/.box)", &["probe"]),
        (":nth-child(n/**/+1)", &["probe", "kid", "other"]),
        (":nth-child(+/**/n)", &["probe", "kid", "other"]),
    ] {
        let mut script = format!("rows = document.body.querySelectorAll('{selector}'); rows.length === {}", ids.len());
        for (i, id) in ids.iter().enumerate() {
            script.push_str(&format!(" && rows[{i}].id === '{id}'"));
        }
        check(&page, &script);
    }
    check(&page, "kid.closest('p/**/.box') === p && p.matches('p/**/.box') && \
        document.querySelector('p/**/ .box') === kid && !kid.matches('p/**/.box')");
    for selector in [
        ". /**/box", "#/**/probe", ":is/**/(.box)", "p/**/box", "[x~/**/=a]", "[x|/**/=a]",
        "[x^/**/=a]", "[x$/**/=a]", "[x*/**/=a]", ":nth-child(2/**/n)", ":nth-child(+/**/1)",
    ] {
        check(&page, &format!("try {{ document.body.querySelectorAll('{selector}'); false }} \
            catch (e) {{ e instanceof DOMException && e.name === 'SyntaxError' }}"));
    }
}

#[test]
fn invalid_selector_lists_are_dropped_without_disturbing_valid_rule_order() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<style>
        body,p {margin:0}
        p/**/.box {background:red}
        p/**/ .box {background:blue}
        p, [x~/**/=a] {background:green!important}
        p/**/box {background:blue}
        @supports/**/not/**/(color:r/**/ed) {
            p/**/[title='x\'/* literal */'] {background/**/:/**/blue/**/!/**/important}
        }
        </style><body><p title="x'/* literal */" class=box style="height/**/:/**/4px"></p>"#;
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let view = Viewport { width: 4, height: 4, scale: 1 };
    let pixels = page.render(view).unwrap();
    assert_eq!(pixels.as_slice().len(), 64);
    assert!(pixels.as_slice().chunks_exact(4).all(|pixel| pixel == [0, 0, 255, 255]));
    check(&page, "document.querySelector('p').removeAttribute('title'); true");
    let pixels = page.render(view).unwrap();
    assert_eq!(pixels.as_slice().len(), 64);
    assert!(pixels.as_slice().chunks_exact(4).all(|pixel| pixel == [255, 0, 0, 255]));
}

#[test]
fn comments_spend_the_original_byte_budget_and_cannot_mask_unsupported_escapes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_html::parse(&cx, b"<p class=box>").unwrap();
    let index = tree.index().borrow().unwrap();
    let mut source = format!("p{}.box", "/**/".repeat(SelectorQuery::MAX_BYTES / 4 - 2));
    source.push_str("   ");
    assert_eq!(source.len(), SelectorQuery::MAX_BYTES);
    assert!(SelectorQuery::parse(&index, 0, &source).is_ok());
    source.push(' ');
    assert!(matches!(SelectorQuery::parse(&index, 0, &source), Err(SelectorError::Failed(web_dom::Error::Limit))));
    for selector in [r"p/**/.\62 ox", r"p\/*foo*/.box", "p\0.box"] {
        assert!(matches!(SelectorQuery::parse(&index, 0, selector),
            Err(SelectorError::Failed(web_dom::Error::Unsupported(_)))), "{selector}");
    }
}
