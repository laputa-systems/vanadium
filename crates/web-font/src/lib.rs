//! Shaping and grayscale coverage for the page's default 16 CSS pixel Roman face.
//! The embedder selects the face and keeps its bytes alive across frames.
//!
//! ~~~
//! # fn measure(bytes: &[u8]) -> web_dom::Result<()> {
//! use web_layout::Font;
//! let fonts = web_font::Fonts::new(bytes, 0)
//!     .map_err(|_| web_dom::Error::Unsupported("invalid default font"))?;
//! let mut frame = fonts.frame()?;
//! let glyphs = frame.shape("Hello")?;
//! assert!(!glyphs.is_empty());
//! # Ok(())
//! # }
//! ~~~

use web_dom::{Buf, Error, Result};
use web_glyph_masks::{Bounds, GlyphMask, MaskError, MaskFormat, QuarterPixel, SubpixelOffset, rasterize};
use web_glyph_outlines::{DrawError, Face, GlyphError, GlyphId, Hinting, ScaleError, Scaler};
use web_layout::{Font, Glyph, Metrics};
use web_paint::{Mask, Masks};
use web_shaping::{Direction, FontFace, FontInstance, ShapeError, TextRun};

#[doc(inline)]
pub use web_shaping::ReadError;

const SIZE: f32 = 16.;
const GLYPHS: usize = 64 << 10;
const COVERAGE: usize = 32 << 20;

/// A borrowed OpenType face shared by the shaper and the outline scaler.
pub struct Fonts<'data> {
    face: FontFace<'data>,
    outlines: Face<'data>,
}

impl std::fmt::Debug for Fonts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fonts").field("face", &self.face).finish_non_exhaustive()
    }
}

impl<'data> Fonts<'data> {
    /// Open a face at its zero-based collection index. Use zero for a standalone font.
    ///
    /// # Errors
    /// Returns the original [ReadError] for a malformed font, invalid
    /// collection index, or a missing or unreadable shaping table.
    pub fn new(bytes: &'data [u8], face_index: u32) -> std::result::Result<Self, ReadError> {
        let face = FontFace::try_new(bytes, face_index)?;
        let outlines = Face::from_font(face.font().clone());
        Ok(Self { face, outlines })
    }

    /// Create the metrics, shaping and mask provider for one scale-one frame.
    /// Each frame can shape 65,536 glyphs and rasterize 32 MiB of coverage.
    ///
    /// # Errors
    /// Returns [Error::Unsupported] for an invalid scale, a missing space
    /// advance or an unsupported variation.
    pub fn frame(&self) -> Result<impl Font + Masks + '_> {
        Frame::new(self)
    }
}

struct Frame<'face, 'data> {
    font: FontInstance<'face, 'data>,
    unit: f64,
    metrics: Metrics,
    scaler: Scaler<'face, 'data>,
    runs: Buf<Glyph>,
    clusters: Buf<u32>,
    masks: [[Option<(u32, GlyphMask)>; 4]; 64],
    coverage: usize,
}

impl<'face, 'data> Frame<'face, 'data> {
    fn new(fonts: &'face Fonts<'data>) -> Result<Self> {
        let scaler = fonts.outlines.scale(SIZE, &[], Hinting::Light).map_err(scale_error)?;
        let metrics = scaler.metrics();
        let baseline = f64::from(metrics.ascent.round());
        let line_height = baseline + f64::from((-metrics.descent).round() + metrics.leading.round());
        let space = fonts.outlines.glyph_id(' ').and_then(|glyph| scaler.linear_advance(glyph))
            .ok_or(Error::Unsupported("missing space"))?;
        Ok(Self {
            font: fonts.face.instance(&[]).map_err(|_| Error::Unsupported("default font variation"))?,
            unit: f64::from(SIZE) / f64::from(fonts.face.units_per_em()),
            metrics: Metrics { baseline, line_height, space_advance: f64::from(space) },
            scaler,
            runs: Buf::new(),
            clusters: Buf::new(),
            masks: [const { [const { None }; 4] }; 64],
            coverage: COVERAGE,
        })
    }
}

fn scale_error(error: ScaleError) -> Error {
    match error {
        ScaleError::InvalidSize => Error::Unsupported("invalid font scale"),
        ScaleError::InvalidVariation(_) => Error::Unsupported("invalid outline variation"),
    }
}

fn mask_error(error: MaskError) -> Error {
    match error {
        MaskError::InvalidBounds => Error::Limit,
        MaskError::Glyph(GlyphError::MissingOutline) => Error::Unsupported("missing glyph outline"),
        MaskError::Glyph(GlyphError::Draw(draw)) => match draw {
            DrawError::InsufficientMemory | DrawError::RecursionLimitExceeded(_) | DrawError::TooManyPoints(_) => Error::Limit,
            DrawError::GlyphNotFound(_) => Error::Unsupported("missing glyph"),
            DrawError::Read(_) => Error::Unsupported("invalid glyph data"),
            DrawError::NoSources => Error::Unsupported("no outline source"),
            DrawError::InvalidAnchorPoint(_, _) => Error::Unsupported("invalid glyph anchor"),
            DrawError::HintingFailed(_) | DrawError::HarfBuzzHintingUnsupported => Error::Unsupported("glyph hinting"),
            DrawError::PostScript(_) => Error::Unsupported("PostScript glyph"),
            DrawError::ToPath(_) => Error::Unsupported("glyph path conversion"),
        },
    }
}

fn shape_error(error: ShapeError) -> Error {
    match error {
        ShapeError::BufferCapacity => Error::Limit,
        ShapeError::InvalidDirection => Error::Unsupported("shaping direction"),
    }
}

impl Font for Frame<'_, '_> {
    fn metrics(&self) -> Result<Metrics> { Ok(self.metrics) }

    fn shape(&mut self, word: &str) -> Result<&[Glyph]> {
        Ok(self.shape_with_clusters(word)?.0)
    }

    fn shape_with_clusters(&mut self, word: &str) -> Result<(&[Glyph], Option<&[u32]>)> {
        if word.len() > 4096 { return Err(Error::Limit); }
        let run = self.font.shape(TextRun {
            text: word,
            direction: Direction::LeftToRight,
            language: None,
            script: None,
            features: &[],
        }).map_err(shape_error)?;
        let start = self.runs.as_slice().len();
        if run.len() > GLYPHS - start { return Err(Error::Limit); }
        if run.iter().any(|glyph| glyph.id.to_u32() == 0) { return Err(Error::Unsupported("missing glyph")); }
        for glyph in run {
            self.clusters.push(glyph.cluster);
            self.runs.push(Glyph {
                id: glyph.id.to_u32(),
                advance: self.unit * f64::from(glyph.x_advance),
                x_offset: self.unit * f64::from(glyph.x_offset),
                y_offset: -self.unit * f64::from(glyph.y_offset),
            });
        }
        Ok((&self.runs.as_slice()[start..], Some(&self.clusters.as_slice()[start..])))
    }
}

impl Masks for Frame<'_, '_> {
    fn mask(&mut self, id: u32, quarter_x: u8) -> Result<Mask<'_>> {
        let x = match quarter_x {
            0 => QuarterPixel::Zero,
            1 => QuarterPixel::OneQuarter,
            2 => QuarterPixel::Half,
            3 => QuarterPixel::ThreeQuarters,
            _ => return Err(Error::Limit),
        };
        let index = id as usize % self.masks.len();
        let slot = &mut self.masks[index][usize::from(quarter_x)];
        let (_, glyph) = match slot {
            Some(entry) if entry.0 == id => entry,
            other => {
                let offset = SubpixelOffset { x, y: QuarterPixel::Zero };
                let mask = rasterize(&self.scaler, GlyphId::new(id), MaskFormat::Grayscale, offset)
                    .map_err(mask_error)?;
                self.coverage = self.coverage.checked_sub(mask.pixels().len()).ok_or(Error::Limit)?;
                other.insert((id, mask))
            }
        };
        let Bounds { left, top, width, height } = glyph.bounds();
        Ok(Mask { left, top, width, height, coverage: glyph.pixels() })
    }
}

#[cfg(test)]
mod tests;
