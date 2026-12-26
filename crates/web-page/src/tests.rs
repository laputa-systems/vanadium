use super::*;
use js_engine::{Buf, Context};

const VIEW: Viewport = Viewport { width: 20, height: 20, scale: 1 };

struct Sink<'a> {
    cx: &'a Context,
    css: Option<&'static [u8]>,
    loads: usize,
    presented: Option<Request>,
    html: String,
    boxes: Buf<LayoutBox>,
    pixels: Buf<u8>,
}

impl<'a> Sink<'a> {
    fn new(cx: &'a Context) -> Self {
        Self {
            cx, css: None, loads: 0, presented: None, html: String::new(),
            boxes: Buf::new(), pixels: Buf::new(),
        }
    }

    fn evaluate(&mut self, bytes: &[u8], request: Request) -> Result<(), Error> {
        let doc = Document { path: "/path/a.html", bytes, viewport: VIEW, request };
        run_in(self.cx, doc, self)
    }
}

impl Host for Sink<'_> {
    type Bytes = &'static [u8];

    fn load(&mut self, base: &str, reference: &str) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!(base, "/path/a.html");
        assert_eq!(reference, "../style.css");
        self.loads += 1;
        self.cx.heap().collect();
        let bytes = self.css.ok_or_else(|| Error::Unavailable(reference.into()))?;
        Ok(Resource { path: "/style.css".into(), source: Source::Bytes(bytes) })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error> {
        assert_eq!(self.presented, None);
        self.presented = Some(match answer {
            Answer::Dom(html) => {
                self.html.push_str(html);
                Request::Dom
            }
            Answer::Layout(boxes) => {
                for rect in boxes { self.boxes.push(*rect); }
                Request::Layout
            }
            Answer::Pixels(bytes) => {
                for byte in bytes { self.pixels.push(*byte); }
                Request::Pixels
            }
            Answer::Completed => panic!("unexpected completion"),
        });
        Ok(())
    }
}

#[test]
fn one_document_three_answers_across_collection() {
    let cx = Context::new(8 << 20, true).unwrap();
    let input = br#"<!DOCTYPE html><LINK rel=stylesheet href='../style.css'><body><main><div></div><div class=b></div></main><footer></footer>"#;
    let css = b"body { margin: 0; } main { width: 10px; padding: 2px; background:#abc }
        main > div {height: 4px; background: blue} .b {width: 50%; margin: 1px auto; background:#912 !important}
        footer {height: 1px; background: black}";
    for request in [Request::Dom, Request::Layout, Request::Pixels] {
        let mut sink = Sink::new(&cx);
        sink.css = Some(css);
        sink.evaluate(input, request).unwrap();
        assert_eq!(sink.loads, 1);
        assert_eq!(sink.presented, Some(request));
        match request {
            Request::Dom => assert_eq!(sink.html, concat!(
                "<!DOCTYPE html><html><head><link rel=\"stylesheet\" href=\"../style.css\"></head>",
                "<body><main><div></div><div class=\"b\"></div></main><footer></footer></body></html>"
            )),
            Request::Layout => {
                let rect = |node, x, y, width, height| LayoutBox { node, x, y, width, height };
                assert_eq!(sink.boxes.as_slice(), &[
                    rect(2, 0., 0., 20., 15.), rect(5, 0., 0., 20., 15.),
                    rect(6, 0., 0., 14., 14.), rect(7, 2., 2., 10., 4.),
                    rect(8, 4.5, 7., 5., 4.), rect(9, 0., 14., 20., 1.),
                ]);
            }
            Request::Pixels => {
                assert_eq!(sink.pixels.as_slice().len(), 1600);
                for (i, pixel) in sink.pixels.as_slice().chunks_exact(4).enumerate() {
                    let expected = match (i % 20, i / 20) {
                        (2..12, 2..6) => [0, 0, 255, 255],
                        (5..10, 7..11) => [153, 17, 34, 255],
                        (0..14, 0..14) => [170, 187, 204, 255],
                        (_, 14) => [0, 0, 0, 255],
                        _ => [255; 4],
                    };
                    assert_eq!(pixel, expected, "pixel {i}");
                }
            }
            Request::Run => unreachable!(),
        }
    }
}

#[test]
fn implied_elements_comments_entities_raw_text_and_paragraph_closure() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut sink = Sink::new(&cx);
    let source = "<!--a--><TITLE>a &amp; b</TITLE>\r\n<style>p > div { display:none }</style>\
        <P data-x='&quot;å' DATA-X='later'>a &#60; b&nbsp;<p>c";
    sink.evaluate(source.as_bytes(), Request::Dom).unwrap();
    assert_eq!(sink.html, concat!(
        "<!--a--><html><head><title>a &amp; b</title>\n<style>p > div { display:none }</style></head>",
        "<body><p data-x=\"&quot;å\">a &lt; b&nbsp;</p><p>c</p></body></html>"
    ));
}

#[test]
fn specificity_collapse_definite_height_and_hidden_subtree() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut sink = Sink::new(&cx);
    sink.evaluate(br#"<!doctype html><style>
        body {margin:0}
        main {height: 10px; padding:1px; box-sizing:border-box}
        body main > #target.a { width: 7px !important }
        .a, #target { width: 5px !important; height: 50%; margin-bottom: 2px }
        .b { height: 1px; margin-top: 3px }
        aside { display: none }
    </style><main><div id=target class=a style="width: 9px"></div>
        <aside>hidden text</aside><div class=b></div></main>"#, Request::Layout).unwrap();
    let boxes = sink.boxes.as_slice();
    assert_eq!(boxes.len(), 5);
    assert_eq!((boxes[2].width, boxes[2].height), (20., 10.));
    assert_eq!((boxes[3].x, boxes[3].y, boxes[3].width, boxes[3].height), (1., 1., 7., 4.));
    assert_eq!((boxes[4].y, boxes[4].height), (8., 1.));
}

#[test]
fn canvas_propagation_clipping_alpha_and_scale() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut sink = Sink::new(&cx);
    let doc = Document {
        path: "/a",
        bytes: b"<body style='background:blue; margin:0'><div style='margin-left:-1px;width:2px;height:1px;background:rgba(255,0,0,.5)'></div>",
        viewport: Viewport { width: 2, height: 2, scale: 2 },
        request: Request::Pixels,
    };
    run_in(&cx, doc, &mut sink).unwrap();
    for (i, pixel) in sink.pixels.as_slice().chunks_exact(4).enumerate() {
        let expected = if i % 4 < 2 && i < 8 { [128, 0, 127, 255] } else { [0, 0, 255, 255] };
        assert_eq!(pixel, expected);
    }
}

#[test]
fn failures_leave_no_answer() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut sink = Sink::new(&cx);
    for source in [
        "<script></script>", "<div onclick='x()'></div>", "<img src=x>", "<div>text</div>",
        "<div style='border:solid'></div>", "<style>.missing {display:flex}</style>",
        "<style>@import 'a.css';</style>", "<style>*:hover {margin:0}</style>", "<div></aside>",
        "<link rel=stylesheet href=x media=print>", "<div id='unterminated>",
    ] {
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Pixels), Err(Error::Unsupported(_))), "{source}");
    }
    assert!(matches!(sink.evaluate(b"<script></script>", Request::Dom), Err(Error::Unsupported(_))));
    assert!(matches!(sink.evaluate(b"", Request::Run), Err(Error::Unsupported(_))));
    let link = b"<link rel=stylesheet href='../style.css'>";
    assert_eq!(sink.evaluate(link, Request::Layout), Err(Error::Unavailable("../style.css".into())));
    for source in ["<div>".repeat(64), "<div></div>".repeat(4096), " ".repeat((1 << 20) + 1),
        format!("<style>{}</style>", " ".repeat((512 << 10) + 1))] {
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Dom), Err(Error::Failed(_))));
    }
    let big = Document {
        path: "/a", bytes: b"", viewport: Viewport { width: u32::MAX, height: 2, scale: 2 },
        request: Request::Pixels,
    };
    assert!(matches!(run_in(&cx, big, &mut sink), Err(Error::Failed(_))));
    assert_eq!(sink.presented, None);
}

#[test]
fn scrollbars_require_relayout_but_do_not_change_serialization() {
    let cx = Context::new(8 << 20, false).unwrap();
    for size in ["width:10px;height:21px", "width:21px;height:10px"] {
        let source = format!("<!doctype html><body style='margin:0'><div style='{size}'></div>");
        let mut sink = Sink::new(&cx);
        for mode in [Request::Layout, Request::Pixels] {
            assert!(matches!(sink.evaluate(source.as_bytes(), mode), Err(Error::Unsupported(_))));
            assert_eq!(sink.presented, None);
        }
        sink.evaluate(source.as_bytes(), Request::Dom).unwrap();
        assert!(sink.html.contains(size));
    }
}
