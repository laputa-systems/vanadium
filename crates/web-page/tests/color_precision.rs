use js_engine::{Buf, Context};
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

const VIEW: Viewport = Viewport { width: 8, height: 4, scale: 1 };
const MIX: &str = "color-mix(in srgb,currentColor,red)";

#[test]
fn foreground_stays_precise_until_the_background_or_border_is_painted() {
    let cx = Context::new(16 << 20, false).unwrap();
    // Two Hydrogen profiles agree with rgb(191 32 0), including the
    // direct nested expression where no intermediate style is needed.
    for content in [
        format!("<div style='height:4px;color:{MIX};background:{MIX}'></div>"),
        format!("<div style='color:{MIX}'><div style='height:4px;background:{MIX}'></div></div>"),
        format!("<div style='height:0;color:{MIX};border-top:4px solid {MIX}'></div>"),
        format!("<div style='height:4px;color:color(srgb .5 .25 0);background:{MIX}'></div>"),
        format!("<div style='height:4px;background:color-mix(in srgb,{MIX},red)'></div>"),
    ] {
        let html = format!("<!doctype html><body style='margin:0;color:green'>{content}");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
        let pixels = page.render(VIEW).unwrap();
        assert_eq!(pixels.as_slice().len(), 8 * 4 * 4);
        for pixel in pixels.as_slice().chunks_exact(4) {
            assert_eq!(pixel, [191, 32, 0, 255], "{content}");
        }
    }
}

struct Face;

impl Font for Face {
    fn metrics(&self) -> text::Result<Metrics> {
        Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
        assert_eq!(word, "a");
        Ok(&[Glyph { id: 1, advance: 2., x_offset: 0., y_offset: 0. }])
    }
}

impl Masks for Face {
    fn mask(&mut self, _: u32, _: u8) -> text::Result<Mask<'_>> {
        Ok(Mask { left: 0, top: -3, width: 1, height: 1, coverage: &[255] })
    }
}

#[test]
fn inline_text_recomputes_both_mixes_when_the_ancestor_changes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = format!("<!doctype html><style>body{{margin:0;color:green}}#swap{{color:blue}}\
        span{{color:{MIX}}}</style><body><span><span>a</span></span>");
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Local).unwrap();
    let mut face = Face;
    let frame = page.render_with_text(VIEW, &mut face).unwrap();
    assert_eq!(&frame.as_slice()[..4], &[191, 32, 0, 255]);
    let mut script = Buf::new();
    for unit in "document.body.id='swap'".encode_utf16() { script.push(unit); }
    page.evaluate(script.as_slice()).unwrap();
    let frame = page.render_with_text(VIEW, &mut face).unwrap();
    assert_eq!(&frame.as_slice()[..4], &[191, 0, 64, 255]);
}
