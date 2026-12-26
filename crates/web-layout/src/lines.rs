use super::{Block, Layout, LayoutBox, Rect, bounded};
use web_css::Color;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Result};

mod geometry;
use geometry::{Advance, Fragments, Mark, Source};

/// Normal line metrics in CSS pixels. Baseline is measured down from line top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub baseline: f64,
    pub line_height: f64,
    pub space_advance: f64,
}

/// A shaped glyph in CSS pixels. Positive offsets move right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub advance: f64,
    pub x_offset: f64,
    pub y_offset: f64,
}

/// The default Roman face. Neither method may run page code.
pub trait Font {
    /// # Errors
    /// Return an error if the face cannot supply normal line and space metrics.
    fn metrics(&self) -> Result<Metrics>;

    /// Shape one nonempty word left to right in the same face used for metrics.
    ///
    /// # Errors
    /// Reject missing glyphs or unsupported shaping.
    fn shape(&mut self, word: &str) -> Result<&[Glyph]>;

    /// Shape once, optionally reporting one UTF-8 byte offset per glyph.
    /// Clusters start at zero and increase monotonically, with repeats allowed.
    /// Multi-glyph words spanning text nodes need these offsets for placement.
    ///
    /// # Errors
    /// Propagates shaping failures from [Font::shape].
    fn shape_with_clusters(&mut self, word: &str) -> Result<(&[Glyph], Option<&[u32]>)> {
        Ok((self.shape(word)?, None))
    }
}

/// A glyph origin in document CSS pixels, with the element's foreground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedGlyph {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub color: Color,
}

pub(super) struct Paragraph {
    pub height: f64,
    width: f64,
    glyphs: Buf<PositionedGlyph>,
    fragments: Fragments,
}

impl Paragraph {
    pub fn place(&self, block: &Block, output: &mut Layout) -> Result<()> {
        let x = block.content_x;
        let y = block.rect.y + block.top;
        output.extent.include(Rect { x, y, width: self.width, height: self.height })?;
        for &glyph in self.glyphs.as_slice() {
            output.glyphs.push(PositionedGlyph { x: bounded(x + glyph.x)?, y: bounded(y + glyph.y)?, ..glyph });
        }
        self.fragments.place(x, y, output)
    }
}

const MAX_GLYPHS: usize = 64 << 10;
const FIT_ALLOWANCE: f64 = 1. / 64.;

enum Item {
    Word { start: usize, end: usize, color: Color },
    Break(usize),
}

pub(super) struct Content {
    text: String,
    ends: Buf<usize>,
    marks: Buf<Mark>,
    items: Buf<Item>,
    word: Option<(usize, Color)>,
}

impl Content {
    pub fn new() -> Self {
        Self { text: String::new(), ends: Buf::new(), marks: Buf::new(), items: Buf::new(), word: None }
    }

    pub fn mark_text(&mut self, node: usize, parent: usize) {
        self.marks.push(Mark { node, source: Source::Text { parent }, offset: self.text.len() });
    }

    pub fn mark_element(&mut self, node: usize, end: usize) {
        self.marks.push(Mark { node, source: Source::Element { end }, offset: self.text.len() });
    }

    fn finish_word(&mut self) -> Result<()> {
        if let Some((start, color)) = self.word.take() {
            if self.items.as_slice().len() >= MAX_GLYPHS { return Err(Limit); }
            self.items.push(Item::Word { start, end: self.text.len(), color });
        }
        Ok(())
    }

    pub fn line_break(&mut self) -> Result<()> {
        self.finish_word()?;
        if self.items.as_slice().len() >= MAX_GLYPHS { return Err(Limit); }
        self.items.push(Item::Break(self.text.len()));
        self.text.push('\n');
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Pen<'a> {
    x: f64,
    ends: &'a [usize],
}

impl Pen<'_> {
    fn advance(&mut self, offset: usize, width: f64) -> Result<f64> {
        // Each fragment occupies whole 1/64 px layout units. A ligature
        // belongs to the fragment containing its first character.
        while let Some((&end, rest)) = self.ends.split_first() {
            if offset < end { break; }
            self.x = geometry::rounded(self.x);
            self.ends = rest;
        }
        let origin = self.x;
        self.x = bounded(origin + width)?;
        Ok(origin)
    }
}

pub(super) struct Lines<'a> {
    font: Option<&'a mut dyn Font>,
    bytes: usize,
    glyphs: usize,
    fragments: usize,
    pub paragraphs: Buf<Paragraph>,
}

impl<'a> Lines<'a> {
    pub fn new(font: Option<&'a mut dyn Font>) -> Self {
        Self { font, bytes: 1 << 20, glyphs: MAX_GLYPHS, fragments: 64 << 10, paragraphs: Buf::new() }
    }

    pub fn append(&mut self, content: &mut Content, fragment: &str, color: Color) -> Result<()> {
        self.bytes = self.bytes.checked_sub(fragment.len()).ok_or(Limit)?;
        let before = content.text.len();
        for part in fragment.split_inclusive(|c: char| c.is_ascii_whitespace()) {
            let word = part.trim_ascii_end();
            if !word.is_empty() {
                let (start, ink) = *content.word.get_or_insert((content.text.len(), color));
                if color != ink { return Err(Unsupported("color change within a word")); }
                if content.text.len() - start + word.len() > 4096 { return Err(Limit); }
                content.text.push_str(word);
            }
            if word.len() < part.len() && content.word.is_some() {
                content.finish_word()?;
                content.text.push(' ');
            }
        }
        if content.text.len() > before { content.ends.push(content.text.len()); }
        Ok(())
    }

    pub fn format(&mut self, mut content: Content, width: f64, poll: &mut dyn FnMut() -> Result<()>) -> Result<Option<usize>> {
        content.finish_word()?;
        let marks = content.marks.as_slice();
        let mut paragraph = Paragraph { height: 0., width: 0., glyphs: Buf::new(), fragments: Fragments::new() };
        if content.items.as_slice().is_empty() {
            if !marks.iter().any(|mark| matches!(mark.source, Source::Element { .. })) { return Ok(None); }
            paragraph.fragments = geometry::collect(marks, &content.text, &[], 0., &mut self.fragments)?;
            let index = self.paragraphs.as_slice().len();
            self.paragraphs.push(paragraph);
            return Ok(Some(index));
        }
        let font = self.font.as_deref_mut().ok_or(Unsupported("text layout"))?;
        poll()?;
        let metrics = font.metrics();
        poll()?;
        let Metrics { baseline, line_height, space_advance } = metrics?;
        if bounded(line_height)? <= 0. || bounded(space_advance)? <= 0.
            || !(0.0..=line_height).contains(&baseline) {
            return Err(Limit);
        }
        let mut advances = Buf::new();
        let mut pen = Pen { x: 0., ends: content.ends.as_slice() };
        let mut top = 0.;
        for item in content.items.as_slice() {
            if top == paragraph.height { paragraph.height = bounded(top + line_height)?; }
            let (start, end, color) = match *item {
                Item::Word { start, end, color } => (start, end, color),
                Item::Break(offset) => {
                    advances.push(Advance::new(offset, top, pen.x, pen.x));
                    top = paragraph.height;
                    pen.x = 0.;
                    continue;
                }
            };
            let word = content.text.get(start..end).ok_or(Limit)?;
            if !word.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(Unsupported("non-Roman text"));
            }
            poll()?;
            let shaped = font.shape_with_clusters(word);
            poll()?;
            let (run, clusters) = shaped?;
            if run.is_empty() { return Err(Unsupported("empty glyph run")); }
            self.glyphs = self.glyphs.checked_sub(run.len()).ok_or(Limit)?;
            let mut measured = pen;
            let space = if pen.x > 0. {
                let index = start.checked_sub(1).ok_or(Limit)?;
                let x = measured.advance(index, space_advance)?;
                Some(Advance::new(index, top, x, measured.x))
            } else { None };
            let mut origin = measured;
            if let Some(offsets) = clusters {
                if offsets.len() != run.len() || offsets.first() != Some(&0)
                    || offsets.windows(2).any(|pair| pair[0] > pair[1])
                    || offsets.last().is_some_and(|&last| last as usize >= word.len()) {
                    return Err(Unsupported("invalid glyph clusters"));
                }
            } else if run.len() > 1 && origin.ends.iter().take_while(|&&edge| edge < end).any(|&edge| edge > start) {
                return Err(Unsupported("missing glyph clusters"));
            }
            let offset = |i: usize| start + clusters.map_or(0, |map| map[i] as usize);
            for (i, glyph) in run.iter().enumerate() {
                if glyph.id == 0 { return Err(Unsupported("missing glyph")); }
                if glyph.advance < 0. { return Err(Unsupported("negative glyph advance")); }
                measured.advance(offset(i), glyph.advance)?;
            }
            if run.iter().all(|g| g.advance == 0.) { return Err(Limit); }
            // Hydrogen accepts one layout unit of overflow at a line break.
            // Keep the actual advance for glyph placement and scroll extents.
            if measured.x > width + FIT_ALLOWANCE {
                if word.contains(['-', '/']) {
                    return Err(Unsupported("intra-word line breaking"));
                }
                if pen.x > 0. {
                    top = paragraph.height;
                    paragraph.height = bounded(top + line_height)?;
                    origin.x = 0.;
                }
            }
            if origin.x > 0. && let Some(space) = space { advances.push(space); }
            pen = origin;
            for (i, glyph) in run.iter().enumerate() {
                let x = pen.advance(offset(i), glyph.advance)?;
                advances.push(Advance::new(offset(i), top, x, pen.x));
                paragraph.glyphs.push(PositionedGlyph {
                    id: glyph.id,
                    x: bounded(x + glyph.x_offset)?,
                    y: bounded(top + baseline + glyph.y_offset)?,
                    color,
                });
            }
            paragraph.width = paragraph.width.max(pen.x);
        }
        paragraph.fragments = geometry::collect(marks, &content.text, advances.as_slice(), line_height, &mut self.fragments)?;
        let index = self.paragraphs.as_slice().len();
        self.paragraphs.push(paragraph);
        Ok(Some(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Color = Color([0, 0, 0, 255]);
    const NORMAL: Metrics = Metrics { baseline: 12., line_height: 17., space_advance: 3.5 };
    const LETTER: Glyph = Glyph { id: 7, advance: 5.25, x_offset: -0.25, y_offset: 1. };

    impl Lines<'_> {
        fn plain(&mut self, text: &str, width: f64) -> Result<Option<usize>> {
            let mut content = Content::new();
            self.append(&mut content, text, BLACK)?;
            self.format(content, width, &mut || Ok(()))
        }
    }

    struct Face {
        metrics: Metrics,
        glyphs: [Glyph; 3],
    }

    impl Font for Face {
        fn metrics(&self) -> Result<Metrics> { Ok(self.metrics) }

        fn shape(&mut self, word: &str) -> Result<&[Glyph]> {
            match word {
                "fi" => Ok(&self.glyphs[..1]),
                "!" => Ok(&[]),
                _ => self.glyphs.get(..word.len()).ok_or(Unsupported("test font")),
            }
        }
    }

    #[test]
    fn shaped_words_fit_exactly_without_leading_or_trailing_spaces() -> Result<()> {
        let mut face = Face { metrics: NORMAL, glyphs: [LETTER; 3] };
        let mut lines = Lines::new(Some(&mut face));
        let color = Color([12, 34, 56, 78]);
        let mut content = Content::new();
        lines.append(&mut content, "  f", color)?;
        lines.append(&mut content, "i\t\r\n a  bbb \n", color)?;
        assert_eq!(lines.format(content, 14., &mut || Ok(()))?, Some(0));
        let paragraph = &lines.paragraphs.as_slice()[0];
        assert_eq!((paragraph.width, paragraph.height), (15.75, 34.));
        let expected = [(-0.25, 13.), (8.5, 13.), (-0.25, 30.), (5., 30.), (10.25, 30.)]
            .map(|(x, y)| PositionedGlyph { id: 7, x, y, color });
        assert_eq!(paragraph.glyphs.as_slice(), expected);
        for (width, expected_height, expected_width) in [
            (14., 17., 14.), (13.99, 17., 14.), (13.984375, 17., 14.),
            (13.984374, 34., 5.25), (13.96875, 34., 5.25),
        ] {
            let index = lines.plain("fi a", width)?.ok_or(Limit)?;
            let paragraph = &lines.paragraphs.as_slice()[index];
            assert_eq!((paragraph.height, paragraph.width), (expected_height, expected_width), "{width}");
        }
        assert_eq!(lines.plain("a-b", 10.), Err(Unsupported("intra-word line breaking")));
        Ok(())
    }

    #[test]
    fn offsets_must_describe_a_complete_ltr_run() -> Result<()> {
        struct Clusters<'a>(&'a [u32]);

        impl Font for Clusters<'_> {
            fn metrics(&self) -> Result<Metrics> { Ok(NORMAL) }
            fn shape(&mut self, _: &str) -> Result<&[Glyph]> { Ok(&[LETTER; 3]) }
            fn shape_with_clusters(&mut self, _: &str) -> Result<(&[Glyph], Option<&[u32]>)> {
                Ok((&[LETTER; 3], Some(self.0)))
            }
        }

        for map in [&[][..], &[0, 1], &[0, 1, 2, 2], &[1, 1, 2], &[0, 2, 1], &[0, 1, 3], &[0, 1, u32::MAX]] {
            let mut face = Clusters(map);
            assert_eq!(Lines::new(Some(&mut face)).plain("abc", 20.),
                Err(Unsupported("invalid glyph clusters")), "{map:?}");
        }
        let mut face = Clusters(&[0, 0, 2]);
        assert_eq!(Lines::new(Some(&mut face)).plain("abc", 20.)?, Some(0));
        let mut face = Face { metrics: NORMAL, glyphs: [LETTER; 3] };
        let mut lines = Lines::new(Some(&mut face));
        let mut content = Content::new();
        lines.append(&mut content, "a", BLACK)?;
        lines.append(&mut content, "bc", BLACK)?;
        assert_eq!(lines.format(content, 20., &mut || Ok(())), Err(Unsupported("missing glyph clusters")));
        Ok(())
    }

    #[test]
    fn collapsed_trailing_spaces_round_with_their_own_text_node() -> Result<()> {
        struct Roman;

        impl Font for Roman {
            fn metrics(&self) -> Result<Metrics> { Ok(Metrics { space_advance: 4.16, ..NORMAL }) }
            fn shape(&mut self, word: &str) -> Result<&[Glyph]> {
                match word {
                    "C" => Ok(&[Glyph { advance: 10.112, x_offset: 0., ..LETTER }]),
                    "D" => Ok(&[Glyph { advance: 11.68, x_offset: 0., ..LETTER }]),
                    "E" => Ok(&[Glyph { advance: 8.896, x_offset: 0., ..LETTER }]),
                    _ => Err(Unsupported("test font")),
                }
            }
        }

        let mut face = Roman;
        let mut lines = Lines::new(Some(&mut face));
        let mut content = Content::new();
        for node in ["  C ", " D  ", "  E"] { lines.append(&mut content, node, BLACK)?; }
        lines.format(content, 100., &mut || Ok(()))?;
        lines.plain("C D E", 100.)?;
        let [split, flat] = lines.paragraphs.as_slice() else { panic!("two paragraphs"); };
        assert_eq!(split.glyphs.as_slice()[1].x, 14.28125);
        assert_eq!(8. + split.glyphs.as_slice()[2].x, 38.125);
        assert!((8. + flat.glyphs.as_slice()[2].x - 38.112).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn spacing_rounds_at_fragment_boundaries_before_deciding_to_wrap() -> Result<()> {
        let fractional = Glyph { advance: 1.001, x_offset: 0., ..LETTER };
        let metrics = Metrics { space_advance: 0.501, ..NORMAL };
        let mut face = Face { metrics, glyphs: [fractional; 3] };
        for (width, last_x, last_height) in [(2.53125, 1.53125, 17.), (2.515625, 0., 34.)] {
            let mut lines = Lines::new(Some(&mut face));
            for parts in [["a b", "", ""], ["a ", " ", " b"], ["a", " ", "b"]] {
                let mut content = Content::new();
                for part in parts { lines.append(&mut content, part, BLACK)?; }
                lines.format(content, width, &mut || Ok(()))?;
            }
            let [flat, joined, separate] = lines.paragraphs.as_slice() else { panic!("three paragraphs"); };
            assert!((flat.glyphs.as_slice()[1].x - 1.502).abs() < 1e-12);
            assert_eq!(joined.glyphs.as_slice()[1].x, 1.515625);
            assert_eq!(separate.glyphs.as_slice()[1].x, last_x);
            assert_eq!((flat.height, joined.height, separate.height), (17., 17., last_height));
        }
        Ok(())
    }

    #[test]
    fn whitespace_needs_no_face_and_no_line() {
        let mut lines = Lines::new(None);
        assert_eq!(lines.plain(" \n\t\r", 0.), Ok(None));
        assert_eq!(lines.plain(" a ", 20.), Err(Unsupported("text layout")));
    }

    #[test]
    fn work_bounds_apply_across_paragraphs_and_before_shaping() -> Result<()> {
        let mut face = Face { metrics: NORMAL, glyphs: [LETTER; 3] };
        let mut lines = Lines::new(Some(&mut face));
        assert_eq!(lines.plain(&"x".repeat(4097), 1.), Err(Limit));
        lines.bytes = 5;
        let mut text = Content::new();
        lines.append(&mut text, "a bb", BLACK)?;
        assert_eq!(lines.append(&mut text, "  ", BLACK), Err(Limit));
        lines.glyphs = 3;
        lines.format(text, 0., &mut || Ok(()))?;
        assert_eq!(lines.plain("a", 1.), Err(Limit));
        Ok(())
    }

    #[test]
    fn reject_unavailable_glyphs_and_invalid_metrics() {
        let mut face = Face { metrics: NORMAL, glyphs: [LETTER; 3] };
        for text in ["!", "あ", "א"] {
            assert!(matches!(Lines::new(Some(&mut face)).plain(text, 20.), Err(Unsupported(_))));
        }
        for metrics in [
            Metrics { baseline: f64::NAN, ..NORMAL },
            Metrics { baseline: 18., ..NORMAL },
            Metrics { line_height: 0., ..NORMAL },
            Metrics { space_advance: f64::INFINITY, ..NORMAL },
        ] {
            face.metrics = metrics;
            assert_eq!(Lines::new(Some(&mut face)).plain("a", 20.), Err(Limit));
        }
        face.metrics = NORMAL;
        for glyph in [
            Glyph { advance: f64::NAN, ..LETTER },
            Glyph { x_offset: f64::NEG_INFINITY, ..LETTER },
            Glyph { y_offset: f64::NAN, ..LETTER },
        ] {
            face.glyphs[0] = glyph;
            assert_eq!(Lines::new(Some(&mut face)).plain("a", 20.), Err(Limit));
        }
    }
}
