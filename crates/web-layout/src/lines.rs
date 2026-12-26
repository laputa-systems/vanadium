use super::{Block, bounded};
use web_css::Color;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Result};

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
}

/// A glyph origin in viewport CSS pixels, with the element's foreground.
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
}

impl Paragraph {
    pub fn place(&self, block: &Block, viewport: (u32, u32), output: &mut Buf<PositionedGlyph>) -> Result<()> {
        let x = block.content_x;
        let y = block.rect.y + block.top;
        if x + self.width > f64::from(viewport.0) || y + self.height > f64::from(viewport.1) {
            return Err(Unsupported("viewport scrollbars"));
        }
        for &glyph in self.glyphs.as_slice() {
            output.push(PositionedGlyph { x: bounded(x + glyph.x)?, y: bounded(y + glyph.y)?, ..glyph });
        }
        Ok(())
    }
}

const MAX_GLYPHS: usize = 64 << 10;

enum Item {
    Word { start: usize, end: usize, color: Color },
    Break,
}

pub(super) struct Content {
    text: String,
    items: Buf<Item>,
    word: Option<(usize, Color)>,
}

impl Content {
    pub fn new() -> Self {
        Self { text: String::new(), items: Buf::new(), word: None }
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
        self.items.push(Item::Break);
        Ok(())
    }
}

pub(super) struct Lines<'a> {
    font: Option<&'a mut dyn Font>,
    bytes: usize,
    glyphs: usize,
    pub paragraphs: Buf<Paragraph>,
}

impl<'a> Lines<'a> {
    pub fn new(font: Option<&'a mut dyn Font>) -> Self {
        Self { font, bytes: 1 << 20, glyphs: MAX_GLYPHS, paragraphs: Buf::new() }
    }

    pub fn append(&mut self, content: &mut Content, fragment: &str, color: Color) -> Result<()> {
        self.bytes = self.bytes.checked_sub(fragment.len()).ok_or(Limit)?;
        for part in fragment.split_inclusive(|c: char| c.is_ascii_whitespace()) {
            let word = part.trim_ascii_end();
            if !word.is_empty() {
                let (start, ink) = *content.word.get_or_insert((content.text.len(), color));
                if color != ink { return Err(Unsupported("color change within a word")); }
                if content.text.len() - start + word.len() > 4096 { return Err(Limit); }
                content.text.push_str(word);
            }
            if word.len() < part.len() { content.finish_word()?; }
        }
        Ok(())
    }

    pub fn format(&mut self, mut content: Content, width: f64) -> Result<Option<usize>> {
        content.finish_word()?;
        if content.items.as_slice().is_empty() { return Ok(None); }
        let font = self.font.as_deref_mut().ok_or(Unsupported("text layout"))?;
        let Metrics { baseline, line_height, space_advance } = font.metrics()?;
        if bounded(line_height)? <= 0. || bounded(space_advance)? <= 0.
            || !(0.0..=line_height).contains(&baseline) {
            return Err(Limit);
        }
        let mut paragraph = Paragraph { height: 0., width: 0., glyphs: Buf::new() };
        let mut cursor = 0.;
        let mut top = 0.;
        for item in content.items.as_slice() {
            if top == paragraph.height { paragraph.height = bounded(top + line_height)?; }
            let Item::Word { start, end, color } = *item else {
                top = paragraph.height;
                cursor = 0.;
                continue;
            };
            let word = content.text.get(start..end).ok_or(Limit)?;
            if !word.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(Unsupported("non-Roman text"));
            }
            let run = font.shape(word)?;
            if run.is_empty() { return Err(Unsupported("empty glyph run")); }
            self.glyphs = self.glyphs.checked_sub(run.len()).ok_or(Limit)?;
            let mut advance = 0.;
            for glyph in run {
                if glyph.id == 0 { return Err(Unsupported("missing glyph")); }
                if glyph.advance < 0. { return Err(Unsupported("negative glyph advance")); }
                advance = bounded(advance + glyph.advance)?;
            }
            if advance <= 0. { return Err(Limit); }
            if cursor > 0. { cursor += space_advance; }
            if cursor + advance > width {
                if word.contains(['-', '/']) {
                    return Err(Unsupported("intra-word line breaking"));
                }
                if cursor > 0. {
                    top = paragraph.height;
                    paragraph.height = bounded(top + line_height)?;
                    cursor = 0.;
                }
            }
            for glyph in run {
                paragraph.glyphs.push(PositionedGlyph {
                    id: glyph.id,
                    x: bounded(cursor + glyph.x_offset)?,
                    y: bounded(top + baseline + glyph.y_offset)?,
                    color,
                });
                cursor = bounded(cursor + glyph.advance)?;
            }
            paragraph.width = paragraph.width.max(cursor);
        }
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
            self.format(content, width)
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
        assert_eq!(lines.format(content, 14.)?, Some(0));
        let paragraph = &lines.paragraphs.as_slice()[0];
        assert_eq!((paragraph.width, paragraph.height), (15.75, 34.));
        let expected = [(-0.25, 13.), (8.5, 13.), (-0.25, 30.), (5., 30.), (10.25, 30.)]
            .map(|(x, y)| PositionedGlyph { id: 7, x, y, color });
        assert_eq!(paragraph.glyphs.as_slice(), expected);
        lines.plain("fi a", 13.99)?;
        assert_eq!(lines.paragraphs.as_slice()[1].height, 34.);
        assert_eq!(lines.plain("a-b", 10.), Err(Unsupported("intra-word line breaking")));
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
        lines.format(text, 0.)?;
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
