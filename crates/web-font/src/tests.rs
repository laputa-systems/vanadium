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
    let fonts = Fonts::new(&bytes, 0)?;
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
    let fonts = Fonts::new(&bytes, 0)?;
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
fn unsupported_shapes_and_bad_faces_are_distinct_from_limits() -> Result<()> {
    assert!(matches!(Fonts::new(&[], 0), Err(Error::Unsupported(_))));
    let bytes = face();
    assert!(matches!(Fonts::new(&bytes, 1), Err(Error::Unsupported(_))));
    let fonts = Fonts::new(&bytes, 0)?;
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
