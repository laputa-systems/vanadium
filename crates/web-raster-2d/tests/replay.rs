use web_raster_2d::{InvalidSurface, ReplayError, replay_frame, replay_serialized};

fn operation<const N: usize>(kind: u8) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..4].copy_from_slice(&((N as u32) << 8 | u32::from(kind)).to_le_bytes());
    bytes
}

fn red_fill() -> [u8; 80] {
    let mut op = operation(18);
    op[4..8].copy_from_slice(&1_f32.to_le_bytes());
    op[16..20].copy_from_slice(&1_f32.to_le_bytes());
    op[24..28].copy_from_slice(&4_f32.to_le_bytes());
    op[29] = 3;
    op[32..36].copy_from_slice(&(-1_f32).to_le_bytes());
    op[64..68].copy_from_slice(&2_f32.to_le_bytes());
    op[68..72].copy_from_slice(&1_f32.to_le_bytes());
    op
}

#[test]
fn integer_paint_stream_preserves_clip_restore_and_clear() {
    let mut stream = operation::<16>(26).to_vec();
    stream.extend(red_fill());
    stream.extend(operation::<16>(29));
    let mut clip = operation::<32>(2);
    clip[12..16].copy_from_slice(&1_f32.to_le_bytes());
    clip[16..20].copy_from_slice(&1_f32.to_le_bytes());
    clip[20] = 1;
    stream.extend(clip);
    let mut clear = operation::<32>(8);
    clear[20] = 1;
    stream.extend(clear);
    let image = replay_serialized(2, 1, &stream).unwrap();
    assert_eq!(image.pixels(), [0, 0, 0, 0, 255, 0, 0, 255]);
    stream.extend(operation::<16>(27));
    stream.extend(clear);
    assert_eq!(replay_serialized(2, 1, &stream).unwrap().pixels(), [0; 8]);
    assert_eq!(replay_serialized(2, 1, &[]).unwrap().pixels(), [0; 8]);
}

#[test]
fn capture_limit_precedes_operation_decoding_and_surface_allocation() {
    let limit = 1 << 20;
    let save = operation::<16>(29);
    let mut bytes = save.repeat(limit / save.len());
    assert_eq!(replay_serialized(1, 1, &bytes).unwrap().pixels(), [0; 4]);
    bytes[..80].copy_from_slice(&red_fill());
    assert_eq!(replay_serialized(1, 1, &bytes).unwrap().pixels(), [255, 0, 0, 255]);
    bytes.extend(save);
    for len in [limit + 1, bytes.len()] {
        assert_eq!(replay_serialized(1, 1, &bytes[..len]), Err(ReplayError::Malformed { offset: limit }));
    }
    bytes[0] = 255;
    assert_eq!(replay_serialized(0, 0, &bytes), Err(ReplayError::Malformed { offset: limit }));
}

#[test]
fn bad_records_report_the_start_of_the_first_bad_operation() {
    let mut bytes = operation::<16>(29).to_vec();
    bytes.extend(red_fill());
    let malformed = Err(ReplayError::Malformed { offset: 16 });
    for end in 17..bytes.len() {
        assert_eq!(replay_serialized(1, 1, &bytes[..end]), malformed);
    }
    for size in [0_u32, 4, 15, 17, 79, 96, 0xfffff0] {
        bytes[16..20].copy_from_slice(&((size << 8) | 18).to_le_bytes());
        assert_eq!(replay_serialized(1, 1, &bytes), malformed);
    }
    bytes[16..].copy_from_slice(&red_fill());
    bytes[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(replay_serialized(1, 1, &bytes), Err(ReplayError::Unsupported { offset: 16, op: 18 }));
    bytes[16] = 255;
    assert_eq!(replay_serialized(0, 0, &bytes), Err(ReplayError::Unsupported { offset: 16, op: 255 }));
    assert_eq!(replay_serialized(0, 1, &[]), Err(ReplayError::Surface(InvalidSurface)));
}

#[test]
fn frame_and_display_list_have_distinct_framing() {
    let mut frame = String::from("quad 1 1 0 0 1 1 0 0 1 1 1 0 0 0 1 0 0 0 1 1 1\nsolid 1 0 0 1\nend");
    frame.extend(std::iter::repeat_n(' ', (1 << 20) - frame.len()));
    assert_eq!(replay_frame(&frame).unwrap().pixels(), [255, 0, 0, 255]);
    assert_eq!(replay_serialized(1, 1, frame.as_bytes()), Err(ReplayError::Malformed { offset: 0 }));
    frame.push(' ');
    assert_eq!(replay_frame(&frame).unwrap_err().line, 1);
    assert!(replay_frame(std::str::from_utf8(&operation::<16>(29)).unwrap()).is_err());
}
