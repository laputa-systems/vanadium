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

struct Scale {
    linear: f64,
    positioning: f64,
}

impl Scale {
    const FIXED: f64 = 65536.;

    fn new(units_per_em: u16) -> Self {
        // FreeType stores the design-to-26.6 scale in 16.16. The linear
        // advance returns to pixels in 16.16 before pair positioning.
        let positioning = f64::from(SIZE) * Self::FIXED / f64::from(units_per_em);
        Self { linear: (positioning * 64.).round() / 64., positioning }
    }

    fn metric(&self, units: f32) -> f64 {
        (self.linear * f64::from(units)).round() / Self::FIXED
    }

    fn offset(&self, units: f64) -> f64 {
        (self.positioning * units).round() / Self::FIXED
    }

    fn advance(&self, nominal: f32, shaped: i32) -> f64 {
        self.metric(nominal) + self.offset(f64::from(shaped) - f64::from(nominal))
    }

    fn glyph(&self, nominal: f32, glyph: web_shaping::Glyph) -> Glyph {
        Glyph {
            id: glyph.id.to_u32(),
            advance: self.advance(nominal, glyph.x_advance),
            x_offset: self.offset(f64::from(glyph.x_offset)),
            y_offset: -self.offset(f64::from(glyph.y_offset)),
        }
    }
}

struct Frame<'face, 'data> {
    font: FontInstance<'face, 'data>,
    scale: Scale,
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
        let font = fonts.face.instance(&[]).map_err(|_| Error::Unsupported("default font variation"))?;
        let scale = Scale::new(fonts.face.units_per_em());
        let space = fonts.outlines.glyph_id(' ').and_then(|glyph| font.glyph_metrics().advance_width(glyph))
            .ok_or(Error::Unsupported("missing space"))?;
        Ok(Self {
            metrics: Metrics { baseline, line_height, space_advance: scale.metric(space) },
            font,
            scale,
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
        let metrics = self.font.glyph_metrics();
        for glyph in run {
            let nominal = metrics.advance_width(glyph.id).ok_or(Error::Unsupported("missing glyph advance"))?;
            self.clusters.push(glyph.cluster);
            self.runs.push(self.scale.glyph(nominal, glyph));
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

#[cfg(test)]
mod advance_tests {
    use super::{Glyph, GlyphId, Scale};

    #[test]
    fn linear_metrics_retain_the_extra_fraction_before_layout_rounding() {
        let scale = Scale::new(1000);
        for (advances, pixels) in [
            ([561u16, 561, 564, 564], 36.),
            ([561, 480, 480, 479], 32.),
            ([480, 480, 480, 935], 38.),
            ([564, 618, 258, 935], 38.),
            ([480, 480, 935, 605], 40.),
            ([935, 605, 605, 605], 44.),
        ] {
            let width: f64 = advances.into_iter().map(|a| scale.metric(f32::from(a))).sum();
            assert!(pixels < width && width < pixels + 1. / 64., "{advances:?}: {width}");
        }
        assert_eq!(Scale::new(2048).metric(1024.), 8.);
    }

    #[test]
    fn positioning_uses_signed_deltas_after_scaling_the_glyph() {
        let scale = Scale::new(1000);
        assert_eq!(scale.advance(639., 619), 649069. / 65536.);
        assert_eq!(scale.advance(639., 669), 701498. / 65536.);
    }

    #[test]
    fn a_ligature_keeps_its_substituted_metric_and_position() {
        let ligature = web_shaping::Glyph {
            id: GlyphId::new(31), cluster: 2, x_advance: 602, y_advance: 0,
            x_offset: -20, y_offset: 20, unsafe_to_break: true,
        };
        assert_eq!(Scale::new(1000).glyph(602., ligature), Glyph {
            id: 31, advance: 631244. / 65536., x_offset: -20972. / 65536., y_offset: -20972. / 65536.,
        });
    }

    #[test]
    fn a_space_and_four_equal_advances_wrap_at_the_design_width() {
        let scale = Scale::new(1000);
        let width = 4. * scale.metric(935.) + scale.metric(260.);
        assert!(64. < width && width < 64.015625);
        let binary = Scale::new(1024);
        assert_eq!(4. * binary.metric(960.) + binary.metric(256.), 64.);
    }

    #[test]
    fn repeated_kerned_words_cross_the_exact_design_width() {
        let scale = Scale::new(1000);
        let word = scale.metric(361.) + scale.metric(618.) + scale.advance(413., 393)
            + 2. * scale.metric(564.);
        assert_eq!(word, 40. + 5. / 65536.);
        let pair = word * 2. + scale.metric(260.);
        assert!(84.15625 < pair && pair < 84.171875);
        let first = (word * 64.).ceil() / 64.;
        let gap = (scale.metric(260.) * 64.).ceil() / 64.;
        assert_eq!(8. + first + gap, 52.1875);
    }
}
