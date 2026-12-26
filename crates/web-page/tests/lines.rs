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
