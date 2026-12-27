use js_engine::{Buf, Context};
use web_layout::Rect;
use web_page::text::{self, Font, Glyph, Mask, Masks, Metrics};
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

#[derive(Default)]
struct Face {
    shapes: usize,
    masks: usize,
    cancel_shape: Option<js_engine::TerminationFlag>,
    cancel_mask: Option<js_engine::TerminationFlag>,
}

impl Font for Face {
    fn metrics(&self) -> text::Result<Metrics> {
        Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
        self.shapes += 1;
        if let Some(stop) = &self.cancel_shape { stop.request(); }
        match word {
            "fi" => Ok(&[Glyph { id: 1, advance: 2., x_offset: 0., y_offset: 0. }]),
            "b" => Ok(&[Glyph { id: 2, advance: 2., x_offset: 0.25, y_offset: 0. }]),
            "a" => Ok(&[Glyph { id: 4, advance: 2., x_offset: 0.5, y_offset: 0. }]),
            "z" => Ok(&[Glyph { id: 3, advance: 2., x_offset: 0., y_offset: 0. }]),
            _ => Err(text::Error::Unsupported("test face")),
        }
    }
}

impl Masks for Face {
    fn mask(&mut self, id: u32, quarter_x: u8) -> text::Result<Mask<'_>> {
        self.masks += 1;
        if let Some(stop) = &self.cancel_mask { stop.request(); }
        let coverage = match (id, quarter_x) {
            (1, 0) => &[255, 0, 255, 255],
            (2, 1) => &[0, 255, 255, 0],
            (4, 2) => &[64, 128, 192, 255],
            (3, 0) => return Err(text::Error::Limit),
            _ => panic!("unexpected glyph or subpixel offset"),
        };
        Ok(Mask { left: 0, top: -2, width: 2, height: 2, coverage })
    }
}

const VIEW: Viewport = Viewport { width: 8, height: 12, scale: 1 };
const WHITE: [u8; 4] = [255; 4];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

fn check_frame(frame: Buf<u8>, expected: impl Fn(usize, usize) -> [u8; 4]) {
    let width = VIEW.width as usize;
    assert_eq!(frame.as_slice().len(), width * VIEW.height as usize * 4);
    for (index, pixel) in frame.as_slice().chunks_exact(4).enumerate() {
        let (x, y) = (index % width, index / width);
        assert_eq!(pixel, expected(x, y), "pixel ({x}, {y})");
    }
}

#[test]
fn line_boxes_size_their_block_without_adding_dom_rectangles() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='width:4px;padding:1px'>fi b</div>";
    let tree = web_html::parse(&cx, html).unwrap();
    let mut styles = web_css::Styles::default();
    let layout = web_layout::layout_with_font(&tree, &mut styles, VIEW.width, VIEW.height, &mut Face::default()).unwrap();
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let mut face = Face::default();
    let live = page.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!(live.boxes(), layout.boxes());
    assert_eq!(live.glyphs(), layout.glyphs());
    assert_eq!((face.shapes, face.masks), (2, 0));
    assert_eq!(layout.boxes().len(), 3);
    for (rect, (node, width)) in layout.boxes().iter().zip([(1, 8.), (3, 8.), (4, 6.)]) {
        assert_eq!(*rect, web_page::LayoutBox { node, width, height: 10., x: 0., y: 0. });
    }
}

#[test]
fn live_styles_change_wrapping_inherited_color_and_following_block_position() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = b"<style>body{margin:0;color:red} #small{color:lime} #small div{width:4px}\
        div{width:5px;padding:1px} section{height:1px;background:blue}</style>\
        <body><div> f<!--join-->i  \n b </div><section></section>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    assert!(matches!(page.render(VIEW), Err(Error::Unsupported(_))));
    let mut face = Face::default();
    check_frame(page.render_with_text(VIEW, &mut face).unwrap(), |x, y| match (x, y) {
        (1, 2) | (1 | 2, 3) | (5, 2) | (4, 3) => RED,
        (_, 6) => BLUE,
        _ => WHITE,
    });
    let mut units = Buf::new();
    for unit in "document.body.id = 'small'".encode_utf16() { units.push(unit); }
    page.evaluate(units.as_slice()).unwrap();
    cx.heap().collect();
    check_frame(page.render_with_text(VIEW, &mut face).unwrap(), |x, y| match (x, y) {
        (1, 2) | (1 | 2, 3) | (2, 6) | (1, 7) => GREEN,
        (_, 10) => BLUE,
        _ => WHITE,
    });
    assert_eq!((face.shapes, face.masks), (4, 4));
    let scaled = Viewport { scale: 2, ..VIEW };
    assert!(matches!(page.render_with_text(scaled, &mut face), Err(Error::Unsupported(_))));
    assert_eq!(face.masks, 4);
}

#[test]
fn clipped_foreground_covers_a_later_block_background() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0;color:red'><div style='margin-left:-1px'>fi</div>\
        <div style='margin-top:-4px;height:4px;background:blue'></div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    check_frame(page.render_with_text(VIEW, &mut Face::default()).unwrap(), |x, y| {
        if (x, y) == (0, 2) { RED } else if y < 4 { BLUE } else { WHITE }
    });
}

#[test]
fn hidden_and_collapsible_text_leave_scaled_frames_unchanged() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<title>hidden</title><body style='margin:0;background:blue'> \n\t<div hidden>absent</div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let view = Viewport { scale: 2, ..VIEW };
    let mut face = Face::default();
    let frame = page.render_with_text(view, &mut face).unwrap();
    assert_eq!(frame.as_slice(), page.render(view).unwrap().as_slice());
    assert_eq!(frame.as_slice().len(), 16 * 24 * 4);
    assert_eq!((face.shapes, face.masks), (0, 0));
}

#[test]
fn host_failures_stop_the_frame_at_the_first_failed_operation() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut face = Face::default();
    let mut page = Page::load(&cx, "/", b"<body style='margin:0'>fi x b", &mut Local).unwrap();
    assert_eq!(page.render_with_text(VIEW, &mut face).unwrap_err(), Error::Unsupported("test face"));
    assert_eq!((face.shapes, face.masks), (2, 0));

    let mut page = Page::load(&cx, "/", b"<body style='margin:0'>fi z b", &mut Local).unwrap();
    assert_eq!(page.render_with_text(VIEW, &mut face).unwrap_err(), Error::Limit);
    assert_eq!((face.shapes, face.masks), (5, 2));
}

#[test]
fn fractional_glyphs_use_the_text_color_before_opacity_and_background() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div>a</div>\
        <div style='color:white;background:black'>a</div>\
        <div style='color:#00ff0080;background:blue'>a</div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let mut face = Face::default();
    check_frame(page.render_with_text(VIEW, &mut face).unwrap(), |x, y| match (x, y) {
        (0, 1) => [191, 191, 191, 255],
        (1, 1) => [130, 130, 130, 255],
        (0, 2) => [68, 68, 68, 255],
        (1, 2) => [0, 0, 0, 255],
        (_, 0..=3) => WHITE,
        (0, 5) => [80, 80, 80, 255],
        (1, 5) => [143, 143, 143, 255],
        (0, 6) => [201, 201, 201, 255],
        (1, 6) => WHITE,
        (_, 4..=7) => [0, 0, 0, 255],
        (0, 9) => [0, 36, 219, 255],
        (1, 9) => [0, 68, 187, 255],
        (0, 10) => [0, 99, 156, 255],
        (1, 10) => [0, 128, 127, 255],
        _ => BLUE,
    });
    assert_eq!((face.shapes, face.masks), (3, 3));
}

#[test]
fn cancellation_discards_geometry_or_pixels_before_returning_a_result() {
    use web_page::{Document, Request, run_in_with_text};
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'>fi";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let mut face = Face::default();
    cx.termination_flag().request();
    assert_eq!(page.layout_with_text(VIEW, &mut face).unwrap_err(), Error::Interrupted);
    assert_eq!(face.shapes, 0);
    face.cancel_shape = Some(cx.termination_flag());
    assert_eq!(page.render_with_text(VIEW, &mut face).unwrap_err(), Error::Interrupted);
    assert_eq!(face.masks, 0);
    let document = Document { path: "/", bytes: html, viewport: VIEW, request: Request::Layout };
    assert_eq!(run_in_with_text(&cx, document, &mut Local, &mut face), Err(Error::Interrupted));
    face.cancel_shape = None;
    face.cancel_mask = Some(cx.termination_flag());
    let pixels = Document { request: Request::Pixels, ..document };
    assert_eq!(run_in_with_text(&cx, pixels, &mut Local, &mut face), Err(Error::Interrupted));
    assert_eq!(face.masks, 1);
    assert_eq!(cx.take_stop(), None);
    assert_eq!(page.layout_with_text(VIEW, &mut face).unwrap().glyphs().len(), 1);
}

#[test]
fn nested_ink_and_spaces_share_one_ligature_and_wrap_at_a_word_boundary() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<style>body{margin:0;color:red}div{width:5px} .blue{color:blue}</style>\
        <body><div> f<span><span hidden>skip<br></span>i   <span class=blue>\n\
        <data><time>b</time></data></span> \t </span><a>fi</a></div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let mut face = Face::default();
    let frame = page.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!(frame.boxes().len(), 8);
    assert_eq!(frame.models().count(), 8);
    assert_eq!(frame.boxes()[2].height, 8.);
    assert_eq!(face.shapes, 3);
    check_frame(page.render_with_text(VIEW, &mut face).unwrap(), |x, y| match (x, y) {
        (0, 1 | 5) | (0 | 1, 2 | 6) => RED,
        (4, 1) | (3, 2) => BLUE,
        _ => WHITE,
    });
    let mut script = Buf::new();
    for unit in "document.querySelector('.blue').setAttribute('style','display:none')".encode_utf16() {
        script.push(unit);
    }
    page.evaluate(script.as_slice()).unwrap();
    let frame = page.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!(frame.boxes()[2].height, 4.);
    assert_eq!(frame.glyphs().len(), 2);
    assert_eq!(frame.glyphs()[1].x, 3.);
}

#[test]
fn consecutive_and_trailing_breaks_keep_blank_lines_without_an_extra_last_line() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0;color:blue'><span>fi \t<br> <br><br hidden> b<br> </span>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let mut face = Face::default();
    let frame = page.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!(frame.boxes().len(), 6);
    assert_eq!(frame.boxes()[1].height, 12.);
    check_frame(page.render_with_text(VIEW, &mut face).unwrap(), |x, y| match (x, y) {
        (0, 1) | (0 | 1, 2) | (1, 9) | (0, 10) => BLUE,
        _ => WHITE,
    });
    let mut empty = Page::load(&cx, "/", b"<body style='margin:0'><br>", &mut Local).unwrap();
    assert!(matches!(empty.render(VIEW), Err(Error::Unsupported(_))));
    let line = empty.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!(line.boxes()[1].height, 4.);
    assert!(line.glyphs().is_empty());
}

#[test]
fn unsupported_inline_formatting_never_becomes_plain_text_or_a_block() {
    let cx = Context::new(16 << 20, false).unwrap();
    for markup in [
        "<span style='background:red'>fi</span>", "<span style='border:1px solid'>fi</span>",
        "<span style='padding:1px'>fi</span>", "<span style='margin:2px'>fi</span>",
        "<strong>fi</strong>", "<a href='/'>fi</a>", "<br clear=all>", "<em>fi</em>",
        "f<span style='color:red'>i</span>", "<span><div>fi</div></span>", "<div>fi<div>b</div></div>",
    ] {
        let html = format!("<body style='margin:0'>{markup}");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let mut face = Face::default();
        assert!(matches!(page.render_with_text(VIEW, &mut face), Err(Error::Unsupported(_))), "{markup}");
        assert_eq!(face.masks, 0);
    }
}

#[test]
fn split_ligatures_keep_their_cluster_and_fractional_line_origin() {
    struct Fractional;

    impl Font for Fractional {
        fn metrics(&self) -> text::Result<Metrics> {
            Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
        }

        fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
            assert_eq!(word, "fizz");
            Ok(&[Glyph { id: 1, advance: 1.001, x_offset: 0., y_offset: 0. }; 3])
        }

        fn shape_with_clusters(&mut self, word: &str) -> text::Result<(&[Glyph], Option<&[u32]>)> {
            Ok((self.shape(word)?, Some(&[0, 2, 3])))
        }
    }

    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0 0 0 .125px'>f<span>i</span>z<span>z</span><br>fizz";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let layout = page.layout_with_text(VIEW, &mut Fractional).unwrap();
    assert_eq!(layout.boxes().len(), 5);
    let expected = [(0.125, 3.), (1.140625, 3.), (2.15625, 3.), (0.125, 7.), (1.126, 7.), (2.127, 7.)];
    assert_eq!(layout.glyphs().len(), expected.len());
    for (glyph, (x, y)) in layout.glyphs().iter().zip(expected) {
        assert!((glyph.x - x).abs() < 1e-12 && glyph.y == y, "{glyph:?} expected ({x}, {y})");
    }
}

#[test]
fn deeply_nested_words_obey_one_word_limit_and_preserve_cancellation() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = format!("<body style='margin:0'>f{}i{}", "<span>".repeat(2000), "</span>".repeat(2000));
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
    let mut face = Face { cancel_shape: Some(cx.termination_flag()), ..Face::default() };
    assert_eq!(page.render_with_text(VIEW, &mut face).unwrap_err(), Error::Interrupted);
    assert_eq!((face.shapes, face.masks), (1, 0));
    face.cancel_shape = None;
    let layout = page.layout_with_text(VIEW, &mut face).unwrap();
    assert_eq!((layout.boxes().len(), layout.glyphs().len()), (2002, 1));
    for rect in &layout.boxes()[2..] {
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (2., 0., 0., 4.));
    }
    let html = format!("<body style='margin:0'>{}<span>i</span>", "f".repeat(4096));
    let mut long = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
    assert_eq!(long.layout_with_text(VIEW, &mut face).unwrap_err(), Error::Limit);
    assert_eq!(face.shapes, 2);
}

#[test]
fn nested_word_fit_keeps_the_measured_fragment_width_and_glyph_positions() {
    struct Roman;

    impl Font for Roman {
        fn metrics(&self) -> text::Result<Metrics> {
            Ok(Metrics { baseline: 17., line_height: 22., space_advance: 272630. / 65536. })
        }

        fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
            assert_eq!(word, "mm");
            Ok(&[Glyph { id: 1, advance: 980421. / 65536., x_offset: 0., y_offset: 0. }; 2])
        }

        fn shape_with_clusters(&mut self, word: &str) -> text::Result<(&[Glyph], Option<&[u32]>)> {
            Ok((self.shape(word)?, Some(&[0, 1])))
        }
    }

    let cx = Context::new(16 << 20, false).unwrap();
    let viewport = Viewport { width: 800, height: 600, scale: 1 };
    for (css, used, height, measured, last_x) in [
        ("64.03125", 64.03125, 22., 64.03125, 42.234375),
        ("64.015625", 64.015625, 22., 64.03125, 42.234375),
        ("64.015", 64., 44., 29.9375, 8.125),
        ("64", 64., 44., 29.9375, 8.125),
    ] {
        let html = format!("<!doctype html><div style='margin-left:.125px;width:{css}px'>\
            <span>m<span>m</span> <span>mm</span></span></div>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let layout = page.layout_with_text(viewport, &mut Roman).unwrap();
        let [_, _, block, outer, first, last] = layout.boxes() else { panic!("three blocks and three spans"); };
        assert_eq!((block.width, block.height), (used, height), "{css}");
        assert_eq!((outer.x, outer.width, outer.height), (8.125, measured, height), "{css}");
        assert_eq!((first.x, first.width), (23.09375, 14.96875));
        assert_eq!((last.x, last.y, last.width), (last_x, 8. + height - 22., 29.921875));
        let [a, b, c, d] = layout.glyphs() else { panic!("two shaped words"); };
        assert_eq!((a.x, b.x, c.x, d.x), (8.125, 23.09375, last_x, last_x + 980421. / 65536.));
        assert_eq!((a.y, b.y, c.y, d.y), (25., 25., last.y + 17., last.y + 17.));
    }
}

#[test]
fn nested_wrapped_spans_report_only_their_own_line_rectangles() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='width:5px;margin-left:.125px'>\
        a <span>a <span>a a</span> a</span> a</div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
    let [_, _, block, outer, inner] = layout.boxes() else { panic!("expected three blocks and two spans"); };
    assert_eq!((block.x, block.width, block.height), (0.125, 5., 12.));
    assert_eq!((outer.x, outer.y, outer.width, outer.height), (0.125, 0., 5., 12.));
    let rects = layout.client_rects(outer.node);
    assert_eq!(rects.len(), 3);
    for (rect, (x, y, width)) in rects.iter().zip([(3.125, 0., 2.), (0.125, 4., 5.), (0.125, 8., 2.)]) {
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (x, y, width, 4.));
    }
    assert_eq!(layout.client_rects(inner.node), &[*inner]);
    assert_eq!((inner.x, inner.y, inner.width, inner.height), (0.125, 4., 5., 4.));
    assert_eq!(layout.client_rects(block.node), &[*block]);
    assert!(layout.client_rects(u64::MAX).is_empty());
    for (model, rect) in layout.models().zip(layout.boxes()).skip(3) {
        assert_eq!(model.node, rect.node);
        assert_eq!((model.content, model.padding, model.margin), (model.border, model.border, model.border));
        let b = model.border;
        assert_eq!((b.x, b.y, b.width, b.height), (rect.x, rect.y, rect.width, rect.height));
    }
}

#[test]
fn empty_and_collapsed_inlines_share_the_line_only_when_one_exists() {
    let cx = Context::new(16 << 20, false).unwrap();
    for (text, expected) in [
        ("<span></span> <span> </span>", &[(0., 0., 0., 0.), (0., 0., 0., 0.)][..]),
        ("a<span>   </span><span> </span>b<span></span>", &[(2., 0., 1., 4.), (3., 0., 0., 4.), (5., 0., 0., 4.)]),
        ("f<span>i</span>", &[(2., 0., 0., 4.)]),
        ("a<span><br><br></span>b", &[(0., 4., 0., 4.), (2., 0., 0., 4.), (0., 4., 0., 4.)]),
        ("a<span><br>b</span>", &[(0., 4., 2., 4.), (2., 0., 0., 4.)]),
    ] {
        let html = format!("<body style='margin:0'>{text}");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
        assert_eq!(layout.boxes().len(), expected.len() + 2, "{text}");
        for (rect, bounds) in layout.boxes()[2..].iter().zip(expected) {
            assert_eq!((rect.x, rect.y, rect.width, rect.height), *bounds, "{text}");
            if rect.width == 0. { assert!(!rect.intersects_pixel(rect.x - 0.5, rect.y)); }
        }
    }
}

#[test]
fn inspector_keeps_source_runs_separate_from_client_and_hit_rectangles() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='width:8px;padding:1px;border:1px solid'>\
        <span>a <span>b</span><span></span> a</span></div>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let view = Viewport { width: 12, ..VIEW };
    let layout = page.layout_with_text(view, &mut Face::default()).unwrap();
    let [_, _, block, outer, inner, empty] = layout.boxes() else { panic!("expected six elements"); };
    assert_eq!(layout.content_quads(block.node), &[*block]);
    assert_eq!(layout.inspector_bounds(block.node), Some(Rect { x: 0., y: 0., width: 12., height: 8. }));
    assert_eq!(layout.client_rects(outer.node), &[*outer]);
    let runs = layout.content_quads(outer.node);
    let [a, b, caret, last] = runs else { panic!("expected four runs, got {runs:?}"); };
    assert_eq!((a.node, b.node, caret.node, last.node), (outer.node + 1, inner.node + 1, empty.node, empty.node + 1));
    for (rect, (x, width)) in runs.iter().zip([(2., 3.), (5., 2.), (7., 0.), (7., 3.)]) {
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (x, 2., width, 4.));
        assert_eq!(layout.content_quads(rect.node), &[*rect]);
    }
    assert_eq!(layout.content_quads(inner.node), &[*b]);
    assert_eq!(layout.inspector_bounds(outer.node), Some(Rect { x: 2., y: 2., width: 8., height: 4. }));
    assert!(layout.client_rects(b.node).is_empty());
    assert_eq!(layout.hit_regions().find(|r| r.intersects_pixel(5., 2.)).map(|r| r.node), Some(inner.node));
    assert!(layout.content_quads(u64::MAX).is_empty());
    assert_eq!(layout.inspector_bounds(u64::MAX), None);
}

#[test]
fn inspector_includes_breaks_in_the_union_and_wrapped_text_in_source_order() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0;width:2px'><span>a b<br><br></span>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
    let [_, _, span, br, last] = layout.boxes() else { panic!("expected five elements"); };
    let runs = layout.content_quads(span.node);
    assert_eq!(runs.len(), 4);
    assert_eq!(layout.content_quads(span.node + 1), &runs[..2]);
    assert_eq!(layout.content_quads(br.node), &[*br]);
    assert_eq!(layout.content_quads(last.node), &[*last]);
    for (rect, (x, y, width)) in runs.iter().zip([(0., 0., 2.), (0., 4., 2.), (2., 4., 0.), (0., 8., 0.)]) {
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (x, y, width, 4.));
    }
    assert_eq!(layout.inspector_bounds(span.node), Some(Rect { x: 0., y: 0., width: 2., height: 12. }));
    assert_eq!(layout.inspector_bounds(span.node + 1), Some(Rect { x: 0., y: 0., width: 2., height: 8. }));
    assert_eq!(layout.client_rects(span.node).len(), 3);
    assert_eq!(span.height, 8.);
}

#[test]
fn inspector_distinguishes_empty_inlines_from_omitted_descendants_and_ligatures() {
    const HIDDEN: &str = "<span style='display:none'>b</span>";
    let cx = Context::new(16 << 20, false).unwrap();
    for (child, count) in [
        ("", 1), ("<span></span>", 1), ("<!--comment-->", 0),
        (HIDDEN, 0), (" ", 0), ("<span> </span>", 0),
    ] {
        let html = format!("<body style='margin:0'>a<span>{child}</span>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
        let span = layout.boxes()[2];
        assert_eq!(layout.content_quads(span.node).len(), count, "{child}");
        assert_eq!(layout.inspector_bounds(span.node), Some(Rect { x: 2., y: 0., width: 0., height: 4. }));
        if child == HIDDEN {
            for node in [span.node + 1, span.node + 2] {
                assert!(layout.content_quads(node).is_empty());
                assert_eq!(layout.inspector_bounds(node), None);
            }
        }
    }
    let html = b"<body style='margin:0'><span>f<span>i</span></span>";
    let mut page = Page::load(&cx, "/", html, &mut Local).unwrap();
    let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
    let [_, _, outer, inner] = layout.boxes() else { panic!("expected four elements"); };
    let [f, i] = layout.content_quads(outer.node) else { panic!("expected split ligature"); };
    assert_eq!((f.x, f.width, i.x, i.width), (0., 2., 2., 0.));
    assert_eq!(layout.content_quads(inner.node), &[*i]);
    assert_eq!(layout.content_quads(inner.node + 1), &[*i]);
}

#[test]
fn inspector_carets_stay_before_soft_wraps_and_follow_forced_breaks() {
    let cx = Context::new(16 << 20, false).unwrap();
    for (markup, count, x, y, height) in [
        ("a<span></span> b", 1, 2., 0., 4.),
        ("a <span></span>b", 1, 2., 0., 4.),
        ("a<span> </span>b", 0, 2., 0., 4.),
        ("a<br><span></span>b", 1, 0., 4., 4.),
        ("a<br><span></span>", 1, 0., 4., 0.),
    ] {
        let html = format!("<body style='width:3px;margin:0'>{markup}");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let layout = page.layout_with_text(VIEW, &mut Face::default()).unwrap();
        let span = layout.boxes().last().unwrap();
        assert_eq!(layout.content_quads(span.node).len(), count, "{markup}");
        assert_eq!(layout.inspector_bounds(span.node), Some(Rect { x, y, width: 0., height }), "{markup}");
    }
}

#[test]
fn nested_inspector_queries_share_their_leaf_storage() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = format!("<body>{}{}{}", "<span>".repeat(256), "<span></span>".repeat(512), "</span>".repeat(256));
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
    let layout = page.layout_with_text(Viewport { width: 80, height: 60, scale: 1 }, &mut Face::default()).unwrap();
    let spans = &layout.boxes()[2..];
    let leaves = layout.content_quads(spans[0].node);
    assert_eq!(leaves, &spans[256..]);
    assert_eq!(leaves.len(), 512);
    for ancestor in &spans[..256] {
        assert!(std::ptr::eq(layout.content_quads(ancestor.node), leaves));
    }
}

#[test]
fn fragment_budget_is_shared_by_nested_spans_and_paragraphs() {
    let cx = Context::new(32 << 20, false).unwrap();
    let block = format!("<div>{}{}{}</div>", "<span>".repeat(1024), "<br>".repeat(32), "</span>".repeat(1024));
    let html = format!("<body>{block}{block}");
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
    let view = Viewport { width: 800, height: 600, scale: 1 };
    assert_eq!(page.layout_with_text(view, &mut Face::default()).unwrap_err(), Error::Limit);
}
