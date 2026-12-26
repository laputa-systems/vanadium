//! Desktop layout controls at device scale one. Geometry is document-relative.

use js_engine::{Context, Stop, TerminationFlag};
use web_css::Styles;
use web_dom::{Error, Result};
use web_layout::{Extent, Font, Glyph, Layout, Metrics};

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
