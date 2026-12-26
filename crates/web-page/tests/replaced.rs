use js_engine::{Buf, Context, Stop};
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, Page, Request, Resource, Viewport};
use web_protocol::NodeKind;

struct NoEffects;

impl Host for NoEffects {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: Destination) -> Result<Resource<Self::Bytes>, Error> {
        panic!("unexpected fetch")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected navigation")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("unexpected output")
    }
}

fn units(text: &str) -> Buf<u16> {
    let mut result = Buf::new();
    for unit in text.encode_utf16() { result.push(unit); }
    result
}

fn find(page: &Page<'_>, selector: &str) -> u32 {
    page.query_selector(0, units(selector).as_slice()).unwrap().unwrap().get()
}

#[test]
fn live_elements_survive_collection_and_keep_fallback_text_in_its_parent_context() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = concat!(
        "<picture><source type=image/webp><img alt='a&amp;b'></picture>",
        "<canvas><b>A &amp; B</b><script>let seen = document.querySelector('picture img');",
        "seen.setAttribute('alt', 'changed<&');</script></canvas>",
        "<iframe><script>seen.id = 'ran'</script><img src=never>&amp;</iframe><p id=after>"
    );
    let page = Page::load(&cx, "/", html.as_bytes(), &mut NoEffects).unwrap();
    cx.heap().collect();
    let script = "seen === document.querySelector('img') && seen.id === '' && \
        seen.previousElementSibling.tagName === 'SOURCE' && seen.parentElement.tagName === 'PICTURE' && \
        document.querySelector('canvas b').textContent === 'A & B' && \
        document.querySelector('iframe').childElementCount === 0";
    assert_eq!(page.evaluate(units(script).as_slice()).unwrap().as_bool(), Some(true));
    let picture = find(&page, "picture");
    let img = find(&page, "img");
    let frame = find(&page, "iframe");
    let raw = "<script>seen.id = 'ran'</script><img src=never>&amp;";
    let nodes = page.snapshot().unwrap();
    let nodes = nodes.as_slice();
    assert_eq!(nodes[img as usize].parent, picture);
    assert_eq!(nodes[frame as usize + 1].parent, frame);
    assert_eq!(nodes[frame as usize + 1].kind, NodeKind::Text(raw.into()));
    assert_eq!(page.outer_html(frame + 1).unwrap(), raw);
    assert_eq!(page.outer_html(frame).unwrap(), format!("<iframe>{raw}</iframe>"));
    assert_eq!(page.outer_html(picture).unwrap(),
        r#"<picture><source type="image/webp"><img alt="changed&lt;&amp;"></picture>"#);
    assert!(page.serialize().unwrap().ends_with("</iframe><p id=\"after\"></p></body></html>"));
    for script in ["seen.setAttribute('src','url')", "document.querySelector('source').setAttribute('srcset','url')",
                   "document.querySelector('iframe').setAttribute('srcdoc','html')"] {
        assert!(page.evaluate(units(script).as_slice()).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("active or resource attribute")));
    }
}

#[test]
fn active_resources_and_frame_navigation_do_not_succeed_without_host_support() {
    let cx = Context::new(16 << 20, false).unwrap();
    for html in [
        "<img src=x>", "<image SRC=x>", "<img srcset='a 1x, b 2x'>", "<img attributionsrc>",
        "<picture><source SRCSET='x 2x'><img></picture>", "<source src=x>",
        "<iframe src='about:blank'>", "<iframe srcdoc='&lt;script&gt;'>", "<iframe src=''>",
        "<canvas><img src=child></canvas>", "<img onerror=run()>", "<iframe onload=run()>",
    ] {
        let result = Page::load(&cx, "/", html.as_bytes(), &mut NoEffects);
        assert!(matches!(result, Err(Error::Unsupported(_))), "{html}");
    }
}

#[test]
fn visible_replacements_require_renderer_support_even_with_explicit_block_styles() {
    let cx = Context::new(16 << 20, false).unwrap();
    let viewport = Viewport { width: 80, height: 60, scale: 1 };
    for html in ["<img alt=text>", "<picture><source><img></picture>",
                 "<canvas style='display:block'>fallback</canvas>", "<iframe>fallback</iframe>"] {
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut NoEffects).unwrap();
        assert!(matches!(page.render(viewport), Err(Error::Unsupported(_))), "{html}");
        for request in [Request::Layout, Request::Pixels] {
            let document = Document { path: "/", bytes: html.as_bytes(), viewport, request };
            assert!(matches!(web_page::run_in(&cx, document, &mut NoEffects), Err(Error::Unsupported(_))), "{html}");
        }
    }
}
