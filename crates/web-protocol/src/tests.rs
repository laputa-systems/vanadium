use super::*;

const ID: NonZeroU64 = NonZeroU64::MIN;

fn commit(path: &str, bytes: u32) -> ToPage {
    ToPage::Commit { id: ID, path: path.into(), bytes }
}

fn corruptions<T: fmt::Debug + PartialEq>(packet: &[u8], decode: fn(&[u8]) -> Result<T, Error>) {
    for end in 0..packet.len() {
        assert_eq!(decode(&packet[..end]), Err(Error::Truncated), "prefix {end}");
    }
    let mut bytes = packet.to_vec();
    bytes.push(0);
    assert_eq!(decode(&bytes), Err(Error::TrailingData));
    bytes.pop();
    for (index, error) in [
        (0, Error::InvalidHeader), (1, Error::InvalidHeader), (2, Error::InvalidHeader),
        (3, Error::WrongDirection), (4, Error::UnknownTag(255)),
    ] {
        bytes[index] = 255;
        assert_eq!(decode(&bytes), Err(error));
        bytes[index] = packet[index];
    }
    bytes[5..13].fill(0);
    assert_eq!(decode(&bytes), Err(Error::ZeroId));
    assert_eq!(decode(&[0; MAX_PACKET + 1]), Err(Error::PacketTooLarge));
}

#[test]
fn version_one_browser_packets() {
    let id = NonZeroU64::new(0x0807_0605_0403_0201).unwrap();
    for (request, packet, size) in [
        (ToPage::Commit { id, path: "/é".into(), bytes: 0x0001_0203 },
            &b"VP\x01\x01\x01\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\x00\x03\x00/\xc3\xa9"[..], Some(0x0001_0203)),
        (ToPage::Render { id, width: 800, height: 600 },
            &b"VP\x01\x01\x02\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\x00\x00\x58\x02\x00\x00"[..], None),
        (ToPage::Stop { id }, &b"VP\x01\x01\x03\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
    ] {
        assert_eq!(request.id(), id);
        assert_eq!(request.attachment_len(), Ok(size));
        assert_eq!(request.encode().unwrap(), packet);
        assert_eq!(ToPage::decode(packet), Ok(request));
        assert_eq!(FromPage::decode(packet), Err(Error::WrongDirection));
        corruptions(packet, ToPage::decode);
    }
}

#[test]
fn version_one_page_packets() {
    let id = NonZeroU64::MAX;
    for (reply, payload, size) in [
        (FromPage::Loaded { id, bytes: 0x10_20 }, &[1u8, 0x20, 0x10, 0, 0][..], Some(0x10_20)),
        (FromPage::Frame { id, width: 512, height: 3 }, &[2, 0, 2, 0, 0, 3, 0, 0, 0][..], Some(6144)),
        (FromPage::Failed { id, reason: Failure::Unsupported }, &[3, 1][..], None),
        (FromPage::Failed { id, reason: Failure::Resource }, &[3, 2][..], None),
        (FromPage::Failed { id, reason: Failure::Limit }, &[3, 3][..], None),
        (FromPage::Failed { id, reason: Failure::Internal }, &[3, 4][..], None),
        (FromPage::Stopped { id }, &[4][..], None),
    ] {
        let mut packet = b"VP\x01\x02".to_vec();
        packet.push(payload[0]);
        packet.extend([255; 8]);
        packet.extend(&payload[1..]);
        assert_eq!(reply.id(), id);
        assert_eq!(reply.attachment_len(), Ok(size));
        assert_eq!(reply.encode().unwrap(), packet);
        assert_eq!(FromPage::decode(&packet), Ok(reply));
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, FromPage::decode);
    }
    let mut packet = FromPage::Failed { id, reason: Failure::Internal }.encode().unwrap();
    for bad in [0, 5, 255] {
        packet[13] = bad;
        assert_eq!(FromPage::decode(&packet), Err(Error::UnknownFailure(bad)));
    }
}

#[test]
fn decoded_paths_are_bounded_by_utf8_bytes_and_never_decoded_twice() {
    for path in ["/", "/a/", "/a b/é", "/%2f/%2e/%00/%"] {
        let request = commit(path, 0);
        assert_eq!(ToPage::decode(&request.encode().unwrap()), Ok(request));
    }
    let mut path = format!("/a{}", "é".repeat((MAX_PATH - 2) / 2));
    let request = commit(&path, MAX_HTML as u32);
    let packet = request.encode().unwrap();
    assert_eq!(packet.len(), MAX_PACKET);
    assert_eq!(ToPage::decode(&packet), Ok(request));
    path.push('a');
    assert_eq!(commit(&path, 0).encode(), Err(Error::InvalidPath));
    for path in ["", "a", "https://a", "//a", "/a//b", "/.", "/a/..", "/a/../b",
                 "/a\\b", "/x?q", "/#a", "/\0", "/\n", "/\u{80}"] {
        assert_eq!(commit(path, 0).encode(), Err(Error::InvalidPath));
        let mut packet = commit("/", 0).encode().unwrap();
        packet.truncate(17);
        packet.extend((path.len() as u16).to_le_bytes());
        packet.extend(path.as_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidPath));
    }
    let mut packet = commit("/a", 0).encode().unwrap();
    packet[20] = 0xff;
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidUtf8));
    packet[17..19].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(ToPage::decode(&packet), Err(Error::Truncated));
    packet[17..19].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(ToPage::decode(&packet), Err(Error::TrailingData));
}

#[test]
fn zero_byte_attachments_still_require_one_handle_and_oversize_is_rejected() {
    for size in [0, MAX_HTML] {
        let request = commit("/", size as u32);
        assert_eq!(request.attachment_len(), Ok(Some(size)));
        assert_eq!(ToPage::decode(&request.encode().unwrap()), Ok(request));
    }
    for size in [0, MAX_DOM] {
        let reply = FromPage::Loaded { id: ID, bytes: size as u32 };
        assert_eq!(reply.attachment_len(), Ok(Some(size)));
        assert_eq!(FromPage::decode(&reply.encode().unwrap()), Ok(reply));
    }
    for bytes in [MAX_HTML as u32 + 1, u32::MAX] {
        assert_eq!(commit("/", bytes).encode(), Err(Error::AttachmentTooLarge));
        let mut packet = commit("/", 0).encode().unwrap();
        packet[13..17].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::AttachmentTooLarge));
    }
    for bytes in [MAX_DOM as u32 + 1, u32::MAX] {
        assert_eq!(FromPage::Loaded { id: ID, bytes }.encode(), Err(Error::AttachmentTooLarge));
        let mut packet = FromPage::Loaded { id: ID, bytes: 0 }.encode().unwrap();
        packet[13..17].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::AttachmentTooLarge));
    }
}

#[test]
fn frame_size_checks_area_before_multiplying_by_four() {
    let id = ID;
    for (width, height) in [(1, 1), (MAX_PIXELS as u32, 1), (1024, 2048)] {
        let request = ToPage::Render { id, width, height };
        let reply = FromPage::Frame { id, width, height };
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(reply.attachment_len(), Ok(Some((width * height * 4) as usize)));
        assert_eq!(reply.validate_reply(&request), Ok(()));
    }
    for (width, height) in [(0, 1), (1, 0), (0, 0), (1, MAX_PIXELS as u32 + 1),
                            (65537, 65536), (u32::MAX, u32::MAX)] {
        assert_eq!(ToPage::Render { id, width, height }.encode(), Err(Error::InvalidDimensions));
        assert_eq!(FromPage::Frame { id, width, height }.encode(), Err(Error::InvalidDimensions));
        let mut packet = ToPage::Render { id, width: 1, height: 1 }.encode().unwrap();
        packet[13..17].copy_from_slice(&width.to_le_bytes());
        packet[17..21].copy_from_slice(&height.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
        packet[3] = 2;
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidDimensions));
    }
}

#[test]
fn valid_packets_can_be_impossible_replies() {
    let id = ID;
    let requests = [commit("/", 0), ToPage::Render { id, width: 3, height: 2 }, ToPage::Stop { id }];
    for (reply, allowed) in [
        (FromPage::Loaded { id, bytes: 1 }, [true, false, false]),
        (FromPage::Frame { id, width: 3, height: 2 }, [false, true, false]),
        (FromPage::Failed { id, reason: Failure::Resource }, [true, true, false]),
        (FromPage::Stopped { id }, [false, false, true]),
        (FromPage::Frame { id, width: 2, height: 3 }, [false; 3]),
        (FromPage::Stopped { id: NonZeroU64::MAX }, [false; 3]),
        (FromPage::Failed { id: NonZeroU64::MAX, reason: Failure::Internal }, [false; 3]),
    ] {
        for (request, valid) in requests.iter().zip(allowed) {
            let expected = if valid { Ok(()) } else { Err(Error::UnexpectedReply) };
            assert_eq!(reply.validate_reply(request), expected);
        }
    }
}
