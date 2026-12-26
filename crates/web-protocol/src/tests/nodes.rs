use super::*;
use NodeKind::*;

fn node(key: u32, parent: u32, kind: NodeKind) -> Node {
    Node { key: NonZeroU32::new(key).unwrap(), parent, kind }
}

fn element(key: u32, parent: u32) -> Node {
    node(key, parent, Element { tag: "p".into(), attributes: vec![] })
}

#[test]
fn selector_attachments_and_descendant_indices() {
    let id = ID;
    let scope = 7;
    let query = ToPage::Query { id, scope, bytes: 0 };
    assert_eq!(query.attachment_len(), Ok(Some(0)));
    assert_eq!(Utf16::Selector.decode(&[]), Ok(vec![]));
    for index in [0, 1, 7, 8, MAX_NODES as u32 - 1] {
        let reply = FromPage::Selected { id, node: NonZeroU32::new(index) };
        assert_eq!(reply.attachment_len(), Ok(None));
        assert_eq!(reply.validate_reply(&query).is_ok(), index == 0 || index > scope);
    }
    let units = vec![0xd800; MAX_SELECTOR / 2];
    let mut bytes = Utf16::Selector.encode(&units).unwrap();
    assert_eq!(Utf16::Selector.decode(&bytes), Ok(units));
    bytes.push(0);
    assert_eq!(Utf16::Selector.decode(&bytes), Err(Error::AttachmentTooLarge));
    let request = ToPage::Query { id, scope, bytes: MAX_SELECTOR as u32 };
    assert_eq!(request.attachment_len(), Ok(Some(MAX_SELECTOR)));
    for (len, error) in [(1, Error::OddUtf16Length), (MAX_SELECTOR as u32 + 2, Error::AttachmentTooLarge)] {
        let mut packet = request.encode().unwrap();
        packet[17..].copy_from_slice(&len.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(error));
        assert_eq!(ToPage::Query { id, scope, bytes: len }.encode(), Err(error));
    }
}

#[test]
fn invalid_indices_and_impossible_attachment_sizes_fail_on_both_wire_paths() {
    let id = ID;
    let limit = MAX_NODES as u32;
    for index in [limit, u32::MAX] {
        for request in [ToPage::OuterHtml { id, node: index }, ToPage::Query { id, scope: index, bytes: 0 }] {
            assert_eq!(request.encode(), Err(Error::InvalidNode));
        }
        for request in [ToPage::OuterHtml { id, node: limit - 1 }, ToPage::Query { id, scope: 0, bytes: 0 }] {
            let mut packet = request.encode().unwrap();
            packet[13..17].copy_from_slice(&index.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidNode));
        }
        let mut packet = FromPage::Selected { id, node: None }.encode().unwrap();
        packet[13..].copy_from_slice(&index.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidNode));
        assert_eq!(FromPage::Selected { id, node: NonZeroU32::new(index) }.encode(), Err(Error::InvalidNode));
    }
    let mut packet = FromPage::Snapshot { id, bytes: MAX_DOM as u32 }.encode().unwrap();
    for (bytes, error) in [(0u32, Error::InvalidSnapshot), (27, Error::InvalidSnapshot),
                           (MAX_DOM as u32 + 1, Error::AttachmentTooLarge)] {
        packet[13..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(error));
        assert_eq!(FromPage::Snapshot { id, bytes }.encode(), Err(error));
    }
    let cause: &dyn std::error::Error = &Failure::Limit;
    assert_eq!(cause.downcast_ref::<Failure>(), Some(&Failure::Limit));
}

#[test]
fn snapshot_wire_has_exact_framing_and_ordered_utf8_data() {
    let nodes = [
        node(1, 0, Document), node(9, 0, Doctype),
        node(3, 0, Element { tag: "p".into(), attributes: vec![("z".into(), "é".into()), ("a".into(), "".into())] }),
        node(2, 2, Text("猫".into())), node(8192, 0, Comment("".into())),
    ];
    let mut bytes = encode_snapshot(&nodes).unwrap();
    assert_eq!(bytes, b"VS\x02\x05\0\0\0\
        \x01\0\0\0\0\0\0\0\x01\x09\0\0\0\0\0\0\0\x02\
        \x03\0\0\0\0\0\0\0\x03\x01p\x02\x01z\x02\0\0\0\xc3\xa9\x01a\0\0\0\0\
        \x02\0\0\0\x02\0\0\0\x04\x03\0\0\0\xe7\x8c\xab\
        \0\x20\0\0\0\0\0\0\x05\0\0\0\0");
    assert_eq!(decode_snapshot(&bytes).unwrap(), nodes);
    for end in 0..bytes.len() {
        assert_eq!(decode_snapshot(&bytes[..end]), Err(Error::Truncated), "prefix {end}");
    }
    for i in [35, 38, 43, 64] {
        let mut bad = bytes.clone();
        bad[i] = 255;
        assert_eq!(decode_snapshot(&bad), Err(Error::InvalidUtf8), "offset {i}");
    }
    for (i, value) in [(0, 0), (2, 3), (11, 1), (15, 0), (24, 6), (34, 129), (36, 65), (37, 0), (46, b'z')] {
        let mut bad = bytes.clone();
        bad[i] = value;
        assert!(decode_snapshot(&bad).is_err(), "offset {i}");
    }
    for offset in [3, 39, 55, 60] {
        let mut bad = bytes.clone();
        bad[offset..offset + 4].fill(255);
        assert!(decode_snapshot(&bad).is_err());
    }
    bytes.push(0);
    assert_eq!(decode_snapshot(&bytes), Err(Error::TrailingData));
}

#[test]
fn document_structure_and_preorder_are_checked_without_recursion() {
    let doc = node(1, 0, Document);
    let dt = node(3, 0, Doctype);
    let root = element(2, 0);
    let text = node(3, 1, Text("".into()));
    let comment = node(3, 1, Comment("".into()));
    for nodes in [
        vec![], vec![doc.clone()], vec![node(1, 1, Document), root.clone()],
        vec![element(1, 0), root.clone()], vec![doc.clone(), root.clone(), node(3, 0, Document)],
        vec![doc.clone(), root.clone(), element(3, 0)], vec![doc.clone(), dt.clone(), node(4, 0, Doctype), root.clone()],
        vec![doc.clone(), root.clone(), dt.clone()], vec![doc.clone(), root.clone(), node(3, 1, Doctype)],
        vec![doc.clone(), dt, element(4, 1), root.clone()], vec![doc.clone(), node(3, 0, Text("".into())), root.clone()],
        vec![doc.clone(), root.clone(), text, element(4, 2)], vec![doc.clone(), root.clone(), comment, element(4, 2)],
        vec![doc.clone(), root.clone(), element(3, 3)], vec![doc.clone(), root.clone(), element(3, 2)],
        vec![doc.clone(), root.clone(), element(3, 1), element(4, 1), element(5, 2)],
    ] {
        assert_eq!(encode_snapshot(&nodes), Err(Error::InvalidSnapshot), "{nodes:?}");
    }
    let mut nodes = vec![doc, root, element(3, 1), element(4, 1), element(5, 3)];
    let mut bad = encode_snapshot(&nodes).unwrap();
    let last = bad.len() - 8;
    bad[last] = 2;
    assert_eq!(decode_snapshot(&bad), Err(Error::InvalidSnapshot));
    while nodes.len() < MAX_NODES { nodes.push(element(nodes.len() as u32 + 1, nodes.len() as u32 - 1)); }
    assert_eq!(decode_snapshot(&encode_snapshot(&nodes).unwrap()).unwrap(), nodes);
    nodes.push(element(MAX_NODES as u32 + 1, 1));
    assert_eq!(encode_snapshot(&nodes), Err(Error::InvalidSnapshot));
}

#[test]
fn exact_snapshot_size_and_name_limits() {
    let mut nodes = [node(1, 0, Document), element(2, 0), node(3, 1, Text(String::new()))];
    let overhead = encode_snapshot(&nodes).unwrap().len();
    nodes[2] = node(3, 1, Text("a".repeat(MAX_DOM - overhead)));
    let mut bytes = encode_snapshot(&nodes).unwrap();
    assert_eq!(bytes.len(), MAX_DOM);
    assert_eq!(decode_snapshot(&bytes).unwrap(), nodes);
    bytes.push(0);
    assert_eq!(decode_snapshot(&bytes), Err(Error::AttachmentTooLarge));
    nodes[2] = node(3, 1, Text("a".repeat(MAX_DOM - overhead + 1)));
    assert_eq!(encode_snapshot(&nodes), Err(Error::AttachmentTooLarge));

    let attributes = (0..64).map(|n| (format!("{n:0128}"), String::new())).collect();
    nodes[1] = node(2, 0, Element { tag: "a".repeat(128), attributes });
    assert_eq!(decode_snapshot(&encode_snapshot(&nodes[..2]).unwrap()).unwrap(), nodes[..2]);
    for bad in ["", "a b", "A", "x/y", "z\0", &"a".repeat(129)] {
        let tree = [node(1, 0, Document), node(2, 0, Element { tag: bad.into(), attributes: vec![] })];
        assert_eq!(encode_snapshot(&tree), Err(Error::InvalidSnapshot));
    }
    let NodeKind::Element { attributes, .. } = &mut nodes[1].kind else { unreachable!() };
    attributes.push(("id".into(), String::new()));
    assert_eq!(encode_snapshot(&nodes[..2]), Err(Error::InvalidSnapshot));
}

#[test]
fn snapshot_keys_are_unique_bounded_and_independent_of_preorder() {
    let nodes = [node(1, 0, Document), element(8192, 0), element(7, 1), element(3, 1)];
    let bytes = encode_snapshot(&nodes).unwrap();
    assert_eq!(decode_snapshot(&bytes).unwrap(), nodes);
    for (index, offset, key) in [(0,7,2u32), (1,16,1), (2,28,8192), (3,40,7), (3,40,8193), (3,40,u32::MAX)] {
        let mut invalid = nodes.clone();
        invalid[index].key = NonZeroU32::new(key).unwrap();
        assert_eq!(encode_snapshot(&invalid), Err(Error::InvalidSnapshot));
        let mut bad = bytes.clone();
        bad[offset..offset + 4].copy_from_slice(&key.to_le_bytes());
        assert_eq!(decode_snapshot(&bad), Err(Error::InvalidSnapshot));
    }
    let mut zero = bytes;
    zero[28..32].fill(0);
    assert_eq!(decode_snapshot(&zero), Err(Error::InvalidSnapshot));
    let old = b"VS\x01\x02\0\0\0\0\0\0\0\x01\0\0\0\0\x03\x01p\0";
    assert_eq!(decode_snapshot(old), Err(Error::InvalidHeader));
    let minimum = encode_snapshot(&nodes[..2]).unwrap();
    assert_eq!(minimum.len(), 28);
    let reply = FromPage::Snapshot { id: ID, bytes: 28 };
    assert_eq!(reply.attachment_len(), Ok(Some(28)));
}
