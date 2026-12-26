use super::*;

// Minimal TrueType face with a space and a 512-unit square for 'A'.
// The short loca table points the first two glyphs at empty outlines.
fn face() -> [u8; 360] {
    let mut bytes = [0; 360];
    let tables = [
        (b"cmap", 140u32, 52u32), (b"glyf", 192, 24), (b"head", 216, 54),
        (b"hhea", 272, 36), (b"hmtx", 308, 12), (b"loca", 320, 8), (b"maxp", 328, 32),
    ];
    bytes[0..6].copy_from_slice(&[0, 1, 0, 0, 0, 7]);
    for (record, (tag, offset, size)) in bytes[12..].chunks_exact_mut(16).zip(tables) {
        record[..4].copy_from_slice(tag);
        record[8..12].copy_from_slice(&offset.to_be_bytes());
        record[12..].copy_from_slice(&size.to_be_bytes());
    }
    bytes[140..152].copy_from_slice(&[0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12]);
    for (word, value) in bytes[152..192].chunks_exact_mut(4)
        .zip([12u32 << 16, 40, 0, 2, 32, 32, 1, 65, 65, 2]) {
        word.copy_from_slice(&value.to_be_bytes());
    }
    bytes[192..216].copy_from_slice(&[
        0, 1, 0, 0, 0, 0, 2, 0, 2, 0, 0, 3, 0, 0, 49, 17, 33, 17,
        2, 0, 2, 0, 254, 0,
    ]);
    bytes[216..220].copy_from_slice(&0x10000u32.to_be_bytes());
    bytes[228..232].copy_from_slice(&0x5f0f3cf5u32.to_be_bytes());
    bytes[234..236].copy_from_slice(&1024u16.to_be_bytes());
    bytes[272..280].copy_from_slice(&[0, 1, 0, 0, 3, 64, 255, 64]);
    bytes[306..308].copy_from_slice(&3u16.to_be_bytes());
    bytes[308..320].copy_from_slice(&[2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0]);
    bytes[326..328].copy_from_slice(&12u16.to_be_bytes());
    bytes[328..334].copy_from_slice(&[0, 1, 0, 0, 0, 3]);
    bytes
}

#[test]
fn supplied_face_shapes_and_rasterizes_at_quarter_offsets() -> Result<()> {
    let bytes = face();
    let fonts = Fonts::new(&bytes, 0).expect("the test face contains all required shaping tables");
    let mut frame = fonts.frame()?;
    assert_eq!(frame.metrics()?, Metrics { baseline: 13., line_height: 16., space_advance: 4. });
    let a = Glyph { id: 2, advance: 8., x_offset: 0., y_offset: 0. };
    assert_eq!(frame.shape("AA")?, &[a, a]);
    assert_eq!(frame.shape("A")?, &[a]);
    let aligned = frame.mask(a.id, 0)?;
    assert_eq!((aligned.left, aligned.top, aligned.width, aligned.height), (0, -8, 8, 8));
    assert_eq!(aligned.coverage, &[255; 64]);
    for quarter in 1..=3 {
        let mask = frame.mask(a.id, quarter)?;
        assert_eq!((mask.left, mask.top, mask.width, mask.height), (0, -8, 9, 8));
        assert_eq!(mask.coverage.len(), 72);
        assert_eq!(u16::from(mask.coverage[8]), u16::from(quarter) * 255 / 4);
    }
    assert!(frame.mask(1, 0)?.coverage.is_empty());
    Ok(())
}

#[test]
fn cache_hits_do_not_charge_twice_and_failed_misses_preserve_the_entry() -> Result<()> {
    let bytes = face();
    let fonts = Fonts::new(&bytes, 0).expect("the test face contains all required shaping tables");
    let mut frame = Frame::new(&fonts)?;
    frame.coverage = 64;
    assert_eq!(frame.mask(2, 0)?.coverage.len(), 64);
    assert_eq!(frame.coverage, 0);
    assert_eq!(frame.mask(2, 1), Err(Error::Limit));
    assert!(matches!(frame.mask(66, 0), Err(Error::Unsupported(_))));
    assert_eq!(frame.mask(2, 0)?.coverage.len(), 64);
    Ok(())
}

#[test]
fn opening_a_face_preserves_the_failed_read() {
    assert_eq!(Fonts::new(&[], 0).unwrap_err(), ReadError::OutOfBounds);
    let mut bytes = face();
    assert_eq!(Fonts::new(&bytes, 7).unwrap_err(), ReadError::InvalidCollectionIndex(7));
    assert_eq!(Face::try_new(&bytes, 7).unwrap_err(), ReadError::InvalidCollectionIndex(7));
    bytes[234..236].copy_from_slice(&15u16.to_be_bytes());
    assert!(matches!(Fonts::new(&bytes, 0), Err(ReadError::MalformedData(_))));
    bytes[44..48].copy_from_slice(b"heae");
    assert_eq!(Fonts::new(&bytes, 0).unwrap_err(), ReadError::TableIsMissing(web_shaping::Tag::new(b"head")));
}

#[test]
fn invalid_scaling_and_shaping_requests_keep_their_categories() {
    use web_shaping::{InvalidVariation, Tag, Variation};

    let bytes = face();
    let fonts = Fonts::new(&bytes, 0).expect("the test face contains all required shaping tables");
    for pixels in [0., -1., f32::NAN, f32::INFINITY, 32768.] {
        assert_eq!(fonts.outlines.scale(pixels, &[], Hinting::None).unwrap_err(), ScaleError::InvalidSize);
    }
    let tag = Tag::new(b"wght");
    let invalid = fonts.outlines.scale(16., &[(tag, f32::INFINITY)], Hinting::Light).unwrap_err();
    assert_eq!(invalid, ScaleError::InvalidVariation(tag));
    assert_ne!(scale_error(invalid), scale_error(ScaleError::InvalidSize));
    assert_eq!(fonts.face.instance(&[Variation { tag, value: f32::NAN }]).unwrap_err(), InvalidVariation);
    let instance = fonts.face.instance(&[]).expect("the default location has no variation overrides");
    let run = TextRun {
        text: "A", direction: Direction::Invalid, language: None, script: None, features: &[],
    };
    assert_eq!(instance.shape(run), Err(ShapeError::InvalidDirection));
}

#[test]
fn missing_outlines_invalid_masks_and_drawing_errors_are_distinct() {
    use std::error::Error as _;

    let bytes = face();
    let face = Face::try_new(&bytes, 0).expect("the test face has a valid font directory");
    let scaler = face.scale(4096., &[], Hinting::None).expect("4096 is a valid outline size");
    let error = |id| rasterize(&scaler, GlyphId::new(id), MaskFormat::Grayscale, SubpixelOffset::default()).unwrap_err();
    let oversized = error(2);
    assert!(matches!(oversized, MaskError::InvalidBounds));
    assert_eq!(mask_error(oversized), Error::Limit);
    let missing = error(3);
    assert!(matches!(missing, MaskError::Glyph(GlyphError::MissingOutline)));
    let draw = MaskError::Glyph(GlyphError::Draw(DrawError::InvalidAnchorPoint(GlyphId::new(2), 8)));
    assert!(draw.source().and_then(|glyph| glyph.source()).is_some_and(|e| e.is::<DrawError>()));
    assert_ne!(mask_error(missing), mask_error(draw));
    assert_eq!(mask_error(MaskError::Glyph(GlyphError::Draw(DrawError::InsufficientMemory))), Error::Limit);
}

#[test]
fn unsupported_shapes_are_distinct_from_limits() -> Result<()> {
    let bytes = face();
    let fonts = Fonts::new(&bytes, 0).expect("the test face contains all required shaping tables");
    let mut frame = fonts.frame()?;
    assert_eq!(shape_error(ShapeError::BufferCapacity), Error::Limit);
    assert!(matches!(shape_error(ShapeError::InvalidDirection), Error::Unsupported(_)));
    assert_eq!(frame.mask(2, 4), Err(Error::Limit));
    assert!(matches!(frame.mask(3, 0), Err(Error::Unsupported(_))));
    assert!(matches!(frame.shape("B"), Err(Error::Unsupported(_))));
    assert_eq!(frame.shape(&"A".repeat(4097)), Err(Error::Limit));
    let word = "A".repeat(4096);
    for _ in 0..16 { assert_eq!(frame.shape(&word)?.len(), word.len()); }
    assert_eq!(frame.shape("A"), Err(Error::Limit));
    assert_eq!(fonts.frame()?.shape("A")?.len(), 1);
    Ok(())
}
