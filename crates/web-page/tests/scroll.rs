//! Desktop layout controls at device scale one. Geometry is document-relative.

use js_engine::{Buf, Context, Stop, TerminationFlag};
use web_css::Styles;
use web_dom::{Error, Result};
use web_layout::{Extent, Font, Glyph, Layout, Metrics};
use web_page::{Answer, Destination, Error as PageError, FormResponse, Host, Page, Resource, Viewport};
use web_paint::{Mask, Masks, Offset};
use web_protocol::{Rect, decode_rects, encode_rects};

fn measure(cx: &Context, html: &str, width: u32, height: u32) -> Result<Layout> {
    let tree = web_html::parse(cx, html.as_bytes())?;
    web_layout::scroll_layout(&tree, &mut Styles::default(), width, height, None, || Ok(()))
}

fn dimensions(layout: &Layout) -> [u32; 4] {
    let Extent { client_width, client_height, content_width, content_height } = layout.extent();
    [client_width, client_height, content_width, content_height]
}

#[test]
fn hydrogen_desktop_controls_reserve_classic_bars_and_keep_document_coordinates() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    for ([before, height, after, width, margin], expected) in [
        ([0, 930, 0, 10, 0], [785, 600, 785, 930]),
        ([708, 52, 360, 100, 8], [785, 600, 785, 1136]),
        ([580, 20, 0, 40, 0], [800, 600, 800, 600]),
        ([50, 620, 622, 810, 0], [785, 585, 810, 1292]),
        ([50, 600, 622, 800, 0], [785, 585, 800, 1272]),
        ([0, 50, 0, 800, 0], [800, 600, 800, 600]),
        ([1, 600, 0, 0, 0], [785, 600, 785, 601]),
        ([0, 598, 0, 10, 8], [785, 600, 785, 614]),
    ] {
        let html = format!("<!doctype html><body style='margin:{margin}px'><div style='height:{before}px'></div>\
            <div style='height:{height}px;width:{width}px'></div><div style='height:{after}px'></div>");
        let layout = measure(&cx, &html, 800, 600)?;
        assert_eq!(dimensions(&layout), expected, "{html}");
        let boxes = layout.boxes();
        assert_eq!(boxes[0].width, f64::from(expected[0]));
        assert_eq!(boxes[1].width, f64::from(expected[0]) - f64::from(margin * 2));
        let target = boxes[3];
        assert_eq!([target.x, target.y, target.width, target.height], [margin, margin + before, width, height].map(f64::from));
        assert_eq!(layout.client_rects(target.node), [target]);
    }
    Ok(())
}

#[test]
fn fractional_edges_round_after_placement_and_empty_boxes_do_not_contribute() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    for (style, expected) in [
        ("width:120px;height:0", [100, 80, 100, 80]),
        ("width:120px;height:.01px", [100, 80, 100, 80]),
        ("width:120px;height:.02px", [100, 65, 120, 65]),
        ("height:80.49px", [100, 80, 100, 80]),
        ("height:80.5px", [85, 80, 85, 81]),
        ("margin-left:.25px;width:100.25px;height:1px", [100, 65, 101, 65]),
        ("width:120px;height:10px;margin-top:-20px", [100, 80, 100, 80]),
        ("width:120px;height:120px;margin:0 10px 5px 0", [85, 65, 120, 125]),
        ("width:0;height:0;margin:140px", [85, 80, 85, 140]),
        ("width:100%;padding-top:85%", [85, 80, 85, 80]),
    ] {
        let html = format!("<!doctype html><body style='margin:0'><div style='{style}'></div>");
        assert_eq!(dimensions(&measure(&cx, &html, 100, 80)?), expected, "{style}");
    }
    Ok(())
}

#[test]
fn nested_overflow_propagates_through_fixed_height_ancestors_and_the_root_margin() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let nested = "<!doctype html><body style='margin:0;height:20px'><section style='height:10px'>\
        <div style='width:200px;height:100px;margin-bottom:10px'></div></section>";
    let layout = measure(&cx, nested, 100, 80)?;
    assert_eq!(dimensions(&layout), [85, 65, 200, 100]);
    assert_eq!(layout.boxes()[0].height, 20.);
    let empty = nested.replace("width:200px", "width:0");
    assert_eq!(dimensions(&measure(&cx, &empty, 100, 80)?), [100, 80, 100, 80]);
    let root = "<!doctype html><html style='margin-right:10px;margin-bottom:8px;width:100px'>\
        <body style='margin:0'><div style='height:100px'></div>";
    assert_eq!(dimensions(&measure(&cx, root, 100, 80)?), [85, 65, 110, 108]);
    Ok(())
}

#[test]
fn viewport_units_and_percentages_use_different_bases_after_feedback() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<!doctype html><html style='height:100%'><body style='margin:0;height:100%'>\
        <div style='width:120px;height:100%'></div>";
    let layout = measure(&cx, html, 100, 80)?;
    assert_eq!(dimensions(&layout), [100, 65, 120, 65]);
    assert_eq!(layout.boxes()[2].height, 65.);
    let full = html.replace("120px;height:100%", "120px;height:100vh");
    let layout = measure(&cx, &full, 100, 80)?;
    assert_eq!(dimensions(&layout), [85, 65, 120, 80]);
    assert_eq!(layout.boxes()[2].height, 80.);
    let wide = html.replace("120px;height:100%", "100vw;height:100px");
    assert_eq!(dimensions(&measure(&cx, &wide, 100, 80)?), [85, 65, 100, 100]);
    Ok(())
}

#[test]
fn tiny_clients_saturate_without_losing_document_geometry() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<!doctype html><body style='margin:0'><div style='width:100px;height:100px'></div>";
    for (w, h, expected) in [
        (1, 1, [0, 0, 100, 100]), (10, 4, [0, 0, 100, 100]), (15, 15, [0, 0, 100, 100]),
        (16, 16, [1, 1, 100, 100]), (80, 14, [65, 0, 100, 100]), (14, 80, [0, 65, 100, 100]),
    ] {
        assert_eq!(dimensions(&measure(&cx, html, w, h)?), expected);
    }
    let auto = html.replace("width:100px;", "");
    assert_eq!(dimensions(&measure(&cx, &auto, 10, 50)?), [0, 35, 0, 35]);
    assert_eq!(dimensions(&measure(&cx, &auto, 15, 15)?), [0, 15, 0, 15]);
    for (w, h) in [(0, 1), (1, 0), (1, u32::MAX)] {
        assert_eq!(measure(&cx, html, w, h).unwrap_err(), Error::Limit);
    }
    Ok(())
}

struct Face {
    stop: Option<TerminationFlag>,
    calls: usize,
}

impl Font for Face {
    fn metrics(&self) -> Result<Metrics> {
        Ok(Metrics { baseline: 8., line_height: 10., space_advance: 2. })
    }

    fn shape(&mut self, _: &str) -> Result<&[Glyph]> {
        self.calls += 1;
        if let Some(flag) = &self.stop { flag.request(); }
        Ok(&[Glyph { id: 1, advance: 12., x_offset: 0.25, y_offset: 0. }])
    }
}

#[test]
fn paragraph_rewrap_moves_glyphs_and_fragments_together() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><body style='margin:0'><div style='height:30px'></div><div><span>a b</span></div>";
    let tree = web_html::parse(&cx, html)?;
    let mut styles = Styles::default();
    let mut face = Face { stop: None, calls: 0 };
    let layout = web_layout::scroll_layout(&tree, &mut styles, 32, 35, Some(&mut face), || Ok(()))?;
    assert_eq!(dimensions(&layout), [17, 35, 17, 50]);
    assert_eq!(layout.glyphs().len(), 2);
    assert_eq!((layout.glyphs()[1].x, layout.glyphs()[1].y), (0.25, 48.));
    let span = layout.boxes().last().unwrap();
    assert_eq!((span.x, span.y, span.width, span.height), (0., 30., 12., 20.));
    assert_eq!(layout.client_rects(span.node).len(), 2);
    assert_eq!(layout.client_rects(span.node)[1].y, 40.);
    assert!(face.calls <= 6);

    let fixed = web_html::parse(&cx, b"<body style='margin:0;height:1px'>a")?;
    let text = web_layout::scroll_layout(&fixed, &mut styles, 10, 40, Some(&mut face), || Ok(()))?;
    assert_eq!(dimensions(&text), [10, 25, 12, 25]);
    assert!(matches!(web_layout::layout_with_font(&tree, &mut styles, 32, 35, &mut face),
        Err(Error::Unsupported("viewport scrollbars"))));
    Ok(())
}

#[test]
fn shaping_cancellation_and_excessive_geometry_discard_the_update() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_html::parse(&cx, b"<body style='margin:0'>a b")?;
    let mut face = Face { stop: Some(cx.termination_flag()), calls: 0 };
    let result = web_layout::scroll_layout(&tree, &mut Styles::default(), 10, 25, Some(&mut face),
        || cx.poll().map_err(|_| Error::Limit));
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert_eq!(result.unwrap_err(), Error::Limit);
    assert_eq!(face.calls, 1);

    let html = "<div style='height:1000000px'></div>".repeat(17);
    assert_eq!(measure(&cx, &html, 100, 20).unwrap_err(), Error::Limit);
    Ok(())
}

#[test]
fn feedback_passes_share_the_fragment_budget() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = format!("<body style='margin:0'>{}{}{}",
        "<span>".repeat(1024), "<br>".repeat(33), "</span>".repeat(1024));
    let tree = web_html::parse(&cx, html.as_bytes())?;
    let mut styles = Styles::default();
    let mut face = Face { stop: None, calls: 0 };
    let fits = web_layout::scroll_layout(&tree, &mut styles, 100, 400, Some(&mut face), || Ok(()))?;
    assert!(fits.fragments().len() > 32 << 10);
    let reflow = web_layout::scroll_layout(&tree, &mut styles, 100, 100, Some(&mut face), || Ok(()));
    assert_eq!(reflow.unwrap_err(), Error::Limit);
    Ok(())
}

fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let i = 4 * (y * width + x);
    frame[i..i + 4].try_into().unwrap()
}

const TRACK: [u8; 4] = [252,252,252,255];
const INK: [u8; 4] = [139,139,139,255];

#[test]
fn hydrogen_scrollbar_travel_and_end_caps_match_at_both_ends_and_midway() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    // Measured first and last thumb pixels, inclusive, on each rail.
    for (width, height, vertical, horizontal) in [
        (10, 930, Some([(18,381),(118,481),(218,581)]), None),
        (1111, 25, None, Some([(18,567),(124,673),(232,781)])),
        (1000, 2000, Some([(18,178),(211,371),(406,566)]), Some([(18,605),(98,685),(179,766)])),
        (40, 900000, Some([(18,34),(291,307),(565,581)]), None),
    ] {
        let html = format!("<body style='margin:0'><div style='background:red;width:{width}px;height:{height}px'></div>");
        let layout = measure(&cx, &html, 800, 600)?;
        let [w, h, content_w, content_h] = dimensions(&layout);
        let original = layout.boxes()[2];
        for step in [0, 1, 2, 0] {
            let offset = Offset { x: (content_w - w) * step / 2, y: (content_h - h) * step / 2 };
            let bytes = web_paint::paint_scrolled(&layout, 800, 600, offset, None, || Ok(()))?;
            let frame = bytes.as_slice();
            assert_eq!(frame.len(), 800 * 600 * 4);
            if let Some(ranges) = vertical {
                let (first, last) = ranges[step as usize];
                assert_eq!(pixel(frame, 800, 792, 6), INK);
                assert_eq!(pixel(frame, 800, 792, h as usize - 8), INK);
                for y in 18..h as usize - 18 {
                    let p = pixel(frame, 800, 792, y);
                    assert_eq!(p != TRACK, (first..=last).contains(&y), "vertical {y}");
                }
                assert_eq!(pixel(frame, 800, 792, first), [142,142,142,255]);
                assert_eq!(pixel(frame, 800, 788, last - 1), [249,249,249,255]);
            }
            if let Some(ranges) = horizontal {
                let (first, last) = ranges[step as usize];
                assert_eq!(pixel(frame, 800, 5, 592), INK);
                assert_eq!(pixel(frame, 800, w as usize - 7, 592), INK);
                for x in 18..w as usize - 18 {
                    let p = pixel(frame, 800, x, 592);
                    assert_eq!(p != TRACK, (first..=last).contains(&x), "horizontal {x}");
                }
                assert_eq!(pixel(frame, 800, first, 592), [142,142,142,255]);
                assert_eq!(pixel(frame, 800, last, 592), [145,145,145,255]);
            }
            assert_eq!(pixel(frame, 800, 799, 599), TRACK);
            assert_eq!(layout.boxes()[2], original);
        }
    }
    Ok(())
}

#[test]
fn clips_content_and_translates_borders_and_background_insets_together() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let layout = measure(&cx, "<body style='margin:0;background:green'>\
        <div style='background:red;background-clip:content-box;padding:3px;border:2px solid blue;\
        width:120px;height:100px'></div>", 100, 80)?;
    assert_eq!(dimensions(&layout), [85,65,130,110]);
    for distance in [0, 23, 45, 0] {
        let offset = Offset { x: distance, y: distance };
        let frame = web_paint::paint_scrolled(&layout, 100, 80, offset, None, || Ok(()))?;
        for y in 0..65 {
            for x in 0..85 {
                let dx = x + distance as usize;
                let dy = y + distance as usize;
                let edge = dx.min(129 - dx).min(dy).min(109 - dy);
                let color = match edge {
                    0..=1 => [0,0,255,255],
                    2..=4 => [0,128,0,255],
                    _ => [255,0,0,255],
                };
                assert_eq!(pixel(frame.as_slice(), 100, x, y), color, "{x}, {y}");
            }
        }
        assert_eq!(pixel(frame.as_slice(), 100, 85, 10), TRACK);
        assert_eq!(pixel(frame.as_slice(), 100, 10, 65), TRACK);
    }
    for (w, h, x, y) in [(100,80,46,0), (100,80,0,46), (101,80,0,0), (100,79,0,0)] {
        let result = web_paint::paint_scrolled(&layout, w, h, Offset { x, y }, None, || Ok(()));
        assert_eq!(result.unwrap_err(), Error::Limit);
    }
    assert!(matches!(web_paint::paint(&layout, 100, 80, 1), Err(Error::Unsupported(_))));
    let mut face = Face { stop: None, calls: 0 };
    assert!(matches!(web_paint::paint_with_masks(&layout, 100, 80, 1, &mut face), Err(Error::Unsupported(_))));
    Ok(())
}

impl Masks for Face {
    fn mask(&mut self, id: u32, quarter_x: u8) -> Result<Mask<'_>> {
        assert_eq!((id, quarter_x), (1, 1));
        if let Some(flag) = &self.stop { flag.request(); }
        Ok(Mask { left: -1, top: -2, width: 4, height: 3, coverage: &[255; 12] })
    }
}

#[test]
fn glyph_offsets_preserve_the_quarter_pixel_origin_and_cancellation() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='width:180px;height:180px;padding:60px 0 0 85px'>a</div>";
    let tree = web_html::parse(&cx, html)?;
    let mut face = Face { stop: None, calls: 0 };
    let layout = web_layout::scroll_layout(&tree, &mut Styles::default(), 100, 80, Some(&mut face), || Ok(()))?;
    let origin = layout.glyphs()[0];
    assert_eq!((origin.x, origin.y), (85.25, 68.));
    for (x,y) in [(0,2),(85,67),(30,31),(0,2)] {
        let frame = web_paint::paint_scrolled(&layout, 100, 80, Offset { x, y }, Some(&mut face), || Ok(()))?;
        for row in 0..65 {
            for col in 0..85 {
                let ink = (84..88).contains(&(col + x)) && (66..69).contains(&(row + y));
                let color = if ink { [0,0,0,255] } else { [255; 4] };
                assert_eq!(pixel(frame.as_slice(), 100, col as usize, row as usize), color);
            }
        }
        assert_eq!(pixel(frame.as_slice(), 100, 85, 64), TRACK);
        assert_eq!(pixel(frame.as_slice(), 100, 84, 65), TRACK);
        assert_eq!(layout.glyphs(), [origin]);
    }
    face.stop = Some(cx.termination_flag());
    let cancelled = web_paint::paint_scrolled(&layout, 100, 80, Offset::default(), Some(&mut face),
        || cx.poll().map_err(|_| Error::Limit));
    assert_eq!(cancelled.unwrap_err(), Error::Limit);
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    Ok(())
}

#[test]
fn compressed_tracks_clip_at_the_viewport_and_keep_the_corner_clear() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<body style='margin:0'><div style='background:red;width:1000px;height:1000px'></div>";
    for (w,h) in [(1,1),(10,10),(10,80),(80,14),(20,20),(40,40),(57,57),(70,70)] {
        let layout = measure(&cx, html, w, h)?;
        let [cw,ch,_,_] = dimensions(&layout);
        for offset in [Offset::default(), Offset { x: 1000 - cw, y: 1000 - ch }] {
            let bytes = web_paint::paint_scrolled(&layout, w, h, offset, None, || Ok(()))?;
            let frame = bytes.as_slice();
            assert_eq!(frame.len(), (w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let p = pixel(frame, w as usize, x as usize, y as usize);
                    if x < cw && y < ch { assert_eq!(p, [255,0,0,255]); }
                    else if x >= cw && y >= ch { assert_eq!(p, TRACK); }
                    else { assert_eq!(p, [p[0], p[0], p[0], 255]); }
                }
            }
            if w == 20 {
                assert_eq!(pixel(frame, 20, 12, 2), INK);
                assert_eq!(pixel(frame, 20, 2, 12), INK);
            }
        }
    }
    Ok(())
}

struct Offline;

impl Host for Offline {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: Destination) -> std::result::Result<Resource<Self::Bytes>, PageError> {
        panic!("unexpected load")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> std::result::Result<FormResponse, PageError> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> std::result::Result<(), PageError> {
        panic!("unexpected publication")
    }

    fn present(&mut self, _: Answer<'_>) -> std::result::Result<(), PageError> {
        panic!("unexpected presentation")
    }
}

fn units(value: &str) -> Buf<u16> {
    let mut text = Buf::new();
    for unit in value.encode_utf16() { text.push(unit); }
    text
}

const DESKTOP: Viewport = Viewport { width: 800, height: 600, scale: 1 };

#[test]
fn hydrogen_reveal_centers_disjoint_targets_and_keeps_overlapping_intervals_nearby() {
    let cx = Context::new(32 << 20, false).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    for (height, offsets) in [
        (52, &[(0,726), (400,726), (401,452), (499,499), (1051,1000), (1052,726)][..]),
        (600, &[(0,1000), (1000,1000), (1100,1000)]),
        (620, &[(0,1010), (401,1000), (1010,1010), (1619,1020), (1620,1010)]),
        (1600, &[(0,1500), (700,1000), (1620,1620), (2800,1500)]),
        (0, &[(0,701), (401,401), (1000,1000), (1001,701)]),
    ] {
        let html = format!("<!doctype html><body style='margin:0'><div style='height:1000px'></div>\
            <div id=t style='height:{height}px;width:10px'></div><div style='height:1800px'></div>\
            <div id=hidden style='display:none'></div>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline).unwrap();
        let target = page.query_selector(0, units("#t").as_slice()).unwrap().unwrap().get();
        let hidden = page.query_selector(0, units("#hidden").as_slice()).unwrap().unwrap().get();
        for &(start, expected) in offsets {
            page.scroll(DESKTOP, &mut face, 0, start).unwrap();
            let m = page.reveal(DESKTOP, &mut face, target).unwrap();
            assert_eq!((m.x, m.y), (0, expected), "height {height}, initial {start}");
        }
        let last = page.viewport(DESKTOP, &mut face).unwrap();
        assert!(matches!(page.reveal(DESKTOP, &mut face, hidden), Err(PageError::Failed(_))));
        assert!(page.client_rects(DESKTOP, &mut face, hidden).unwrap().as_slice().is_empty());
        assert_eq!(page.viewport(DESKTOP, &mut face).unwrap(), last);
    }
}

#[test]
fn horizontal_and_vertical_reveal_use_the_same_client_as_boxes_hits_and_pixels() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<!doctype html><body style='margin:0'><div style='height:1000px'></div>\
        <div id=t style='height:50px;width:52px;margin-left:1000px;background:red'></div>\
        <div style='height:1800px;width:3000px'></div>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let target = page.query_selector(0, units("#t").as_slice()).unwrap().unwrap();
    for (start, expected) in [(0,634), (215,634), (216,267), (268,268), (1000,1000)] {
        page.scroll(DESKTOP, &mut face, start, 0).unwrap();
        let m = page.reveal(DESKTOP, &mut face, target.get()).unwrap();
        assert_eq!((m.x, m.y, m.client_width, m.client_height), (expected,733,785,585));
        let rects = page.client_rects(DESKTOP, &mut face, target.get()).unwrap();
        let rect = rects.as_slice()[0];
        assert_eq!((rect.x, rect.y), (1000. - f64::from(expected), 267.));
        let boxes = page.boxes(DESKTOP, &mut face).unwrap();
        let model = boxes.as_slice().iter().find(|b| b.node == target.get()).unwrap();
        assert_eq!(model.border, rect);
        assert_eq!(model.content, rect);
        assert_eq!(model.padding, rect);
        assert_eq!(model.margin.x, -f64::from(expected));
        assert_eq!(page.hit_test(DESKTOP, &mut face, rect.x, rect.y).unwrap(), Some(target));
        assert_eq!(page.hit_test(DESKTOP, &mut face, 785., rect.y).unwrap(), None);
        assert_eq!(page.hit_test(DESKTOP, &mut face, rect.x, 585.).unwrap(), None);
    }
    let pixels = page.render(DESKTOP).unwrap();
    assert_eq!(pixel(pixels.as_slice(), 800, 0, 267), [255, 0, 0, 255]);
    assert_eq!(pixel(pixels.as_slice(), 800, 52, 267), [255; 4]);
}

#[test]
fn scroll_reuses_layout_across_adapters_and_clamps_after_resize_and_script() {
    let cx = Context::new(32 << 20, false).unwrap();
    let view = Viewport { width: 100, height: 80, scale: 1 };
    let html = b"<!doctype html><style>#short div{display:none}</style><body style='margin:0'>\
        <div style='height:180px'></div><p style='margin:0'>a</p>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut first = Face { stop: None, calls: 0 };
    assert_eq!(page.viewport(view, &mut first).unwrap().content_height, 190);
    assert!(first.calls > 0);
    let mut face = Face { stop: None, calls: 0 };
    let m = page.scroll(view, &mut face, 900, 900).unwrap();
    assert_eq!((m.x, m.y), (0,110));
    let pixels = page.render_with_text(view, &mut face).unwrap();
    assert_eq!(pixel(pixels.as_slice(), 100, 1, 77), [0,0,0,255]);
    assert_eq!(page.boxes(view, &mut face).unwrap().as_slice()[0].border.y, -110.);
    assert_eq!(face.calls, 0);
    let larger = Viewport { height: 150, ..view };
    assert_eq!(page.viewport(larger, &mut face).unwrap().y, 40);
    assert!(face.calls > 0);
    page.evaluate(units("document.body.id='short'").as_slice()).unwrap();
    let updated = page.viewport(larger, &mut face).unwrap();
    assert_eq!((updated.y, updated.content_height), (0,150));
    page.evaluate(units("document.body.id=''").as_slice()).unwrap();
    page.scroll(view, &mut face, 0, 99).unwrap();
    let mut replacement = Page::load(&cx, "/", html, &mut Offline).unwrap();
    assert_eq!(replacement.viewport(view, &mut face).unwrap().y, 0);
    assert_eq!(page.viewport(view, &mut face).unwrap().y, 99);
    cx.termination_flag().request();
    assert_eq!(page.scroll(view, &mut face, 0, 2), Err(PageError::Interrupted));
    assert_eq!(page.viewport(view, &mut face).unwrap().y, 99);
    assert_eq!(page.scroll(view, &mut face, u32::MAX, 0), Err(PageError::Limit));
    let scaled = Viewport { scale: 2, ..view };
    assert!(matches!(page.viewport(scaled, &mut face), Err(PageError::Unsupported(_))));
}

const SMALL: Viewport = Viewport { width: 100, height: 80, scale: 1 };

#[test]
fn hydrogen_first_full_capture_uses_the_document_extent_and_excludes_bars() {
    let cx = Context::new(32 << 20, false).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    for (w, h, width, height) in [
        (40,10,100,80), (100,80,100,80), (80,135,85,135),
        (180,100,180,100), (100,120,100,120), (140,10,140,65),
    ] {
        let html = format!("<!doctype html><body style='margin:0'>\
            <div style='width:{w}px;height:{h}px;background:tomato'></div>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline).unwrap();
        let start = page.viewport(SMALL, &mut face).unwrap();
        assert_eq!((start.content_width, start.content_height), (width, height));
        let capture = page.capture_with_text(SMALL, &mut face, width, height).unwrap();
        assert_eq!(capture.as_slice().len(), (width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let expected = if x < w && y < h { [255,99,71,255] } else { [255; 4] };
                assert_eq!(pixel(capture.as_slice(), width as usize, x as usize, y as usize), expected);
            }
        }
        let end = page.scroll(SMALL, &mut face, 300, 300).unwrap();
        let screen = page.render_with_text(SMALL, &mut face).unwrap();
        let again = page.capture_with_text(SMALL, &mut face, width, height).unwrap();
        assert_eq!(again.as_slice(), capture.as_slice());
        assert_eq!(page.viewport(SMALL, &mut face).unwrap(), end);
        assert_eq!(page.render_with_text(SMALL, &mut face).unwrap().as_slice(), screen.as_slice());
    }
}

#[test]
fn capture_reuses_layout_and_clips_glyphs_at_the_document_origin() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div>a</div><div style='width:100%;height:100vh;background:red'></div><div>b</div>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let end = page.scroll(SMALL, &mut face, 50, 50).unwrap();
    assert_eq!((end.content_width, end.content_height, end.y), (85, 100, 20));
    let calls = face.calls;
    let bytes = page.capture_with_text(SMALL, &mut face, 85, 100).unwrap();
    assert_eq!(face.calls, calls);
    for y in 0..100 {
        for x in 0..85 {
            let color = if (10..90).contains(&y) { [255,0,0,255] }
                else if x < 3 && ((6..9).contains(&y) || (96..99).contains(&y)) { [0,0,0,255] }
                else { [255; 4] };
            assert_eq!(pixel(bytes.as_slice(), 85, x, y), color, "{x} {y}");
        }
    }
    face.stop = Some(cx.termination_flag());
    assert_eq!(page.capture_with_text(SMALL, &mut face, 85, 100).unwrap_err(), PageError::Interrupted);
    assert_eq!(face.calls, calls);
    assert_eq!(page.viewport(SMALL, &mut face).unwrap(), end);
}

#[test]
fn capture_rejects_stale_geometry_without_clamping_the_saved_offset() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<style>#short div{display:none} #blue div{background:blue}</style>\
        <body style='margin:0'><div style='height:180px'></div>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let end = page.scroll(SMALL, &mut face, 0, 100).unwrap();
    for (view, width, height) in [(DESKTOP, 800, 600), (SMALL, 84, 180), (SMALL, 85, 179)] {
        assert!(matches!(page.capture_with_text(view, &mut face, width, height), Err(PageError::Failed(_))));
    }
    page.evaluate(units("document.body.id='short'").as_slice()).unwrap();
    assert!(matches!(page.capture_with_text(SMALL, &mut face, 85, 180), Err(PageError::Failed(_))));
    page.evaluate(units("document.body.id='blue'").as_slice()).unwrap();
    let fresh = page.capture_with_text(SMALL, &mut face, 85, 180).unwrap();
    assert_eq!(pixel(fresh.as_slice(), 85, 84, 179), [0,0,255,255]);
    assert_eq!(page.viewport(SMALL, &mut face).unwrap(), end);
    assert_eq!(end.y, 100);
}

#[test]
fn capture_bounds_viewport_and_surface_independently() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='width:1024px;height:2048px'></div>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let limit = web_protocol::MAX_PIXELS;
    for (width, height) in [(0,1), (1,0), (limit as u32 + 1,1), (65536,65536), (u32::MAX,u32::MAX)] {
        let bad = Viewport { width, height, scale: 1 };
        assert_eq!(page.capture_with_text(bad, &mut face, 1024, 2048).unwrap_err(), PageError::Limit);
        assert_eq!(page.capture_with_text(SMALL, &mut face, width, height).unwrap_err(), PageError::Limit);
    }
    let scaled = Viewport { scale: 2, ..SMALL };
    assert!(matches!(page.capture_with_text(scaled, &mut face, 1024, 2048), Err(PageError::Unsupported(_))));
    let frame = page.capture_with_text(SMALL, &mut face, 1024, 2048).unwrap();
    assert_eq!(frame.as_slice().len(), 4 * limit);
    let oversized = measure(&cx, "<div style='width:1024px;height:2049px'></div>", 100, 80).unwrap();
    assert_eq!(web_paint::paint_content(&oversized, None, || Ok(())).unwrap_err(), Error::Limit);
}

fn check(page: &Page<'_>, script: &str) {
    assert_eq!(page.evaluate(units(script).as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

const OVERFLOW: &[u8] = b"<style>#short div{display:none}</style><body style='margin:0'>\
    <div style='width:200px;height:240px'></div>";

#[test]
fn window_scroll_descriptors_and_replacement_follow_hydrogen() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut page = Page::load(&cx, "/", OVERFLOW, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    check(&page, "let descriptor = Object.getOwnPropertyDescriptor; let fake = Object.create(window); \
        function verify(key, number) { \
            let d = descriptor(window, key); \
            return d.configurable && d.enumerable && d.get.name === 'get ' + key && d.get.length === 0 && \
                d.set.name === 'set ' + key && d.set.length === 1 && d.get.call(null) === number && \
                d.get.call(undefined) === number && d.get.call(window) === number; \
        } scrollX === 0 && scrollY === 0 && pageXOffset === 0 && pageYOffset === 0");
    page.scroll(SMALL, &mut face, 15, 92).unwrap();
    for (name, value) in [("scrollX",15), ("scrollY",92), ("pageXOffset",15), ("pageYOffset",92)] {
        check(&page, &format!("verify('{name}', {value})"));
        for method in ["get", "set"] {
            for target in ["{}", "fake"] {
                check(&page, &format!("try {{ descriptor(window, '{name}').{method}.call({target}, 99); \
                    false }} catch (e) {{ e instanceof TypeError }}"));
            }
        }
    }
    check(&page, "let x = descriptor(window, 'scrollX').get; let y = descriptor(window, 'scrollY').get; \
        window.scrollX = 'override'; scrollX === 'override' && pageXOffset === 15 && x() === 15");
    check(&page, "descriptor(window, 'scrollY').set.call(null, 91) === undefined && scrollY === 91 && pageYOffset === 92");
    check(&page, "descriptor(window, 'pageXOffset').set.call(undefined, 71) === undefined && pageXOffset === 71");
    check(&page, "pageYOffset = 5; window.pageYOffset === 5");
    for name in ["scrollX", "scrollY", "pageXOffset", "pageYOffset"] {
        check(&page, &format!("descriptor(window, '{name}').writable && descriptor(window, '{name}').enumerable && \
            descriptor(window, '{name}').configurable && descriptor(window, '{name}').get === undefined"));
    }
    let m = page.viewport(SMALL, &mut face).unwrap();
    assert_eq!((m.x, m.y), (15, 92));
    page.scroll(SMALL, &mut face, 31, 117).unwrap();
    check(&page, "x() === 31 && y() === 117 && scrollX === 'override' && scrollY === 91 && pageXOffset === 71 && pageYOffset === 5");
}

#[test]
fn window_scroll_tracks_the_last_committed_layout_across_realms_and_collection() {
    let cx = Context::new(32 << 20, false).unwrap();
    let init = units("let read = () => window.scrollY; let start = read()");
    let mut page = Page::load_with_scripts(&cx, "/", OVERFLOW, &mut Offline, &[init.as_slice()]).unwrap();
    let mut other = Page::load(&cx, "/", OVERFLOW, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    page.scroll(SMALL, &mut face, 600, 600).unwrap();
    other.scroll(SMALL, &mut face, 31, 117).unwrap();
    cx.heap().collect();
    check(&page, "start === 0 && read() === 175 && self.pageYOffset === 175 && scrollX === 115 && pageXOffset === 115");
    check(&other, "scrollX === 31 && scrollY === 117");
    let larger = Viewport { width: 160, height: 160, ..SMALL };
    page.viewport(larger, &mut face).unwrap();
    check(&page, "scrollX === 55 && read() === 95");
    check(&page, "document.body.id = 'short'; read() === 95 && scrollX === 55");
    cx.termination_flag().request();
    assert_eq!(page.viewport(larger, &mut face), Err(PageError::Interrupted));
    check(&page, "read() === 95 && pageXOffset === 55");
    page.viewport(larger, &mut face).unwrap();
    check(&page, "read() === 0 && scrollX === 0");
    check(&other, "scrollX === 31 && scrollY === 117");
    other.render(Viewport { scale: 2, ..DESKTOP }).unwrap();
    check(&other, "pageXOffset === 0 && pageYOffset === 0");
}

#[test]
fn window_scroll_after_reveal_agrees_with_mouse_target_and_paint() {
    use web_protocol::{MouseAction, MouseInput};
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='height:200px'></div>\
        <div id=t style='margin-left:180px;width:40px;height:20px;background:red'></div>\
        <div style='width:300px;height:200px'></div><script>\
        let point = ''; document.getElementById('t').addEventListener('mousemove', e => {\
            point = (scrollX + e.clientX) + ',' + (scrollY + e.clientY);\
        });</script>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let target = page.query_selector(0, units("#t").as_slice()).unwrap().unwrap().get();
    let m = page.reveal(SMALL, &mut face, target).unwrap();
    let x = 181 - m.x;
    let y = 201 - m.y;
    let frame = page.render_with_text(SMALL, &mut face).unwrap();
    assert_eq!(pixel(frame.as_slice(), 100, x as usize, y as usize), [255,0,0,255]);
    let input = MouseInput::new(f64::from(x), f64::from(y), MouseAction::Move).unwrap();
    page.mouse(SMALL, &mut face, input).unwrap();
    check(&page, "point === '181,201' && scrollX === pageXOffset && scrollY === pageYOffset");
}

#[test]
fn inspector_wrapped_text_and_breaks_share_retained_viewport_coordinates() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body style='margin:0;width:200px;height:200px'><div style='width:12px'>\
        <span>a b<br><br></span></div>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let span = 5;
    let text = span + 1;
    let origin = Rect { x: 0., y: 0., width: 12., height: 30. };
    assert_eq!(page.inspector_bounds(SMALL, &mut face, span).unwrap(), Some(origin));
    let calls = face.calls;
    assert!(calls > 0);
    page.scroll(SMALL, &mut face, 5, 6).unwrap();
    let first = Rect { x: -5., y: -6., width: 12., height: 10. };
    let runs = [first, Rect { y: 4., ..first }, Rect { x: 7., y: 4., width: 0., ..first },
        Rect { y: 14., width: 0., ..first }];
    let quads = page.content_quads(SMALL, &mut face, span).unwrap();
    assert_eq!(decode_rects(&encode_rects(quads.as_slice()).unwrap()).unwrap(), runs);
    assert_eq!(page.content_quads(SMALL, &mut face, text).unwrap().as_slice(), &runs[..2]);
    assert_eq!(page.inspector_bounds(SMALL, &mut face, span).unwrap(), Some(Rect { height: 30., ..first }));
    assert_eq!(page.inspector_bounds(SMALL, &mut face, text).unwrap(), Some(Rect { height: 20., ..first }));
    assert_eq!(page.client_rects(SMALL, &mut face, span).unwrap().as_slice().len(), 3);
    assert!(page.client_rects(SMALL, &mut face, text).unwrap().as_slice().is_empty());
    assert_eq!(face.calls, calls);
}

#[test]
fn inspector_separates_empty_inline_carets_from_hidden_descendants() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body style='margin:0'>a<span></span><span><span style='display:none'>b</span></span>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let caret = Rect { x: 12., y: 0., width: 0., height: 10. };
    assert_eq!(page.content_quads(SMALL, &mut face, 5).unwrap().as_slice(), &[caret]);
    assert_eq!(page.inspector_bounds(SMALL, &mut face, 5).unwrap(), Some(caret));
    for node in [6, 7, 8] {
        let quads = page.content_quads(SMALL, &mut face, node).unwrap();
        assert!(quads.as_slice().is_empty(), "node {node}");
        let bounds = page.inspector_bounds(SMALL, &mut face, node).unwrap();
        assert_eq!(bounds, (node == 6).then_some(caret), "node {node}");
    }
}

#[test]
fn inspector_rejects_invalid_nodes_before_layout_and_honors_interruption() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<!doctype html><body><!--comment-->a";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: Some(cx.termination_flag()), calls: 0 };
    for node in [0, 1, 5, 7, u32::MAX] {
        let quads = page.content_quads(SMALL, &mut face, node);
        assert!(matches!(quads, Err(PageError::Failed(_))), "node {node}");
        let bounds = page.inspector_bounds(SMALL, &mut face, node);
        assert!(matches!(bounds, Err(PageError::Failed(_))), "node {node}");
    }
    assert_eq!(face.calls, 0);
    assert!(matches!(page.content_quads(SMALL, &mut face, 6), Err(PageError::Interrupted)));
    face.stop = None;
    let bounds = page.inspector_bounds(SMALL, &mut face, 6).unwrap();
    assert!(bounds.is_some());
    cx.termination_flag().request();
    assert_eq!(page.inspector_bounds(SMALL, &mut face, 6), Err(PageError::Interrupted));
    assert_eq!(page.inspector_bounds(SMALL, &mut face, 6).unwrap(), bounds);
}

#[test]
fn inspector_preserves_nested_inline_runs_across_a_line_wrap() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body style='margin:0;width:26px'><span>a <span>b c</span></span>";
    let mut page = Page::load(&cx, "/", html, &mut Offline).unwrap();
    let mut face = Face { stop: None, calls: 0 };
    let first = Rect { x: 0., y: 0., width: 14., height: 10. };
    let second = Rect { x: 14., width: 12., ..first };
    let last = Rect { x: 0., y: 10., ..second };
    let outer = page.content_quads(SMALL, &mut face, 4).unwrap();
    assert_eq!(outer.as_slice(), &[first, second, last]);
    for node in [6, 7] {
        let runs = page.content_quads(SMALL, &mut face, node).unwrap();
        assert_eq!(runs.as_slice(), &[second, last], "node {node}");
        let bounds = page.inspector_bounds(SMALL, &mut face, node).unwrap();
        assert_eq!(bounds, Some(Rect { width: 26., height: 20., ..first }), "node {node}");
    }
}
