//! Skia-compatible outline extraction with reusable Fontations faces and scalers.
//!
//! ```
//! # fn example(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use web_glyph_outlines::{Face, Hinting};
//! let face = Face::try_new(bytes, 0)?;
//! let scaler = face.scale(16., &[], Hinting::Light)?;
//! if let Some(id) = face.glyph_id('A') {
//!     let outline = scaler.outline(id)?;
//! }
//! # Ok(())
//! # }
//! ```

use skrifa::outline::{
    DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlineGlyphCollection,
    OutlineGlyphFormat, OutlinePen, SmoothMode, Target,
};
use skrifa::instance::Location;
use skrifa::prelude::{MetadataProvider, Size};
use std::error::Error;
use std::fmt;
use std::sync::OnceLock;

#[doc(inline)]
pub use skrifa::{FontRef, GlyphId, Tag};
#[doc(inline)]
pub use skrifa::metrics::Metrics;
#[doc(inline)]
pub use skrifa::outline::DrawError;
#[doc(inline)]
pub use skrifa::raw::ReadError;

/// Requested device hinting target. The scaler can fall back to unhinted outlines.
#[derive(Clone, Copy, Debug)]
pub enum Hinting {
    None,
    Light,
    Normal,
    Lcd,
    VerticalLcd,
    Monochrome,
}

/// Invalid pixel size or non-finite coordinate on a named variation axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleError {
    InvalidSize,
    InvalidVariation(Tag),
}

impl fmt::Display for ScaleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize => formatter.write_str("scaler requires a positive size below 32768 pixels"),
            Self::InvalidVariation(tag) => write!(formatter, "non-finite variation coordinate for {tag}"),
        }
    }
}

impl Error for ScaleError {}

/// Missing outline data or an error while drawing an available outline.
#[derive(Clone, Debug)]
pub enum GlyphError {
    MissingOutline,
    Draw(DrawError),
}

impl fmt::Display for GlyphError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingOutline => formatter.write_str("glyph has no outline in this face"),
            Self::Draw(error) => write!(formatter, "draw glyph outline: {error}"),
        }
    }
}

impl Error for GlyphError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::MissingOutline => None,
            Self::Draw(error) => Some(error),
        }
    }
}

/// A position in scaled pixels with positive y pointing down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Path command with control points before the end point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// Scaled contours with any advance adjustment from hinting.
#[derive(Debug, PartialEq)]
pub struct Outline {
    pub segments: Vec<Segment>,
    pub adjusted_advance: Option<f32>,
    pub has_overlaps: bool,
}

/// A borrowed font and its reusable outline and hinting data.
pub struct Face<'a> {
    font: FontRef<'a>,
    outlines: OutlineGlyphCollection<'a>,
    glyph_styles: OnceLock<GlyphStyles>,
}

impl fmt::Debug for Face<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Face")
            .field("collection_index", &self.font.ttc_index())
            .field("format", &self.outlines.format())
            .finish_non_exhaustive()
    }
}

impl<'a> Face<'a> {
    /// Opens one SFNT face using its zero-based collection index.
    ///
    /// # Errors
    /// Returns [ReadError] for an invalid font directory or collection index.
    pub fn try_new(data: &'a [u8], index: u32) -> Result<Self, ReadError> {
        Ok(Self::from_font(FontRef::from_index(data, index)?))
    }

    /// Share an existing face without reopening its collection.
    pub fn from_font(font: FontRef<'a>) -> Self {
        Self {
            outlines: font.outline_glyphs(),
            font,
            glyph_styles: OnceLock::new(),
        }
    }

    /// Borrow the selected font for direct table access.
    pub fn font(&self) -> &FontRef<'a> {
        &self.font
    }

    /// Look up a Unicode scalar in the face's character map.
    pub fn glyph_id(&self, character: char) -> Option<GlyphId> {
        self.font.charmap().map(character)
    }

    /// Prepares a reusable scaler from pixel size and OpenType design coordinates.
    /// As in Skia's bridge, a font whose selected hinter fails to initialize is drawn unhinted.
    ///
    /// # Errors
    /// Returns [ScaleError::InvalidSize] unless the size is finite and strictly
    /// between 0 and 32768, or [ScaleError::InvalidVariation] for a non-finite coordinate.
    pub fn scale(
        &self,
        pixels: f32,
        variations: &[(Tag, f32)],
        hinting: Hinting,
    ) -> Result<Scaler<'_, 'a>, ScaleError> {
        if !pixels.is_finite() || pixels <= 0.0 || pixels >= 32768.0 {
            return Err(ScaleError::InvalidSize);
        }
        if let Some((tag, _)) = variations.iter().find(|(_, value)| !value.is_finite()) {
            return Err(ScaleError::InvalidVariation(*tag));
        }
        let size = Size::new(pixels);
        let location = self.font.axes().location(variations.iter().copied());
        let smooth = |mode| {
            let engine = if mode == SmoothMode::Light
                && self.outlines.format() == Some(OutlineGlyphFormat::Glyf)
            {
                let styles = self.glyph_styles.get_or_init(|| GlyphStyles::new(&self.outlines));
                Engine::Auto(Some(styles.clone()))
            } else {
                Engine::AutoFallback
            };
            let target = Target::Smooth {
                mode,
                symmetric_rendering: true,
                preserve_linear_metrics: false,
            };
            HintingInstance::new(&self.outlines, size, &location, HintingOptions { engine, target }).ok()
        };
        let hinting = match hinting {
            Hinting::None => None,
            Hinting::Monochrome => HintingInstance::new(&self.outlines, size, &location, Target::Mono).ok(),
            Hinting::Light => smooth(SmoothMode::Light),
            Hinting::Normal => smooth(SmoothMode::Normal),
            Hinting::Lcd => smooth(SmoothMode::Lcd),
            Hinting::VerticalLcd => smooth(SmoothMode::VerticalLcd),
        };
        Ok(Scaler { face: self, size, location, hinting })
    }
}

/// A face configured for one pixel size, location and hinting target.
pub struct Scaler<'face, 'data> {
    face: &'face Face<'data>,
    size: Size,
    location: Location,
    hinting: Option<HintingInstance>,
}

impl fmt::Debug for Scaler<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scaler")
            .field("face", self.face)
            .field("pixels_per_em", &self.size.ppem())
            .field("axes", &self.location.coords().len())
            .field("hinted", &self.hinting.is_some())
            .finish_non_exhaustive()
    }
}

impl Scaler<'_, '_> {
    /// Returns the face metrics in Skrifa's y-up coordinate system.
    pub fn metrics(&self) -> Metrics {
        self.face.font.metrics(self.size, &self.location)
    }

    /// Horizontal advance in pixels before hinting, when the face provides one.
    pub fn linear_advance(&self, glyph: GlyphId) -> Option<f32> {
        self.face.font.glyph_metrics(self.size, &self.location).advance_width(glyph)
    }

    /// Returns the glyph path in Skia's y-down coordinate system.
    /// A blank glyph has an empty path and can still have an advance.
    ///
    /// # Errors
    /// Returns [GlyphError::MissingOutline] if no outline is available or
    /// [GlyphError::Draw] if the font engine cannot draw it.
    pub fn outline(&self, glyph: GlyphId) -> Result<Outline, GlyphError> {
        let glyph = self.face.outlines.get(glyph).ok_or(GlyphError::MissingOutline)?;
        let settings = match &self.hinting {
            Some(hinting) => DrawSettings::hinted(hinting, false),
            None => DrawSettings::unhinted(self.size, &self.location),
        };
        let mut pen = PathPen::default();
        let adjusted = glyph.draw(settings, &mut pen).map_err(GlyphError::Draw)?;
        Ok(Outline {
            segments: pen.segments,
            adjusted_advance: adjusted.advance_width,
            has_overlaps: adjusted.has_overlaps,
        })
    }
}

#[derive(Default)]
struct PathPen {
    segments: Vec<Segment>,
    current: Point,
    open: bool,
}

impl PathPen {
    fn extend(&mut self, segment: Segment, end: Point) {
        if !self.open {
            self.segments.push(Segment::Move(self.current));
            self.open = true;
        }
        self.segments.push(segment);
        self.current = end;
    }
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.current = Point { x, y: -y };
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let end = Point { x, y: -y };
        if end != self.current {
            self.extend(Segment::Line(end), end);
        }
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let control = Point { x: cx, y: -cy };
        let end = Point { x, y: -y };
        if control != self.current || end != self.current {
            self.extend(Segment::Quad(control, end), end);
        }
    }

    fn curve_to(&mut self, cx: f32, cy: f32, dx: f32, dy: f32, x: f32, y: f32) {
        let first = Point { x: cx, y: -cy };
        let second = Point { x: dx, y: -dy };
        let end = Point { x, y: -y };
        if first != self.current || second != self.current || end != self.current {
            self.extend(Segment::Cubic(first, second, end), end);
        }
    }

    fn close(&mut self) {
        if self.open {
            self.segments.push(Segment::Close);
            self.open = false;
        }
    }
}
