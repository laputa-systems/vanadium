use super::*;
use js_engine::{Buf, Context};

const VIEW: Viewport = Viewport { width: 20, height: 20, scale: 1 };

struct Sink<'a> {
    cx: &'a Context,
    css: Option<&'static [u8]>,
    on_load: fn(&Context),
    loads: usize,
    presented: Option<Request>,
    html: String,
    boxes: Buf<LayoutBox>,
    pixels: Buf<u8>,
}

impl<'a> Sink<'a> {
    fn new(cx: &'a Context) -> Self {
        Self {
            cx, css: None, on_load: |_| {}, loads: 0, presented: None, html: String::new(),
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

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!(base, "/path/a.html");
        assert_eq!(reference, "../style.css");
        assert_eq!(destination, Destination::Style);
        self.loads += 1;
        (self.on_load)(self.cx);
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
        "<script src=x async></script>", "<div onclick='x()'></div>", "<img src=x>", "<div>text</div>",
        "<div style='border:dashed'></div>", "<div style='border:dotted'></div>",
        "<style>.missing {display:flex}</style>",
        "<style>@import 'a.css';</style>", "<style>*:hover {margin:0}</style>", "<div></aside>",
        "<link rel=stylesheet href=x media=print>", "<div id='unterminated>",
    ] {
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Pixels), Err(Error::Unsupported(_))), "{source}");
        assert_eq!(sink.presented, None);
        assert_eq!(sink.loads, 0);
    }
    assert!(matches!(sink.evaluate(b"<script type=module></script>", Request::Dom), Err(Error::Unsupported(_))));
    let link = b"<link rel=stylesheet href='../style.css'>";
    assert_eq!(sink.evaluate(link, Request::Layout), Err(Error::Unavailable("../style.css".into())));
    for source in ["<div>".repeat(web_dom::MAX_NODES), "<div></div>".repeat(web_dom::MAX_NODES),
        " ".repeat((1 << 20) + 1),
        format!("<style>{}</style>", " ".repeat((512 << 10) + 1))] {
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Dom), Err(Error::Limit)));
    }
    let big = Document {
        path: "/a", bytes: b"", viewport: Viewport { width: u32::MAX, height: 2, scale: 2 },
        request: Request::Pixels,
    };
    assert!(matches!(run_in(&cx, big, &mut sink), Err(Error::Limit)));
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

#[test]
fn fractional_used_lengths_are_truncated_before_adding_edges() {
    let cx = Context::new(8 << 20, false).unwrap();
    let viewport = Viewport { width: 800, height: 600, scale: 1 };
    for (style, expected) in [
        ("width:33.33%;height:3px", (8., 8., 261.296875, 3.)),
        ("margin:1.1px;padding:2.7px;width:120.6px;height:3.4px", (9.09375, 8., 125.96875, 8.765625)),
        ("margin-left:-1.1px;width:12px;height:3px", (6.90625, 8., 12., 3.)),
        ("margin:0 auto;width:1.02px;height:3px", (399.484375, 8., 1.015625, 3.)),
    ] {
        let source = format!("<!doctype html><div style='{style}'></div>");
        let doc = Document { path: "/test", bytes: source.as_bytes(), viewport, request: Request::Layout };
        let mut sink = Sink::new(&cx);
        run_in(&cx, doc, &mut sink).unwrap();
        let rect = sink.boxes.as_slice()[2];
        assert_eq!((rect.x, rect.y, rect.width, rect.height), expected, "{style}");
    }
}

#[test]
fn translucent_backgrounds_use_premultiplied_source_bytes() {
    let cx = Context::new(8 << 20, false).unwrap();
    for (canvas, color, outside, inside) in [
        ("#5678", "#d3656798", [164, 173, 182, 255], [192, 130, 134, 255]),
        ("#123456", "#d3656798", [18, 52, 86, 255], [133, 81, 95, 255]),
        ("#5678", "#00ff007f", [164, 173, 182, 255], [82, 214, 91, 255]),
        ("#5678", "#0001", [164, 173, 182, 255], [153, 161, 169, 255]),
    ] {
        let mut sink = Sink::new(&cx);
        let source = format!("<!doctype html><body style='background:{canvas}'><div style='height:12px;background:{color}'></div>");
        let doc = Document {
            path: "/color", bytes: source.as_bytes(),
            viewport: Viewport { width: 32, height: 32, scale: 1 },
            request: Request::Pixels,
        };
        run_in(&cx, doc, &mut sink).unwrap();
        assert_eq!(sink.pixels.as_slice().len(), 32 * 32 * 4);
        for (i, pixel) in sink.pixels.as_slice().chunks_exact(4).enumerate() {
            let expected = match (i % 32, i / 32) {
                (8..24, 8..20) => inside,
                _ => outside,
            };
            assert_eq!(pixel, expected, "{canvas} {color} pixel {i}");
        }
    }
}

#[test]
fn late_metadata_and_trailing_comments_keep_their_parents() {
    let cx = Context::new(8 << 20, true).unwrap();
    let mut sink = Sink::new(&cx);
    let source = concat!(
        "<!doctype html><!--before--><head></head> \n<!--gap--><link rel=author href='https://example.org/' title='A'>",
        "<meta HTTP-EQUIV=Content-Type content='text/html; charset=UTF-8'><title>X&amp;Y</title>",
        "<body><div><meta name=author content=B><title>Z</title><!--a -- b--></div></body>",
        "<!--after body-->\n</html><!--after html--!> "
    );
    sink.evaluate(source.as_bytes(), Request::Dom).unwrap();
    assert_eq!(sink.loads, 0);
    assert_eq!(sink.html, concat!(
        "<!DOCTYPE html><!--before--><html><head><link rel=\"author\" href=\"https://example.org/\" title=\"A\">",
        "<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\"><title>X&amp;Y</title></head>",
        " \n<!--gap--><body><div><meta name=\"author\" content=\"B\"><title>Z</title><!--a -- b--></div>\n ",
        "</body><!--after body--></html><!--after html-->"
    ));
    let mut again = Sink::new(&cx);
    again.evaluate(sink.html.as_bytes(), Request::Dom).unwrap();
    assert_eq!(again.html, sink.html);
    assert_eq!(again.loads, 0);
}

#[test]
fn character_references_obey_attribute_and_text_boundaries() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut sink = Sink::new(&cx);
    let source = concat!(
        "<!bogus><style>/* &copy; */</style><title>&copy &notit; </titlex></TITLE/>",
        "<div DATA-item='&notit; &amp= &AMP; &quot;&lt;&gt;' data-ITEM=last ",
        "aria-label=a=b&amp;c test:Å.1='&NotEqualTilde;' hidden>",
        "1 < 2 &unknown; &#0;&#xD800;&#1114112;&#99999999999999999;&#128;&#X1f600 &nbsp;</div>"
    );
    sink.evaluate(source.as_bytes(), Request::Dom).unwrap();
    assert_eq!(sink.html, concat!(
        "<!--bogus--><html><head><style>/* &copy; */</style><title>© ¬it; &lt;/titlex&gt;</title></head>",
        "<body><div data-item=\"&amp;notit; &amp;amp= &amp; &quot;&lt;&gt;\" ",
        "aria-label=\"a=b&amp;c\" test:Å.1=\"≂\u{338}\" hidden=\"\">",
        "1 &lt; 2 &amp;unknown; ����€😀 &nbsp;</div></body></html>"
    ));
}

#[test]
fn only_active_stylesheet_tokens_request_bytes() {
    let cx = Context::new(8 << 20, true).unwrap();
    let metadata = concat!(
        "<link href='https://example.org/' title='info'><link rel=alternate type='application/rss+xml'>",
        "<link rel=author rel=stylesheet href='bad'><link rel=stylesheet-copy href='bad'>",
        "<body><link rel=help href='bad' media=print><meta charset=utf-8>"
    );
    for request in [Request::Dom, Request::Layout, Request::Pixels] {
        let mut inert = Sink::new(&cx);
        inert.evaluate(metadata.as_bytes(), request).unwrap();
        assert_eq!(inert.loads, 0);
        let mut active = Sink::new(&cx);
        active.css = Some(b"body { background: blue }");
        active.evaluate(b"<head></head><link REL='help\tStyleSheet\x0cstylesheet' rel=author \
            href='..&#47;style.css' HREF='bad' media=SCREEN>", request).unwrap();
        assert_eq!(active.loads, 1);
        if request == Request::Pixels {
            assert_eq!(&active.pixels.as_slice()[..4], &[0, 0, 255, 255]);
        }
    }
}

#[test]
fn unsupported_resource_and_encoding_semantics_stay_explicit() {
    let cx = Context::new(8 << 20, false).unwrap();
    for source in [
        "<link rel='alternate stylesheet' href='bad'>", "<link rel='preload' href='bad'>",
        "<link rel='stylesheet' disabled href='bad'>", "<link rel=stylesheet integrity=x href=bad>",
        "<meta http-equiv=refresh content='1;url=bad'>", "<meta charset=windows-1252>",
        "<meta http-equiv=content-type content='text/html;charset=latin1'>",
        "<base href='bad'>", "<title></title x><script></script></title>",
    ] {
        let mut sink = Sink::new(&cx);
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Dom), Err(Error::Unsupported(_))), "{source}");
        assert_eq!(sink.presented, None);
        assert_eq!(sink.loads, 0);
    }
}

#[test]
fn nested_blocks_with_wide_leaf_list_preserve_ranges_and_geometry() {
    let cx = Context::new(32 << 20, false).unwrap();
    let source = format!("<html><head></head><body style=\"margin:0\">{}{}{}</body></html>",
        "<div>".repeat(3000), "<div style=\"height:0.25px\"></div>".repeat(2000), "</div>".repeat(3000));
    let tree = web_html::parse(&cx, source.as_bytes()).unwrap();
    cx.heap().collect();
    assert_eq!(tree.count(), 5004);
    assert_eq!(web_html::serialize(&tree).unwrap(), source);
    let layout = web_layout::layout(&tree, &mut web_css::Styles::default(), 800, 600).unwrap();
    let boxes = layout.boxes();
    assert_eq!(boxes.len(), 5002);
    for (rect, node) in boxes.iter().zip([1, 3].into_iter().chain(4..5004)) {
        let item = tree.node(node).unwrap();
        let (y, height) = if node < 3004 {
            assert_eq!(item.end(), 5004);
            (0., 500.)
        } else {
            assert_eq!(item.parent(), Some(3003));
            assert_eq!(item.end(), node + 1);
            ((node - 3004) as f64 * 0.25, 0.25)
        };
        assert_eq!(*rect, LayoutBox { node: node as u64, x: 0., y, width: 800., height });
    }
}

#[test]
fn layout_rejects_incomplete_subtrees_and_missing_containing_blocks() {
    let cx = Context::new(8 << 20, false).unwrap();
    let mut tree = web_dom::Tree::new(&cx).unwrap();
    tree.append(web_dom::Data::Element(web_dom::Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
    let rejected = |tree: &web_dom::Tree<'_>| matches!(
        web_layout::layout(tree, &mut web_css::Styles::default(), 800, 600), Err(web_dom::Error::Limit)
    );
    assert!(rejected(&tree));
    tree.close().unwrap();
    tree.close().unwrap();
    assert!(rejected(&tree));
}

#[test]
fn unsupported_scripts_stop_before_later_loads_and_never_issue_external_requests() {
    let cx = Context::new(16 << 20, false).unwrap();
    for source in [
        "<script src=remote defer></script>", "<script src=''>text</script>", "<script type=module></script>",
        "<script src=remote async></script>", "<script src=remote type=module></script>",
        "<script src=remote crossorigin></script>", "<script src=remote charset=latin1></script>",
        "<script src=remote integrity=hash></script>", "<script src=remote referrerpolicy=x></script>",
        "<script src=remote fetchpriority=high></script>",
        "<script type=importmap>{}</script>", "<script type=application/json>{}</script>",
        "<script nomodule>1</script>", "<script language=vbscript>1</script>",
        "<script>try { document.title = 'unsupported' } catch (_) {}</script><link rel=stylesheet href=x>",
    ] {
        let mut sink = Sink::new(&cx);
        assert!(matches!(sink.evaluate(source.as_bytes(), Request::Dom), Err(Error::Unsupported(_))), "{source}");
        assert_eq!(sink.loads, 0);
        assert_eq!(sink.presented, None);
        assert_eq!(cx.take_stop(), None);
    }
    let mut missing = Sink::new(&cx);
    let early = b"<link rel=stylesheet href=../style.css><script>document.title = 'unsupported'</script>";
    assert!(matches!(missing.evaluate(early, Request::Dom), Err(Error::Unavailable(_))));
    assert_eq!(missing.loads, 1);
}

#[test]
fn scripts_change_dom_layout_and_pixels_before_one_shot_presentation() {
    let cx = Context::new(16 << 20, false).unwrap();
    let source = concat!(
        "<style>body { margin:0 } #settled .blue { width:5px; height:3px; background:blue }</style>",
        "<body><div id=chosen></div><script id=phase>",
        "let target = document.getElementById('chosen');",
        "if (document.body.textContent === document.getElementById('phase').textContent) {",
        "target.className = 'blue';",
        "queueMicrotask(() => { if (!document.getElementById('later')) document.body.id = 'settled' });",
        "}</script><div id=later hidden></div>"
    );
    for request in [Request::Dom, Request::Layout, Request::Pixels] {
        let mut sink = Sink::new(&cx);
        sink.evaluate(source.as_bytes(), request).unwrap();
        assert_eq!(sink.presented, Some(request));
        assert_eq!(sink.loads, 0);
        match request {
            Request::Dom => assert!(sink.html.contains("<body id=\"settled\"><div id=\"chosen\" class=\"blue\"></div>")),
            Request::Layout => {
                assert_eq!(sink.boxes.as_slice().len(), 3);
                let target = sink.boxes.as_slice().last().unwrap();
                assert_eq!((target.x, target.y, target.width, target.height), (0., 0., 5., 3.));
            }
            Request::Pixels => {
                assert_eq!(sink.pixels.as_slice().len(), 1600);
                for (i, rgba) in sink.pixels.as_slice().chunks_exact(4).enumerate() {
                    let blue = i % 20 < 5 && i / 20 < 3;
                    assert_eq!(rgba, if blue { [0, 0, 255, 255] } else { [255; 4] });
                }
            }
            Request::Run => unreachable!(),
        }
    }
}

type Reply<'a> = (&'a str, Destination, Result<Source<&'a [u8]>, Error>);

struct Ordered<'a, const N: usize> {
    cx: &'a Context,
    replies: std::array::IntoIter<Reply<'a>, N>,
}

impl<'a, const N: usize> Ordered<'a, N> {
    fn new(cx: &'a Context, replies: [Reply<'a>; N]) -> Self {
        Self { cx, replies: replies.into_iter() }
    }
}

impl<'a, const N: usize> Host for Ordered<'a, N> {
    type Bytes = &'a [u8];

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        let (expected, expected_destination, source) = self.replies.next().expect("unexpected resource request");
        assert_eq!((base, reference, destination), ("/doc/index.html", expected, expected_destination));
        self.cx.heap().collect();
        Ok(Resource { path: format!("/resolved/{reference}"), source: source? })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected publication")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("unexpected presentation")
    }
}

#[test]
fn external_scripts_share_inline_bindings_and_block_later_tokens_and_sheets() {
    let cx = Context::new(16 << 20, false).unwrap();
    let first = "\u{feff}let phase = document.body === null && order === 'start';\
        queueMicrotask(() => { if (phase && !document.getElementById('late')) order += '😀' });";
    let repeat = b"order += '!'; document.getElementById('late').className = 'done';";
    let mut host = Ordered::new(&cx, [
        ("one.css", Destination::Style, Ok(Source::Bytes(b"body { margin:0; background:red }"))),
        ("../first.js?a=1&b=2", Destination::ClassicScript, Ok(Source::Bytes(first.as_bytes()))),
        ("two.css", Destination::Style, Ok(Source::Bytes(b"body { background:blue } .done { height:2px }"))),
        ("/repeat.js", Destination::ClassicScript, Ok(Source::Bytes(repeat))),
        ("/repeat.js", Destination::ClassicScript, Ok(Source::Bytes(repeat))),
    ]);
    let source = b"<link rel=stylesheet href=one.css><script>let order='start'</script>\
        <script charset=utf-8 src=' ../first.js?a=1&amp;b=2 '>order='fallback'</script>\
        <link rel=stylesheet href=two.css><body><div id=late></div>\
        <script src=/repeat.js></script><script src=/repeat.js></script>\
        <script>document.body.id = order</script><script src=unfinished.js>";
    let mut page = Page::load(&cx, "/doc/index.html", source, &mut host).unwrap();
    assert_eq!(host.replies.len(), 0);
    cx.heap().collect();
    let html = page.serialize().unwrap();
    assert!(html.contains(">order='fallback'</script>"));
    assert!(html.contains("<body id=\"start😀!!\"><div id=\"late\" class=\"done\"></div>"));
    assert!(!html.contains("phase"));
    let mut units = Buf::new();
    for unit in "phase && order === 'start😀!!'".encode_utf16() { units.push(unit); }
    assert_eq!(page.evaluate(units.as_slice()).unwrap().as_bool(), Some(true));
    let pixels = page.render(VIEW).unwrap();
    assert_eq!(&pixels.as_slice()[..4], &[0, 0, 255, 255]);
}

#[test]
fn external_script_failures_stop_parsing_without_fallback_or_injected_bindings() {
    let cx = Context::new(16 << 20, false).unwrap();
    for reply in [
        Err(Error::Interrupted),
        Err(Error::Unavailable("missing.js".into())), Err(Error::Failed("host read failed")),
        Ok(Source::HostScript("document.body.id='privileged'")),
        Ok(Source::Bytes(&b"\xff"[..])),
    ] {
        let expected = match &reply {
            Err(error) => error.clone(),
            Ok(Source::HostScript(_)) => Error::Unsupported("injected host script"),
            Ok(Source::Bytes(_)) => Error::Unsupported("script encoding"),
        };
        let mut host = Ordered::new(&cx, [("missing.js", Destination::ClassicScript, reply)]);
        let html = b"<body><script src=missing.js>document.title='no fallback'</script><script src=later.js></script>";
        assert_eq!(Page::load(&cx, "/doc/index.html", html, &mut host).unwrap_err(), expected);
        assert_eq!(host.replies.len(), 0);
    }
}

#[test]
fn external_script_budget_is_shared_with_stylesheets() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Ordered::new(&cx, [
        ("style.css", Destination::Style, Ok(Source::Bytes(b"  "))),
        ("code.js", Destination::ClassicScript, Ok(Source::Bytes(b"1"))),
    ]);
    let mut loader = Loader::new(&cx, &mut host, "/doc/index.html", MAX_PAGE_BYTES - 2).unwrap();
    loader.read("style.css", Destination::Style).unwrap();
    assert_eq!(loader.read("code.js", Destination::ClassicScript).unwrap_err(), Error::Limit);
    let mut reports = Ordered::new(&cx, [("host.js", Destination::ClassicScript, Ok(Source::HostScript("é")))]);
    let mut reporter = Loader::new(&cx, &mut reports, "/doc/index.html", MAX_PAGE_BYTES - 1).unwrap();
    assert_eq!(reporter.read("host.js", Destination::ClassicScript).unwrap_err(), Error::Limit);
    loader.requests_left = 0;
    assert_eq!(loader.read("never.js", Destination::ClassicScript).unwrap_err(), Error::Limit);
    let oversized = " ".repeat((4 << 20) + 1);
    let mut host = Ordered::new(&cx, [("large.js", Destination::ClassicScript, Ok(Source::Bytes(oversized.as_bytes())))]);
    let page = Page::load(&cx, "/doc/index.html", b"<script src=large.js></script>", &mut host);
    assert!(matches!(page, Err(Error::Limit)));
}

#[test]
fn host_controls_data_urls_and_receives_the_element_destination() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Ordered::new(&cx, [
        ("data:text/css,body%7Bbackground:blue%7D", Destination::Style,
            Ok(Source::Bytes(b"body{background:blue}"))),
        ("DaTa:text/javascript,document.body.id='done'", Destination::ClassicScript,
            Ok(Source::Bytes(b"document.body.id='done'"))),
    ]);
    let html = br#"<link rel=stylesheet href="data:text/css,body%7Bbackground:blue%7D">
        <body><script src="DaTa:text/javascript,document.body.id='done'"></script>"#;
    let mut page = Page::load(&cx, "/doc/index.html", html, &mut host).unwrap();
    assert_eq!(host.replies.len(), 0);
    assert!(page.serialize().unwrap().contains("<body id=\"done\">"));
    assert_eq!(&page.render(VIEW).unwrap().as_slice()[..4], &[0, 0, 255, 255]);
}

#[test]
fn the_same_reference_can_have_different_destinations() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Ordered::new(&cx, [
        ("asset", Destination::Style, Ok(Source::Bytes(b""))),
        ("asset", Destination::ClassicScript, Ok(Source::Bytes(b""))),
    ]);
    let html = b"<link rel=stylesheet href=asset><script src=asset></script>";
    Page::load(&cx, "/doc/index.html", html, &mut host).unwrap();
    assert_eq!(host.replies.len(), 0);
}

#[test]
fn interruption_prevents_parsing_and_one_shot_presentation() {
    let cx = Context::new(8 << 20, false).unwrap();
    for request in [Request::Dom, Request::Layout, Request::Pixels] {
        let mut sink = Sink::new(&cx);
        for bytes in [b"<body>".as_slice(), b"\xff", b"<link rel=stylesheet href=../style.css>"] {
            cx.termination_flag().request();
            assert_eq!(sink.evaluate(bytes, request), Err(Error::Interrupted));
            assert_eq!(cx.take_stop(), None);
            assert_eq!(sink.loads, 0);
            assert_eq!(sink.presented, None);
        }
        sink.evaluate(b"<body>", request).unwrap();
        assert_eq!(sink.presented, Some(request));
    }
}

#[test]
fn interruption_during_a_resource_load_precedes_consumption_and_further_requests() {
    let cx = Context::new(8 << 20, false).unwrap();
    let html = b"<link rel=stylesheet href=../style.css><script src=never.js></script>";
    for css in [Some(b"body {background:blue}".as_slice()), None] {
        let mut sink = Sink::new(&cx);
        sink.css = css;
        sink.on_load = |cx| cx.termination_flag().request();
        assert_eq!(sink.evaluate(html, Request::Dom), Err(Error::Interrupted));
        assert_eq!(sink.loads, 1);
        assert_eq!(sink.presented, None);
        assert_eq!(cx.take_stop(), None);
    }
}

#[test]
fn one_shot_and_live_text_share_the_same_geometry_and_pixels() {
    use text::{Font, Glyph, Mask, Masks, Metrics};
    struct Face;
    impl Font for Face {
        fn metrics(&self) -> text::Result<Metrics> {
            Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
        }
        fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
            assert_eq!(word, "ab");
            Ok(&[Glyph { id: 1, advance: 3., x_offset: 0., y_offset: 0. }])
        }
    }
    impl Masks for Face {
        fn mask(&mut self, _: u32, _: u8) -> text::Result<Mask<'_>> {
            Ok(Mask { left: 0, top: -2, width: 1, height: 1, coverage: &[255] })
        }
    }
    let cx = Context::new(16 << 20, false).unwrap();
    let bytes = b"<body style='margin:0'><div style='width:5px'>ab ab</div>";
    let mut sink = Sink::new(&cx);
    let mut page = Page::load(&cx, "/", bytes, &mut sink).unwrap();
    let document = Document { path: "/", bytes, viewport: VIEW, request: Request::Layout };
    run_in_with_text(&cx, document, &mut sink, &mut Face).unwrap();
    assert_eq!(sink.presented, Some(Request::Layout));
    assert_eq!(sink.boxes.as_slice(), page.layout_with_text(VIEW, &mut Face).unwrap().boxes());
    assert_eq!(sink.boxes.as_slice()[2].height, 8.);
    let mut sink = Sink::new(&cx);
    run_in_with_text(&cx, Document { request: Request::Pixels, ..document }, &mut sink, &mut Face).unwrap();
    assert_eq!(sink.presented, Some(Request::Pixels));
    assert_eq!(sink.pixels.as_slice(), page.render_with_text(VIEW, &mut Face).unwrap().as_slice());
    assert_eq!(sink.pixels.as_slice().chunks_exact(4).filter(|pixel| **pixel == [0, 0, 0, 255]).count(), 2);
}

fn parser_element(tag: &str) -> web_dom::Data {
    web_dom::Data::Element(web_dom::Element { tag: tag.into(), attributes: Buf::new() })
}

fn parser_link(href: &str) -> web_dom::Data {
    let mut attributes = Buf::new();
    attributes.push(("rel".into(), "stylesheet".into()));
    attributes.push(("href".into(), href.into()));
    web_dom::Data::Element(web_dom::Element { tag: "link".into(), attributes })
}

#[test]
fn blocking_sheets_survive_insertions_before_an_observed_table() {
    use web_dom::{Data, InsertionPoint::{AppendTo, BeforeTable}, Tree};
    let cx = Context::new(8 << 20, true).unwrap();
    let mut tree = Tree::new(&cx).unwrap();
    tree.append(parser_element("body")).unwrap();
    tree.append(parser_element("table")).unwrap();
    let table = tree.node(tree.current()).unwrap();
    tree.append(parser_element("td")).unwrap();
    tree.append(parser_link("a.css")).unwrap();
    tree.close().unwrap();
    tree.append(parser_element("script")).unwrap();
    tree.append(Data::Text("1".into())).unwrap();
    tree.close().unwrap();
    tree.checkpoint().unwrap();
    let mut host = Ordered::new(&cx, [
        ("a.css", Destination::Style, Ok(Source::Bytes(b"a{}"))),
        ("b.css", Destination::Style, Ok(Source::Bytes(b"b{}"))),
        ("c.css", Destination::Style, Ok(Source::Bytes(b"c{}"))),
        ("d.css", Destination::Style, Ok(Source::Bytes(b"d{}"))),
    ]);
    let mut loader = Loader::new(&cx, &mut host, "/doc/index.html", 0).unwrap();
    loader.requests_left = 4;
    loader.bytes_left = 12;
    let mut sheets = Sheets::default();
    sheets.before_script(&tree, &mut loader).unwrap();
    tree.close().unwrap();
    let div = tree.insert_before_table(&table, BeforeTable, parser_element("div")).unwrap();
    let span = tree.insert_before_table(&table, AppendTo(&div), parser_element("span")).unwrap();
    tree.insert_before_table(&table, AppendTo(&span), Data::Text("x".into())).unwrap();
    tree.append(parser_element("td")).unwrap();
    tree.append(parser_link("b.css")).unwrap();
    tree.close().unwrap();
    tree.checkpoint().unwrap();
    sheets.before_script(&tree, &mut loader).unwrap();
    assert_eq!((loader.requests_left, loader.bytes_left), (2, 6));
    tree.append(parser_link("c.css")).unwrap();
    tree.close().unwrap();
    tree.insert_before_table(&table, BeforeTable, parser_link("d.css")).unwrap();
    while tree.current() != 0 { tree.close().unwrap(); }
    tree.close().unwrap();
    sheets.finish(&tree, &mut loader).unwrap();
    assert_eq!((loader.requests_left, loader.bytes_left), (0, 0));
    assert_eq!(host.replies.len(), 0);
}

#[test]
fn interrupted_table_insertion_takes_priority_over_parser_failure_and_clears_the_stop() {
    use web_dom::{InsertionPoint, MoveError, Tree};
    let cx = Context::new(16 << 20, false).unwrap();
    let mut tree = Tree::new(&cx).unwrap();
    tree.append(parser_element("body")).unwrap();
    tree.append(parser_element("table")).unwrap();
    let table = tree.node(tree.current()).unwrap();
    tree.checkpoint().unwrap();
    cx.termination_flag().request();
    let insertion = tree.insert_before_table(&table, InsertionPoint::BeforeTable, parser_element("div"));
    assert!(matches!(insertion, Err(MoveError::Stopped)));
    let result = insertion.map(|_| tree).map_err(|_| Error::from(web_dom::Error::Limit));
    assert_eq!(live::parsed(&cx, result).unwrap_err(), Error::Interrupted);
    assert_eq!(cx.take_stop(), None);
    let mut host = Ordered::new(&cx, []);
    Page::load(&cx, "/doc/index.html", b"<body>clean", &mut host).unwrap();
}
