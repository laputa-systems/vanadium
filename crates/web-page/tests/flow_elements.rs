//! Parsed HTML and cascaded normal-flow geometry for unfamiliar tag names.

use js_engine::Context;
use web_css::{Color, Styles};
use web_dom::{Error, Result};
use web_layout::{Font, Glyph, Layout, Metrics, Rect, layout, layout_with_font};

struct Face;

impl Font for Face {
    fn metrics(&self) -> Result<Metrics> {
        Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, word: &str) -> Result<&[Glyph]> {
        assert_eq!(word, "a");
        Ok(&[Glyph { id: 1, advance: 2., x_offset: 0., y_offset: 0. }])
    }
}

fn measure(cx: &Context, html: &str, sheet: &str) -> Result<Layout> {
    let tree = web_html::parse(cx, html.as_bytes())?;
    let mut styles = Styles::default();
    styles.add(sheet.as_bytes())?;
    layout_with_font(&tree, &mut styles, 800, 600, &mut Face)
}

#[test]
fn unstyled_custom_text_needs_a_font_and_shares_lines_with_ordinary_markup() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_html::parse(&cx, b"<new-tag>a <span>a</span><br><other>a</other></new-tag>")?;
    let mut styles = Styles::default();
    assert!(matches!(layout(&tree, &mut styles, 800, 600), Err(Error::Unsupported("text layout"))));
    let frame = layout_with_font(&tree, &mut styles, 800, 600, &mut Face)?;
    let [_, _, outer, span, br, other] = frame.boxes() else { panic!("expected six boxes"); };
    assert_eq!((outer.x, outer.y, outer.width, outer.height), (8., 8., 5., 8.));
    assert_eq!((span.x, span.y, br.x, br.width), (11., 8., 13., 0.));
    assert_eq!((other.x, other.y), (8., 12.));
    assert_eq!(frame.content_quads(outer.node).len(), 4);
    Ok(())
}

#[test]
fn unfamiliar_tags_share_inline_wrapping_color_hits_and_quads() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = "<body style='margin:0'><X-Wrap>a <UNLISTED><x-part>a a</x-part></UNLISTED></X-Wrap>\
        <div><novel>a</novel></div>";
    let css = "x-wrap{display:block;width:5px;color:red} x-wrap > unlisted{color:blue}";
    let frame = measure(&cx, html, css)?;
    let [_, _, block, outer, inner, div, plain] = frame.boxes() else { panic!("expected seven boxes"); };
    assert_eq!((block.width, block.height, div.y), (5., 8., 8.));
    assert_eq!((plain.x, plain.y, plain.width, plain.height), (0., 8., 2., 4.));
    let [first, second] = frame.client_rects(inner.node) else { panic!("expected two lines"); };
    assert_eq!((first.x, first.y, second.x, second.y), (3., 0., 0., 4.));
    assert_eq!(frame.content_quads(outer.node), frame.content_quads(inner.node));
    assert_eq!(frame.content_quads(inner.node).len(), 2);
    assert_eq!(frame.inspector_bounds(outer.node), Some(Rect { x: 0., y: 0., width: 5., height: 8. }));
    let hit = frame.hit_regions().find(|r| r.intersects_pixel(3., 1.));
    assert_eq!(hit.map(|r| r.node), Some(inner.node));
    let [a, b, c, d] = frame.glyphs() else { panic!("expected four glyphs"); };
    assert_eq!(a.color, Color([255, 0, 0, 255]));
    assert_eq!(b.color, Color([0, 0, 255, 255]));
    assert_eq!(c.color, b.color);
    assert_eq!(d.color, Color([0, 0, 0, 255]));
    Ok(())
}

#[test]
fn hidden_subtrees_do_not_require_text_or_replacement_support() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_html::parse(&cx, b"<hide-me><img>text</hide-me><other hidden>text</other>\
        <x-panel hidden style='display:block;height:7px'><nested style='display:none'>text</nested></x-panel>")?;
    let mut styles = Styles::default();
    styles.add(b"hide-me{display:none}")?;
    let frame = layout(&tree, &mut styles, 800, 600)?;
    let [_, _, panel] = frame.boxes() else { panic!("expected only the visible panel"); };
    assert_eq!((panel.x, panel.y, panel.width, panel.height), (8., 8., 784., 7.));
    assert_eq!(frame.content_quads(panel.node), &[*panel]);
    assert!(frame.glyphs().is_empty());
    Ok(())
}

#[test]
fn nested_custom_blocks_collapse_margins_and_use_the_containing_width() -> Result<()> {
    let cx = Context::new(16 << 20, false).unwrap();
    let frame = measure(&cx,
        "<box-one><component></component></box-one><next-box></next-box>",
        "box-one, component, next-box {display:block}
         box-one {width:100px;margin:12px 0 10px}
         component {width:50%;height:20px;margin:15px 0 17px}
         next-box {margin-top:14px;height:4px}")?;
    let [_, _, outer, inner, next] = frame.boxes() else { panic!("expected five blocks"); };
    assert_eq!((outer.x, outer.y, outer.height), (8., 15., 20.));
    assert_eq!((inner.y, inner.width), (15., 50.));
    assert_eq!((next.y, next.height), (52., 4.));
    Ok(())
}

#[test]
fn margin_trim_preserves_the_container_gap_across_self_collapsing_items() -> Result<()> {
    // css/css-box/margin-trim/block-container-block-{start,end}-collapsed-margins
    let cx = Context::new(16 << 20, false).unwrap();
    for (side, html) in [
        ("start", "<item style='margin-block-start:0'></item><container><item class=collapsed></item>\
            <item></item></container>"),
        ("end", "<container><item></item><item class=collapsed></item></container><item></item>"),
    ] {
        let css = format!("container {{display:block;margin-trim:block;margin-block-{side}:10px}}
            item {{display:block;width:50px;height:50px;background:green;margin-block-{side}:40px}}
            .collapsed {{height:0;margin-block-{side}:0}}");
        let frame = measure(&cx, html, &css)?;
        let pixels = web_paint::paint(&frame, 800, 600, 1)?;
        assert_eq!(pixels.as_slice().len(), 800 * 600 * 4);
        for (i, pixel) in pixels.as_slice().chunks_exact(4).enumerate() {
            let (x, y) = (i % 800, i / 800);
            let green = (8..58).contains(&x) && ((8..58).contains(&y) || (68..118).contains(&y));
            let expected = if green { [0, 128, 0, 255] } else { [255; 4] };
            assert_eq!(pixel, expected, "{side} ({x}, {y})");
        }
    }
    Ok(())
}

#[test]
fn explicit_display_does_not_replace_special_formatting_or_enable_new_contexts() {
    let cx = Context::new(16 << 20, false).unwrap();
    for html in [
        "<h2 style='display:inline'>a</h2>", "<em style='display:block'>a</em>",
        "<a href='/'>a</a>", "<table style='display:block'></table>", "<input style='display:inline'>",
        "<img style='display:block'>", "<canvas style='display:inline'></canvas>", "<br clear=all>",
        "<x-card style='display:flex'></x-card>", "<odd style='padding:1px'>a</odd>",
        "<x-wrap><div>a</div></x-wrap>", "<main>a<x-block style='display:block'></x-block></main>",
    ] {
        assert!(matches!(measure(&cx, html, ""), Err(Error::Unsupported(_))), "{html}");
    }
}
