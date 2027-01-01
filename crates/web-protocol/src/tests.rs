use super::*;

const ID: NonZeroU64 = NonZeroU64::MIN;

fn identity() -> Identity {
    Identity::new("A".into(), "B".into(), vec!["fr".into(), "é".into()]).unwrap()
}

fn emulation(id: NonZeroU64) -> ToPage {
    ToPage::Emulate { id, width: 800, height: 600, locale: "fr-CA".into(), time_zone: "UTC".into() }
}

#[test]
fn emulation_rejects_invalid_identifiers_and_frame_limits() {
    let request = |width, locale: &str, zone: &str| ToPage::Emulate {
        id: ID, width, height: 600, locale: locale.into(), time_zone: zone.into(),
    };
    for width in [0, u32::MAX] {
        assert_eq!(request(width, "en-US", "UTC").encode(), Err(Error::InvalidDimensions));
    }
    for value in ["", "a b", "a.b", "é", "a\0b", &"x".repeat(129)] {
        assert_eq!(request(1, value, "UTC").encode(), Err(Error::InvalidEmulation));
        assert_eq!(request(1, "en", value).encode(), Err(Error::InvalidEmulation));
    }
    assert_eq!(request(1, "en--US", "UTC").encode(), Err(Error::InvalidEmulation));
    assert_eq!(request(1, "en", "America//Detroit").encode(), Err(Error::InvalidEmulation));
    for zone in ["America/Los_Angeles", "Etc/GMT+1", &"x".repeat(128)] {
        let change = request(1920, "en-US", zone);
        assert_eq!(ToPage::decode(&change.encode().unwrap()), Ok(change));
    }
    let mut packet = emulation(ID).encode().unwrap();
    *packet.last_mut().unwrap() = 0;
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidEmulation));
    assert_eq!(FromPage::Emulated { id: NonZeroU64::MAX }.validate_reply(&emulation(ID)), Err(Error::UnexpectedReply));
}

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
fn frame_records_are_directional_and_bound_to_their_turn() {
    let payload = FrameMessage::parse(&[3, 1]).unwrap();
    let viewport = FrameViewport::new(160, 80).unwrap();
    let open = FrameAction::Open { address: "http://localhost:8001/child".into(), viewport };
    let mut packet = FromPage::RemoteFrame { id: ID, action: open.clone() }.encode().unwrap();
    for (width, height) in [(0_u32, 1_u32), (1, 0), (1, 8193), (8193, 1), (2048, 1025), (u32::MAX, u32::MAX)] {
        packet[13..17].copy_from_slice(&width.to_le_bytes());
        packet[17..21].copy_from_slice(&height.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidDimensions));
    }
    assert!(FrameViewport::new(8192, 256).is_ok());
    let take = ToPage::TakeRequest { id: ID };
    for action in [open, FrameAction::Post(payload.clone()), FrameAction::Remove, FrameAction::Reload] {
        let reply = FromPage::RemoteFrame { id: ID, action };
        let bytes = reply.encode().unwrap();
        assert_eq!(FromPage::decode(&bytes), Ok(reply.clone()));
        corruptions(&bytes, FromPage::decode);
        assert_eq!(reply.validate_reply(&take), Ok(()));
        assert_eq!(reply.validate_reply(&ToPage::Stop { id: ID }), Err(Error::UnexpectedReply));
    }
    for (tag, event) in [(69, FrameEvent::Loaded), (75, FrameEvent::BeforeUnload), (68, FrameEvent::Post(payload))] {
        let request = ToPage::RemoteFrame { id: ID, event };
        let bytes = request.encode().unwrap();
        assert_eq!(bytes[4], tag);
        assert_eq!(ToPage::decode(&bytes), Ok(request.clone()));
        corruptions(&bytes, ToPage::decode);
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&request), Ok(()));
        assert_eq!(FromPage::Idle { id: ID }.validate_reply(&request), Err(Error::UnexpectedReply));
    }
    let bad = FrameAction::Open { address: "http://user@localhost/child".into(), viewport };
    assert_eq!(FromPage::RemoteFrame { id: ID, action: bad }.encode(), Err(Error::InvalidReference));
    let message = FrameMessage::parse(&[1]).unwrap();
    let mut bytes = FromPage::RemoteFrame { id: ID, action: FrameAction::Post(message) }.encode().unwrap();
    *bytes.last_mut().unwrap() = 18;
    assert_eq!(FromPage::decode(&bytes), Err(Error::InvalidFrame));
    bytes[3] = take.encode().unwrap()[3];
    assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidFrame));
}

#[test]
fn function_calls_bind_earlier_objects_and_validate_the_single_attachment() {
    let id = NonZeroU64::new(9).unwrap();
    let call = |receiver, mode, declaration, arguments| ToPage::CallFunction {
        id, receiver, mode, declaration, arguments,
    };
    let borrowed = NonZeroU64::new(3).unwrap();
    let arguments = vec![CallArgument::Undefined, CallArgument::Object(borrowed), CallArgument::Json { bytes: 14 }];
    for receiver in [Some(ID), None] {
        for mode in [CallMode::Handle, CallMode::Value, CallMode::AwaitValue] {
            let request = call(receiver, mode, 44, arguments.clone());
            let packet = request.encode().unwrap();
            assert_eq!(packet[4], 78);
            assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
            assert_eq!(request.attachment_len(), Ok(Some(58)));
            for pos in 0..packet.len() { assert!(ToPage::decode(&packet[..pos]).is_err()); }
            for position in [12, 13, 14] {
                let mut invalid = packet.clone();
                invalid[wire::HEADER + position] = 255;
                assert_eq!(ToPage::decode(&invalid), Err(Error::InvalidCall));
            }
            for (reply, ok) in [
                (FromPage::Evaluated { id, value: Primitive::Null }, true),
                (FromPage::Retained { id, kind: ObjectKind::Array }, mode == CallMode::Handle),
                (FromPage::EvaluationPending { id }, mode == CallMode::AwaitValue),
                (FromPage::ValueError { id, reason: ValueFailure::Unsupported }, mode != CallMode::Handle),
                (FromPage::ObjectReleased { id }, false),
            ] {
                assert_eq!(reply.validate_reply(&request).is_ok(), ok);
            }
        }
    }
    let json = |length, bytes| call(None, CallMode::Value, length, vec![CallArgument::Json { bytes }]).attachment_len();
    assert_eq!(json(2, MAX_SCRIPT as u32 - 2), Ok(Some(MAX_SCRIPT)));
    assert_eq!(json(2, MAX_SCRIPT as u32), Err(Error::AttachmentTooLarge));
    assert_eq!(json(2, u32::MAX - 1), Err(Error::AttachmentTooLarge));
    assert_eq!(json(3, 3), Err(Error::OddUtf16Length));
    assert_eq!(json(0, 2), Err(Error::InvalidCall));
    assert_eq!(json(2, 0), Err(Error::InvalidCall));
    let many = |count| call(None, CallMode::Value, 2, vec![CallArgument::Object(ID); count]);
    assert_eq!(ToPage::decode(&many(MAX_CALL_ARGUMENTS).encode().unwrap()), Ok(many(MAX_CALL_ARGUMENTS)));
    for invalid in [
        many(MAX_CALL_ARGUMENTS + 1),
        call(Some(id), CallMode::Value, 2, vec![]),
        call(None, CallMode::Value, 2, vec![CallArgument::Object(id)]),
        ToPage::ReleaseObject { id, object: id },
    ] {
        assert_eq!(invalid.encode(), Err(Error::InvalidCall));
    }
}

#[test]
fn remote_object_replies_require_the_matching_request_and_kind() {
    let id = NonZeroU64::new(5).unwrap();
    let inspect = ToPage::Retain { id, bytes: 4 };
    let release = ToPage::ReleaseObject { id, object: ID };
    for request in [&inspect, &release] {
        assert_eq!(&ToPage::decode(&request.encode().unwrap()).unwrap(), request);
    }
    let released = FromPage::ObjectReleased { id };
    assert_eq!(FromPage::decode(&released.encode().unwrap()), Ok(released.clone()));
    assert_eq!(released.validate_reply(&inspect), Err(Error::UnexpectedReply));
    assert_eq!(released.validate_reply(&release), Ok(()));
    for kind in [ObjectKind::Object, ObjectKind::Function, ObjectKind::Array, ObjectKind::Node, ObjectKind::Promise] {
        let retained = FromPage::Retained { id, kind };
        let mut packet = retained.encode().unwrap();
        assert_eq!(FromPage::decode(&packet), Ok(retained.clone()));
        assert_eq!(retained.validate_reply(&inspect), Ok(()));
        assert_eq!(retained.validate_reply(&release), Err(Error::UnexpectedReply));
        assert_eq!(retained.validate_reply(&ToPage::EvaluateByValue { id, bytes: 4 }), Err(Error::UnexpectedReply));
        packet[wire::HEADER] = 5;
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidCall));
    }
}

#[test]
fn local_frames_bind_live_keys_to_distinct_fetches_in_tree_order() {
    let request = ToPage::LocalFrames { id: ID };
    let packet = request.encode().unwrap();
    assert_eq!(packet[4], 76);
    assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
    corruptions(&packet, ToPage::decode);
    let first = LocalFrame { key: ID, document: FrameDocument::Fetched(NonZeroU32::MIN), name: "π".into() };
    let second = LocalFrame { key: ID.checked_add(1).unwrap(), document: FrameDocument::Blank, name: String::new() };
    let third = LocalFrame { key: ID.checked_add(2).unwrap(), document: FrameDocument::Inline, name: "π".into() };
    let reply = |frames| FromPage::LocalFrames { id: ID, frames };
    for frames in [vec![], vec![second.clone(), first.clone(), third.clone()]] {
        let response = reply(frames);
        let bytes = response.encode().unwrap();
        assert_eq!(bytes[4], 76);
        assert_eq!(FromPage::decode(&bytes), Ok(response.clone()));
        corruptions(&bytes, FromPage::decode);
        assert_eq!(response.validate_reply(&request), Ok(()));
        assert_eq!(response.validate_reply(&ToPage::Snapshot { id: ID }), Err(Error::UnexpectedReply));
        assert_eq!(response.attachment_len(), Ok(None));
    }
    let bad = Err(Error::InvalidFrame);
    assert_eq!(reply(vec![first.clone(), LocalFrame { key: first.key, ..third }]).encode(), bad);
    assert_eq!(reply(vec![first.clone(), LocalFrame { document: first.document, ..second }]).encode(), bad);
    let mut bytes = reply(vec![first]).encode().unwrap();
    let record = wire::HEADER + 1;
    assert_eq!(&bytes[record + 8..record + 15], &[2, 1, 0, 0, 0, 2, 0]);
    for (pos, value, reason) in [
        (wire::HEADER, 17, Error::InvalidFrame),
        (record, 0, Error::ZeroSerial),
        (record + 8, 3, Error::InvalidFrame),
        (record + 9, 0, Error::ZeroSerial),
        (record + 15, 0xff, Error::InvalidUtf8),
    ] {
        let saved = bytes[pos];
        bytes[pos] = value;
        assert_eq!(FromPage::decode(&bytes), Err(reason));
        bytes[pos] = saved;
    }
}

#[test]
fn local_frame_limits_bound_the_whole_packet() {
    let frame = |n| LocalFrame {
        key: NonZeroU64::new(n as u64).unwrap(),
        document: FrameDocument::Fetched(NonZeroU32::new(n as u32).unwrap()),
        name: "n".repeat(MAX_FRAME_NAME),
    };
    let mut frames: Vec<_> = (1..=MAX_LOCAL_FRAMES).map(frame).collect();
    let reply = |list| FromPage::LocalFrames { id: ID, frames: list };
    let complete = reply(frames.clone());
    let bytes = complete.encode().unwrap();
    assert!(bytes.len() <= MAX_RESOURCE_PACKET);
    assert_eq!(FromPage::decode(&bytes), Ok(complete));
    frames.push(frame(MAX_LOCAL_FRAMES + 1));
    assert_eq!(reply(frames.clone()).encode(), Err(Error::InvalidFrame));
    frames.pop();
    frames[0].name.push('x');
    assert_eq!(reply(frames).encode(), Err(Error::InvalidFrame));
}

#[test]
fn parent_layers_require_the_requested_image_and_a_possible_child_origin() {
    let layer = FrameLayer { width: 3, height: 2, left: -1, top: 1 };
    let reply = FromPage::Layer { id: ID, layer };
    let bytes = reply.encode().unwrap();
    corruptions(&bytes, FromPage::decode);
    assert_eq!(FromPage::decode(&bytes), Ok(reply.clone()));
    assert_eq!(reply.attachment_len(), Ok(Some(24)));
    assert_eq!(reply.validate_reply(&ToPage::Present { id: ID, width: 3, height: 2 }), Ok(()));
    let render = ToPage::Render { id: ID, width: 3, height: 2 };
    assert_eq!(reply.validate_reply(&render), Ok(()));
    let capture = ToPage::Capture { id: ID, width: 7, height: 1, content_width: 3, content_height: 2 };
    assert_eq!(reply.validate_reply(&capture), Ok(()));
    for request in [
        ToPage::Present { id: ID, width: 2, height: 3 },
        ToPage::Render { id: ID, width: 2, height: 3 },
        ToPage::Capture { id: ID, width: 3, height: 2, content_width: 3, content_height: 3 },
        ToPage::Stop { id: ID },
    ] {
        assert_eq!(reply.validate_reply(&request), Err(Error::UnexpectedReply));
    }
    for (left, top) in [(3, 0), (0, 2), (-8192, 0), (0, -8192), (i32::MIN, i32::MAX)] {
        let mut packet = bytes.clone();
        packet[21..25].copy_from_slice(&left.to_le_bytes());
        packet[25..29].copy_from_slice(&top.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidFrame));
    }
}

#[test]
fn only_the_browser_fills_the_clipped_child_opening() {
    let layer = FrameLayer { width: 3, height: 2, left: -1, top: 1 };
    let viewport = FrameViewport::new(4, 1).unwrap();
    let child = [0, 0, 0, 255, 3, 8, 7, 255, 255, 121, 5, 255, 1, 2, 3, 255];
    let mut parent = [255; 24];
    parent[12..16].fill(0);
    parent[16..20].copy_from_slice(&[128, 0, 12, 128]);
    layer.compose(&mut parent, viewport, &child).unwrap();
    assert_eq!(parent[..12], [255; 12]);
    assert_eq!(parent[12..], [3, 8, 7, 255, 255, 60, 14, 255, 255, 255, 255, 255]);
    let bad = Err(Error::InvalidFrame);
    assert_eq!(layer.compose(&mut parent[..23], viewport, &child), bad);
    assert_eq!(layer.compose(&mut parent, viewport, &child[..15]), Err(Error::InvalidChildImage));
    assert_eq!(layer.compose(&mut parent, viewport, &[0; 16]), Err(Error::InvalidChildImage));
    assert_eq!(layer.compose(&mut parent, FrameViewport::new(1, 4).unwrap(), &child), bad);
    parent[3] = 0;
    assert_eq!(layer.compose(&mut parent, viewport, &child), bad);
    parent[3] = 255;
    parent[15] = 1;
    assert_eq!(layer.compose(&mut parent, viewport, &child), bad);
}

#[test]
fn frame_messages_validate_libweb_records_before_relay() {
    let key = [1, 1, 0, 0, 0, b'x'];
    let index = [1, 1, 0, 0, 0, b'0'];
    let value = [5, 0, 1, 0, 0, 0, 0x34, 0x12];
    let list = [15, 1, 0, 0, 0, 0, 0, 0, 0];
    let record = [&[17][..], &list, &value, &index, &[255], &key, &[255]].concat();
    assert_eq!(FrameMessage::parse(&record).unwrap().bytes(), record);
    for end in 0..record.len() {
        assert_eq!(FrameMessage::parse(&record[..end]), Err(Error::InvalidFrame));
    }
    for bad in [
        vec![1, 1], vec![3, 2], vec![5, 2, 0, 0, 0, 0], vec![5, 1, 255, 255, 255, 255],
        vec![18, 0, 0, 0, 0], vec![22, 0, 0, 0, 0], vec![24], vec![17, 255, 255],
        [&[4][..], &f64::NAN.to_ne_bytes()].concat(),
        [&list[..], &[255]].concat(),
        [&list[..], &[2], &key, &[255]].concat(),
        [&[17, 1][..], &key, &[2, 0, 1, 0, 0, 0, b'x', 0, 255]].concat(),
    ] {
        assert_eq!(FrameMessage::parse(&bad), Err(Error::InvalidFrame), "{bad:?}");
    }
    let mut nested = vec![2];
    for levels in 1..=17 {
        nested = [&list[..], &nested, &index, &[255]].concat();
        assert_eq!(FrameMessage::parse(&nested).is_ok(), levels <= 16);
    }
    for size in [MAX_FRAME_MESSAGE, MAX_FRAME_MESSAGE + 1] {
        let mut text = vec![5, 1];
        text.extend_from_slice(&((size - 6) as u32).to_ne_bytes());
        text.resize(size, 0);
        assert_eq!(FrameMessage::parse(&text).is_ok(), size == MAX_FRAME_MESSAGE);
    }
    for fields in [127, 128] {
        let mut object = vec![17];
        for key in 0..fields { object.extend_from_slice(&[2, 1, 1, 0, 0, 0, key]); }
        object.push(255);
        assert_eq!(FrameMessage::parse(&object).is_ok(), fields == 127);
    }
}

#[test]
fn frame_hits_only_answer_pointer_commands_and_carry_no_action() {
    let id = ID;
    let hit = FromPage::FrameInput { id, x: 100, y: 42 };
    let bytes = hit.encode().unwrap();
    assert_eq!(bytes[4], 88);
    assert_eq!(&bytes[13..], &[100, 0, 0, 0, 42, 0, 0, 0]);
    assert_eq!(FromPage::decode(&bytes), Ok(hit.clone()));
    corruptions(&bytes, FromPage::decode);
    let mouse = MouseInput::new(137., 61., MouseAction::Press { click_count: 1 }).unwrap();
    let wheel = WheelInput::new(137., 61., 0., 40.).unwrap();
    assert_eq!(hit.validate_reply(&ToPage::Mouse { id, width: 800, height: 600, input: mouse }), Ok(()));
    assert_eq!(hit.validate_reply(&ToPage::Wheel { id, width: 800, height: 600, input: wheel }), Ok(()));
    assert_eq!(hit.validate_reply(&ToPage::TakeRequest { id }), Err(Error::UnexpectedReply));
    for (x, y) in [(8192, 1), (0, 8192), (u32::MAX, 1)] {
        assert_eq!(FromPage::FrameInput { id, x, y }.encode(), Err(Error::InvalidFrame));
    }
    let viewport = FrameViewport::new(120, 64).unwrap();
    assert!(viewport.contains(119, 63));
    assert!(!viewport.contains(120, 0));
    assert!(!viewport.contains(0, 64));
}

#[test]
fn extension_messages_bind_the_world_and_serial_to_the_current_turn() {
    let id = ID;
    for (slot, json) in [(None, "".to_owned()), (Some(WorldSlot::new(2).unwrap()), "\"茶\"".into()),
        (None, "1".repeat(MAX_WORKER_MESSAGE))]
    {
        let message = ExtensionMessage { serial: NonZeroU32::MAX, slot, payload: ExtensionPayload::Message(json) };
        let command = ToPage::ExtensionMessage { id, message: message.clone() };
        let reply = FromPage::ExtensionMessage { id, message };
        let mut packet = command.encode().unwrap();
        assert_eq!(packet[4], 87);
        assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&command));
        corruptions(&packet, ToPage::decode);
        packet[13] = 255;
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorldSlot));
        let mut packet = reply.encode().unwrap();
        assert_eq!(FromPage::decode(&packet).as_ref(), Ok(&reply));
        corruptions(&packet, FromPage::decode);
        packet[14..18].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
        assert_eq!(reply.validate_reply(&ToPage::TakeRequest { id }), Ok(()));
        assert_eq!(reply.validate_reply(&command), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::Completed { id }.validate_reply(&command), Ok(()));
    }
    let message = ExtensionMessage { serial: NonZeroU32::MIN, slot: None,
        payload: ExtensionPayload::Message("1".repeat(MAX_WORKER_MESSAGE + 1)) };
    assert_eq!(ToPage::ExtensionMessage { id, message: message.clone() }.encode(), Err(Error::PacketTooLarge));
    assert_eq!(FromPage::ExtensionMessage { id, message }.encode(), Err(Error::PacketTooLarge));
}

#[test]
fn worker_injection_uses_a_fresh_tab_request_and_a_separate_result_channel() {
    let id = ID;
    let tab = NonZeroU32::new(i32::MAX as u32).unwrap();
    let serial = NonZeroU32::MAX;
    for (kind, script) in [(92, ExtensionScript::File("a.js".into())),
                            (95, ExtensionScript::AllFramesFile("inject/b.js".into())),
                            (96, ExtensionScript::MainFile("inject/page.js".into())),
                            (93, ExtensionScript::Function("x".repeat(MAX_WORKER_MESSAGE - 1)))] {
        let event = FromPage::InjectScript { id, serial, tab, script };
        let mut packet = event.encode().unwrap();
        assert_eq!(packet[4], kind);
        assert_eq!(FromPage::decode(&packet).as_ref(), Ok(&event));
        assert_eq!(event.validate_reply(&ToPage::TakeRequest { id }), Ok(()));
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, FromPage::decode);
        for n in [0, u32::MAX] {
            packet[17..21].copy_from_slice(&n.to_le_bytes());
            assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
        }
    }
    let function = |n| FromPage::InjectScript { id, serial, tab, script: ExtensionScript::Function("x".repeat(n)) };
    for n in [MAX_WORKER_MESSAGE, MAX_WORKER_MESSAGE + 1, MAX_EXTENSION_FUNCTION] {
        let mut packet = function(n).encode().unwrap();
        assert_eq!(FromPage::decode(&packet), Ok(function(n)));
        if n > MAX_WORKER_MESSAGE {
            for tag in [92, 95, 96] {
                packet[4] = tag;
                assert_eq!(FromPage::decode(&packet), Err(Error::PacketTooLarge));
            }
        }
    }
    assert_eq!(function(0).encode(), Err(Error::InvalidWorker));
    assert_eq!(function(MAX_EXTENSION_FUNCTION + 1).encode(), Err(Error::PacketTooLarge));
    let mut packet = function(MAX_EXTENSION_FUNCTION).encode().unwrap();
    packet[21..23].copy_from_slice(&((MAX_EXTENSION_FUNCTION + 1) as u16).to_le_bytes());
    packet.push(b'x');
    assert_eq!(FromPage::decode(&packet), Err(Error::PacketTooLarge));
    let file = |n| FromPage::InjectScript { id, serial, tab, script: ExtensionScript::File("a".repeat(n)) };
    let largest = file(MAX_WORKER_MESSAGE);
    let mut packet = largest.encode().unwrap();
    assert_eq!(FromPage::decode(&packet), Ok(largest));
    packet.push(0);
    assert_eq!(FromPage::decode(&packet), Err(Error::PacketTooLarge));
    assert_eq!(file(0).encode(), Err(Error::InvalidWorker));
    assert_eq!(file(MAX_WORKER_MESSAGE + 1).encode(), Err(Error::PacketTooLarge));
    for json in [String::new(), "\"茶\"".into(), "1".repeat(MAX_WORKER_MESSAGE)] {
        let reply = ToPage::ExtensionResult { id, serial, json };
        let packet = reply.encode().unwrap();
        assert_eq!(packet[4], 94);
        assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&reply));
        assert_eq!(FromPage::Completed { id }.validate_reply(&reply), Ok(()));
        assert_eq!(file(1).validate_reply(&reply), Err(Error::UnexpectedReply));
        corruptions(&packet, ToPage::decode);
    }
}

#[test]
fn closing_a_popup_is_a_document_request_with_no_target() {
    let message = FromPage::ClosePopup { id: ID };
    let packet = message.encode().unwrap();
    assert_eq!(packet.len(), 13);
    assert_eq!(packet[4], 97);
    assert_eq!(FromPage::decode(&packet), Ok(message.clone()));
    corruptions(&packet, FromPage::decode);
    assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
    assert_eq!(message.validate_reply(&ToPage::Stop { id: ID }), Err(Error::UnexpectedReply));
}

#[test]
fn extension_world_installation_echoes_the_slot_and_evaluation_has_distinct_replies() {
    let id = ID;
    let slot = WorldSlot::new(32).unwrap();
    let other = WorldSlot::new(1).unwrap();
    let install = ToPage::InstallExtension { id, slot, bytes: 10 };
    let run = ToPage::EvaluateExtension { id, slot, bytes: 10 };
    assert_eq!(FromPage::EvaluationPending { id }.validate_reply(&run), Ok(()));
    assert_eq!(FromPage::EvaluationPending { id }.validate_reply(&install), Err(Error::UnexpectedReply));
    for (tag, cmd) in [(90, &install), (91, &run)] {
        let mut packet = cmd.encode().unwrap();
        assert_eq!(packet[4], tag);
        assert_eq!(&ToPage::decode(&packet).unwrap(), cmd);
        corruptions(&packet, ToPage::decode);
        packet[13] = 0;
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorldSlot));
    }
    let ack = FromPage::WorldCreated { id, slot };
    assert_eq!(ack.validate_reply(&install), Ok(()));
    assert_eq!(FromPage::WorldCreated { id, slot: other }.validate_reply(&install), Err(Error::UnexpectedReply));
    assert_eq!(ack.validate_reply(&run), Err(Error::UnexpectedReply));
    let exception = FromPage::Failed { id, reason: Failure::Exception };
    assert_eq!(exception.validate_reply(&run), Ok(()));
    assert_eq!(exception.validate_reply(&install), Err(Error::UnexpectedReply));
}

#[test]
fn client_posts_have_no_destination_and_require_a_sealed_body() {
    let url = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/helper.html";
    let document = "11ff2244-0000-0000-9a02-313131313131";
    let update = |name: &str, url: &str| ToPage::SetOffscreenClient {
        id: ID, client: Some(OffscreenClient { document: ClientId::try_from(name.to_owned()).unwrap(), url: url.into() }),
    };
    let deliver = |source: &str, bytes| ToPage::DeliverClient { id: ID, source: source.into(), bytes };
    let post = |bytes| FromPage::ClientPost { id: ID, bytes };
    for command in [update(document, url), ToPage::SetOffscreenClient { id: ID, client: None }, deliver(url, 1)] {
        let body = command.encode().unwrap();
        assert_eq!(body[4], if matches!(command, ToPage::SetOffscreenClient { .. }) { 136 } else { 138 });
        assert_eq!(ToPage::decode(&body), Ok(command.clone()));
        corruptions(&body, ToPage::decode);
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&command), Ok(()));
        assert_eq!(post(1).validate_reply(&command), Err(Error::UnexpectedReply));
    }
    for len in [1, MAX_RESOURCE as u32] {
        let message = post(len);
        let body = message.encode().unwrap();
        assert_eq!(body[4], 137);
        assert_eq!(FromPage::decode(&body), Ok(message.clone()));
        corruptions(&body, FromPage::decode);
        assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
        assert_eq!(message.attachment_len(), Ok(Some(len as usize)));
        assert_eq!(deliver(url, len).attachment_len(), Ok(Some(len as usize)));
    }
    for len in [0, MAX_RESOURCE as u32 + 1] {
        assert!(post(len).encode().is_err());
        assert!(deliver(url, len).encode().is_err());
    }
    assert_eq!(ClientId::try_from("bad id".to_owned()), Err(Error::InvalidWorker));
    let mut invalid = update(document, url).encode().unwrap();
    let start = invalid.windows(document.len()).position(|v| v == document.as_bytes()).unwrap();
    invalid[start] = b'z';
    assert_eq!(ToPage::decode(&invalid), Err(Error::InvalidWorker));
    for address in ["https://site.test/x", "chrome-extension://example/x", &format!("{url}?foreign")] {
        assert!(update(document, address).encode().is_err());
        assert!(deliver(address, 1).encode().is_err());
    }
}

#[test]
fn offscreen_download_keeps_the_destination_in_the_browser() {
    let address = "blob:chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/a0-b5";
    let save = |address: &str, filename: &str| FromPage::Offscreen {
        id: ID, serial: NonZeroU32::MIN,
        request: OffscreenRequest::Download { address: address.into(), filename: DownloadName::try_from(filename.to_owned()).unwrap() },
    };
    let load = |url: &str| ToPage::ReadExtensionBlob { id: ID, address: url.into() };
    let offer = save(address, "資料.html");
    let command = load(address);
    let bytes = offer.encode().unwrap();
    assert_eq!(bytes[4], 133);
    assert_eq!(FromPage::decode(&bytes), Ok(offer));
    corruptions(&bytes, FromPage::decode);
    let bytes = command.encode().unwrap();
    assert_eq!(bytes[4], 134);
    assert_eq!(ToPage::decode(&bytes).as_ref(), Ok(&command));
    corruptions(&bytes, ToPage::decode);
    for len in [0, MAX_RESOURCE as u32] {
        let body = FromPage::ExtensionBlob { id: ID, bytes: len };
        assert_eq!(body.attachment_len(), Ok(Some(len as usize)));
        let bytes = body.encode().unwrap();
        assert_eq!(bytes[4], 135);
        assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&body));
        corruptions(&bytes, FromPage::decode);
        assert_eq!(body.validate_reply(&command), Ok(()));
        assert_eq!(body.validate_reply(&ToPage::TakeRequest { id: ID }), Err(Error::UnexpectedReply));
    }
    assert_eq!(FromPage::Failed { id: ID, reason: Failure::Resource }.validate_reply(&command), Ok(()));
    assert_eq!(FromPage::ExtensionBlob { id: ID, bytes: MAX_RESOURCE as u32 + 1 }.encode(), Err(Error::AttachmentTooLarge));
    for invalid in ["blob:https://example.org/a", "blob:chrome-extension://a/b", &address.replace('a', "z"),
        &format!("{address}/file"), &format!("{address}#frag"), &format!("{address}{}", "a".repeat(MAX_BLOB_URL))]
    {
        assert_eq!(load(invalid).encode(), Err(Error::InvalidReference));
        assert_eq!(save(invalid, "tea.txt").encode(), Err(Error::InvalidReference));
    }
    for name in ["", "/name", ".hidden", "folder/name", "../tea.html", "a\nb"] {
        assert_eq!(DownloadName::try_from(name.to_owned()), Err(Error::InvalidReference));
    }
    let mut invalid = save(address, "tea.txt").encode().unwrap();
    let index = invalid.len() - 7;
    invalid[index] = b'/';
    assert_eq!(FromPage::decode(&invalid), Err(Error::InvalidReference));
}

#[test]
fn offscreen_document_requests_only_name_installed_pages() {
    use OffscreenRequest::*;
    let message = |request| FromPage::Offscreen { id: ID, serial: NonZeroU32::MAX, request };
    let url = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/features/offscreen.html";
    for (tag, request) in [(130, Contexts), (131, Create(url.into())), (132, Close)] {
        let command = message(request);
        let mut bytes = command.encode().unwrap();
        assert_eq!(bytes[4], tag);
        assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&command));
        assert_eq!(command.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
        assert!(ToPage::decode(&bytes).is_err());
        corruptions(&bytes, FromPage::decode);
        bytes[13..17].fill(0);
        assert_eq!(FromPage::decode(&bytes), Err(Error::ZeroSerial));
    }
    for external in ["https://example.test/page", "chrome-extension://app/\n", ""] {
        assert_eq!(message(Create(external.into())).encode(), Err(Error::InvalidWorker));
    }
    let large = format!("{url}{}", "a".repeat(MAX_WORKER_MESSAGE));
    assert_eq!(message(Create(large)).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn notifications_carry_only_text_and_a_packaged_icon_on_the_worker_channel() {
    let icon = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/icons/128.png";
    let request = |title: &str, message: &str, icon_url: &str| FromPage::Notify {
        id: ID, serial: NonZeroU32::MAX,
        notification: BasicNotification { title: title.into(), message: message.into(), icon_url: icon_url.into() },
    };
    let call = request("Saved", "Tea π", icon);
    let mut bytes = call.encode().unwrap();
    assert_eq!(bytes[4], 144);
    assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&call));
    assert_eq!(ToPage::decode(&bytes), Err(Error::WrongDirection));
    assert_eq!(call.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
    assert_eq!(call.validate_reply(&ToPage::Stop { id: ID }), Err(Error::UnexpectedReply));
    assert_eq!(call.attachment_len(), Ok(None));
    corruptions(&bytes, FromPage::decode);
    bytes[19] = 0;
    assert_eq!(FromPage::decode(&bytes), Err(Error::InvalidWorker));
    bytes[19] = b'S';
    bytes[13..17].fill(0);
    assert_eq!(FromPage::decode(&bytes), Err(Error::ZeroSerial));
    for bad in ["", "   ", "a\nb", "tea\0"] {
        assert_eq!(request(bad, "ok", icon).encode(), Err(Error::InvalidWorker));
        assert_eq!(request("ok", bad, icon).encode(), Err(Error::InvalidWorker));
    }
    assert_eq!(request("ok", "tea", "https://example.org/tea.png").encode(), Err(Error::InvalidWorker));
    let title = "π".repeat(64);
    let message = "a".repeat(1024);
    let url = format!("{icon}{}", "b".repeat(MAX_WORKER_MESSAGE - title.len() - message.len() - icon.len() - 2));
    let full = request(&title, &message, &url);
    assert_eq!(FromPage::decode(&full.encode().unwrap()), Ok(full));
    assert_eq!(request(&title, &message, &(url + "x")).encode(), Err(Error::PacketTooLarge));
    assert_eq!(request(&(title + "x"), "tea", icon).encode(), Err(Error::PacketTooLarge));
    assert_eq!(request("ok", &(message + "x"), icon).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn installed_worker_tab_requests_keep_their_kind_and_positive_target() {
    use ExtensionTabs::*;
    let request = |request| FromPage::ManageTabs { id: ID, serial: NonZeroU32::MAX, request };
    let target = NonZeroU32::new(i32::MAX as u32).unwrap();
    let page = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/dashboard.html";
    for (tag, command) in [
        (112, Query), (113, OpenPage(page.into())), (114, Activate(target)), (115, FocusWindow(target)),
    ] {
        let message = request(command);
        let mut bytes = message.encode().unwrap();
        assert_eq!(bytes[4], tag);
        assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&message));
        assert_eq!(ToPage::decode(&bytes), Err(Error::WrongDirection));
        assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
        corruptions(&bytes, FromPage::decode);
        if tag >= 114 {
            for value in [0, 255] {
                bytes[17..21].fill(value);
                assert_eq!(FromPage::decode(&bytes), Err(Error::InvalidWorker));
            }
        }
        bytes[13..17].fill(0);
        assert_eq!(FromPage::decode(&bytes), Err(Error::ZeroSerial));
    }
    assert_eq!(request(Activate(NonZeroU32::MAX)).encode(), Err(Error::InvalidWorker));
    assert_eq!(request(FocusWindow(NonZeroU32::MAX)).encode(), Err(Error::InvalidWorker));
    for invalid in ["", "https://a.test/", "chrome-extension://x/\0"] {
        assert_eq!(request(OpenPage(invalid.into())).encode(), Err(Error::InvalidWorker));
    }
    assert_eq!(request(OpenPage(page.repeat(MAX_WORKER_MESSAGE))).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn extension_actions_use_live_tab_numbers_and_bounded_values() {
    use ExtensionAction::*;
    let next = ToPage::TakeRequest { id: ID };
    let request = |tab, action| FromPage::TabAction { id: ID, serial: NonZeroU32::MAX, tab, action };
    let tab = NonZeroU32::new(i32::MAX as u32).unwrap();
    for (tag, action) in [
        (105, GetTitle), (106, SetTitle("π".into())), (107, GetBadgeText),
        (108, SetBadgeText(String::new())), (109, GetBadgeBackground),
        (110, SetBadgeBackground([255, 35, 0, 255])), (111, GetTab),
    ] {
        let message = request(tab, action);
        let mut bytes = message.encode().unwrap();
        assert_eq!(bytes[4], tag);
        assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&message));
        assert_eq!(ToPage::decode(&bytes), Err(Error::WrongDirection));
        assert_eq!(message.validate_reply(&next), Ok(()));
        corruptions(&bytes, FromPage::decode);
        for value in [0, 255] {
            bytes[17..21].fill(value);
            assert_eq!(FromPage::decode(&bytes), Err(Error::InvalidWorker));
        }
    }
    let full = request(tab, SetBadgeText("T".repeat(MAX_WORKER_MESSAGE)));
    assert_eq!(FromPage::decode(&full.encode().unwrap()), Ok(full));
    assert_eq!(request(tab, SetTitle("π".repeat(MAX_WORKER_MESSAGE))).encode(), Err(Error::PacketTooLarge));
    assert_eq!(request(NonZeroU32::MAX, GetTitle).encode(), Err(Error::InvalidWorker));
}

#[test]
fn worker_broadcasts_and_document_replies_cannot_name_a_content_slot() {
    use ExtensionPayload::{Broadcast, DocumentReply, Unanswered};
    let serial = NonZeroU32::MIN;
    let send = |slot, payload| FromPage::ExtensionMessage { id: ID, message: ExtensionMessage { slot, serial, payload } };
    let deliver = |slot, payload| ToPage::ExtensionMessage { id: ID, message: ExtensionMessage { slot, serial, payload } };
    let world = Some(WorldSlot::new(2).unwrap());
    for (tag, payload) in [(117, Broadcast("21".into())), (118, DocumentReply("7".into())), (118, DocumentReply(String::new()))] {
        let message = send(None, payload.clone());
        let packet = message.encode().unwrap();
        assert_eq!(packet[4], tag);
        assert_eq!(FromPage::decode(&packet), Ok(message));
        corruptions(&packet, FromPage::decode);
        assert_eq!(send(world, payload.clone()).encode(), Err(Error::InvalidWorker));
        assert_eq!(deliver(world, payload.clone()).encode(), Err(Error::InvalidWorker));
        assert_eq!(ToPage::DispatchExtension { id: ID, serial, tab: None, payload: payload.clone() }.encode(), Err(Error::InvalidWorker));
        let command = deliver(None, payload);
        if tag == 117 {
            let packet = command.encode().unwrap();
            assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&command));
            assert_eq!(FromPage::Completed { id: ID }.validate_reply(&command), Ok(()));
            corruptions(&packet, ToPage::decode);
        } else {
            assert_eq!(command.encode(), Err(Error::InvalidWorker));
        }
    }
    assert_eq!(send(None, Broadcast(String::new())).encode(), Err(Error::InvalidWorker));
    assert_eq!(send(world, Unanswered).encode(), Err(Error::InvalidWorker));
    assert_eq!(deliver(None, Broadcast("x".repeat(MAX_WORKER_MESSAGE + 1))).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn unanswered_is_a_reply_without_any_message_text() {
    let serial = NonZeroU32::MAX;
    let payload = ExtensionPayload::Unanswered;
    let worker = FromPage::ExtensionMessage {
        id: ID, message: ExtensionMessage { slot: None, serial, payload: payload.clone() },
    };
    let bytes = worker.encode().unwrap();
    assert_eq!(bytes[4], 116);
    assert_eq!(FromPage::decode(&bytes), Ok(worker));
    corruptions(&bytes, FromPage::decode);
    let deliver = |payload| ToPage::ExtensionMessage {
        id: ID, message: ExtensionMessage { slot: WorldSlot::new(2).ok(), serial, payload },
    };
    let packet = deliver(payload.clone()).encode().unwrap();
    assert_eq!(packet[4], 116);
    assert_eq!(ToPage::decode(&packet), Ok(deliver(payload.clone())));
    corruptions(&packet, ToPage::decode);
    let mut invalid = deliver(ExtensionPayload::Message("0".into())).encode().unwrap();
    invalid[4] = 116;
    assert_eq!(ToPage::decode(&invalid), Err(Error::InvalidWorker));
    assert_eq!(FromPage::decode(&invalid), Err(Error::WrongDirection));
    assert_eq!(ToPage::DispatchExtension { id: ID, serial, tab: None, payload }.encode(), Err(Error::InvalidWorker));
}

#[test]
fn clipboard_writes_only_travel_from_isolated_documents_to_the_browser() {
    let slot = Some(WorldSlot::new(3).unwrap());
    let serial = NonZeroU32::MAX;
    let message = |slot, text| ExtensionMessage { slot, serial, payload: ExtensionPayload::WriteClipboard(text) };
    let send = |message| FromPage::ExtensionMessage { id: ID, message };
    for text in ["Tea\tπ\r\nCoffee".into(), "x".repeat(MAX_WORKER_MESSAGE)] {
        let input = message(slot, text);
        let mut packet = send(input.clone()).encode().unwrap();
        assert_eq!(packet[4], 145);
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        assert_eq!(FromPage::decode(&packet), Ok(send(input.clone())));
        corruptions(&packet, FromPage::decode);
        packet[wire::HEADER] = 0;
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
        assert_eq!(ToPage::ExtensionMessage { id: ID, message: input.clone() }.encode(), Err(Error::InvalidWorker));
        let dispatch = ToPage::DispatchExtension { id: ID, serial, tab: None, payload: input.payload };
        assert_eq!(dispatch.encode(), Err(Error::InvalidWorker));
    }
    assert_eq!(send(message(None, "Tea".into())).encode(), Err(Error::InvalidWorker));
    for text in ["", "\0", "a\u{85}"] {
        assert_eq!(send(message(slot, text.into())).encode(), Err(Error::InvalidWorker));
    }
    assert_eq!(send(message(slot, "x".repeat(MAX_WORKER_MESSAGE + 1))).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn named_ports_preserve_the_world_and_restrict_connections_to_documents() {
    use ExtensionPayload::{Connect, Disconnect, Post};
    let serial = NonZeroU32::MAX;
    let world = WorldSlot::new(2).unwrap();
    for (tag, payload) in [(99, Connect(String::new())), (99, Connect("lease:π".into())),
        (100, Post("1".repeat(MAX_WORKER_MESSAGE))), (100, Post("2".repeat(MAX_WORKER_MESSAGE - 1))),
        (101, Disconnect)] {
        let message = ExtensionMessage { serial, slot: Some(world), payload: payload.clone() };
        let request = FromPage::ExtensionMessage { id: ID, message: message.clone() };
        let packet = request.encode().unwrap();
        assert_eq!(packet[4], tag);
        assert_eq!(FromPage::decode(&packet), Ok(request));
        corruptions(&packet, FromPage::decode);
        let delivery = ToPage::ExtensionMessage { id: ID, message };
        let sender = Some(NonZeroU32::MIN);
        let forward = |tab| ToPage::DispatchExtension { id: ID, serial, tab, payload: payload.clone() };
        let dispatch = if tag == 99 {
            assert_eq!(delivery.encode(), Err(Error::InvalidWorker));
            forward(sender)
        } else {
            assert_eq!(forward(sender).encode(), Err(Error::InvalidWorker));
            let encoded = delivery.encode().unwrap();
            assert_eq!(encoded[4], tag);
            assert_eq!(ToPage::decode(&encoded), Ok(delivery));
            forward(None)
        };
        let packet = dispatch.encode().unwrap();
        assert_eq!(packet[4], tag + 3);
        assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&dispatch));
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&dispatch), Ok(()));
        if packet.len() == MAX_RESOURCE_PACKET {
            let mut full = packet;
            full.push(0);
            assert_eq!(ToPage::decode(&full), Err(Error::PacketTooLarge));
        } else {
            corruptions(&packet, ToPage::decode);
        }
    }
    let dispatch = |payload| ToPage::DispatchExtension { id: ID, serial, tab: None, payload };
    let mut packet = dispatch(Post("0".into())).encode().unwrap();
    packet[4] = 104;
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorker));
    assert_eq!(dispatch(Post(String::new())).encode(), Err(Error::InvalidWorker));
    assert_eq!(dispatch(Connect("π".repeat(2049))).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn sent_headers_are_bounded_host_notifications() {
    let notify = |tab, details: &str| ToPage::SentHeaders { id: ID, tab, details: details.to_owned() };
    let tab = NonZeroU32::new(i32::MAX as u32).unwrap();
    let request = notify(tab, r#"{"url":"http://shop.test/menu"}"#);
    let packet = request.encode().unwrap();
    assert_eq!(packet[4], 129);
    assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
    assert!(FromPage::decode(&packet).is_err());
    assert_eq!(FromPage::Completed { id: ID }.validate_reply(&request), Ok(()));
    assert!(FromPage::Prepared { id: ID }.validate_reply(&request).is_err());
    corruptions(&packet, ToPage::decode);
    let mut zero = packet;
    zero[13..17].fill(0);
    assert_eq!(ToPage::decode(&zero), Err(Error::ZeroSerial));
    assert_eq!(notify(tab, "").encode(), Err(Error::InvalidWorker));
    assert_eq!(notify(NonZeroU32::MAX, "{}").encode(), Err(Error::InvalidWorker));
    let full = notify(tab, &"a".repeat(MAX_WORKER_MESSAGE));
    assert_eq!(ToPage::decode(&full.encode().unwrap()), Ok(full));
    assert_eq!(notify(tab, &"a".repeat(MAX_WORKER_MESSAGE + 1)).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn external_messaging_stays_separate_from_internal_worker_calls() {
    let enable = ToPage::EnableExternal { id: ID };
    let prepare = enable.encode().unwrap();
    assert_eq!(prepare[4], 127);
    assert_eq!(ToPage::decode(&prepare), Ok(enable.clone()));
    assert_eq!(FromPage::Prepared { id: ID }.validate_reply(&enable), Ok(()));
    assert!(FromPage::Completed { id: ID }.validate_reply(&enable).is_err());
    assert!(FromPage::decode(&prepare).is_err());

    let command = |tab, url: &str, json: &str| ToPage::DispatchExternal {
        id: ID, serial: NonZeroU32::MIN, sender: WebsiteSender { tab, url: url.to_owned() }, json: json.to_owned(),
    };
    let tab = NonZeroU32::new(i32::MAX as u32).unwrap();
    let url = "https://shop.example/menu";
    let request = command(tab, url, "\"π\"");
    let packet = request.encode().unwrap();
    assert_eq!(packet[4], 128);
    assert_eq!(&packet[13..17], &1u32.to_le_bytes());
    assert_eq!(&packet[17..21], &tab.get().to_le_bytes());
    assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
    assert_eq!(FromPage::Completed { id: ID }.validate_reply(&request), Ok(()));
    assert!(FromPage::decode(&packet).is_err());
    corruptions(&packet, ToPage::decode);
    for start in [13, 17] {
        let mut bad = packet.clone();
        bad[start..start + 4].fill(0);
        assert_eq!(ToPage::decode(&bad), Err(Error::ZeroSerial));
    }
    for bad in [command(NonZeroU32::MAX, url, "1"), command(tab, url, ""),
        command(tab, "chrome-extension://order/", "0"), command(tab, "http://shop/\n", "0")]
    {
        assert_eq!(bad.encode(), Err(Error::InvalidWorker));
    }
    let long = format!("http://{}", "x".repeat(MAX_EXTENSION_URL - 7));
    let data = "0".repeat(MAX_WORKER_MESSAGE);
    let full = command(tab, &long, &data);
    assert_eq!(ToPage::decode(&full.encode().unwrap()), Ok(full));
    assert_eq!(command(tab, &(long + "a"), "1").encode(), Err(Error::PacketTooLarge));
    assert_eq!(command(tab, url, &(data + "0")).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn tab_notifications_have_distinct_host_only_tags_and_positive_ids() {
    let command = |tab, window, event| ToPage::ExtensionTab { id: ID, tab, window, event };
    let last = NonZeroU32::new(i32::MAX as u32).unwrap();
    for event in [TabEvent::Loading, TabEvent::Complete, TabEvent::Removed] {
        let notification = command(NonZeroU32::MIN, last, event);
        let mut packet = notification.encode().unwrap();
        assert_eq!(packet[4], 98);
        assert_eq!(&packet[13..], &[1, 0, 0, 0, 255, 255, 255, 127, event as u8]);
        assert_eq!(ToPage::decode(&packet), Ok(notification.clone()));
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&notification), Ok(()));
        corruptions(&packet, ToPage::decode);
        for start in [13, 17] {
            let mut bad = packet.clone();
            bad[start..start + 4].fill(0);
            assert_eq!(ToPage::decode(&bad), Err(Error::ZeroSerial));
            bad[start..start + 4].fill(255);
            assert_eq!(ToPage::decode(&bad), Err(Error::InvalidWorker));
        }
        for tag in [0, 4, 255] {
            packet[21] = tag;
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorker));
        }
    }
    assert_eq!(command(last, NonZeroU32::MAX, TabEvent::Loading).encode(), Err(Error::InvalidWorker));
    assert_eq!(command(NonZeroU32::MAX, last, TabEvent::Removed).encode(), Err(Error::InvalidWorker));
}

#[test]
fn extension_command_is_bounded_and_browser_to_worker_only() {
    let command = |tab, window, name: String| ToPage::ExtensionCommand { id: ID, tab, window, name };
    let first = NonZeroU32::MIN;
    let last = NonZeroU32::new(i32::MAX as u32).unwrap();
    assert_eq!(MAX_EXTENSION_COMMAND_NAME, 64);
    for name in ["a".into(), "aZ09-_".into(), "x".repeat(MAX_EXTENSION_COMMAND_NAME)] {
        let event = command(first, last, name.clone());
        let packet = event.encode().unwrap();
        assert_eq!(packet[4], 150);
        assert_eq!(&packet[13..21], &[1, 0, 0, 0, 255, 255, 255, 127]);
        assert_eq!(&packet[21..23], &(name.len() as u16).to_le_bytes());
        assert_eq!(&packet[23..], name.as_bytes());
        assert_eq!(ToPage::decode(&packet), Ok(event.clone()));
        assert_eq!(event.id(), ID);
        assert_eq!(event.attachment_len(), Ok(None));
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&event), Ok(()));
        assert_eq!(FromPage::Failed { id: ID, reason: Failure::Internal }.validate_reply(&event), Ok(()));
        assert_eq!(FromPage::Completed { id: NonZeroU64::MAX }.validate_reply(&event), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::Prepared { id: ID }.validate_reply(&event), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::ReadCookie { id: ID, serial: first }.validate_cookie(&event, first), Ok(()));
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        let mut wrong = packet.clone();
        wrong[3] = 2;
        assert_eq!(FromPage::decode(&wrong), Err(Error::UnknownTag(150)));
        corruptions(&packet, ToPage::decode);
        for start in [13, 17] {
            let mut bad = packet.clone();
            bad[start..start + 4].fill(0);
            assert_eq!(ToPage::decode(&bad), Err(Error::ZeroSerial));
            bad[start..start + 4].copy_from_slice(&(i32::MAX as u32 + 1).to_le_bytes());
            assert_eq!(ToPage::decode(&bad), Err(Error::InvalidWorker));
        }
    }
    for (tab, window) in [(NonZeroU32::MAX, first), (first, NonZeroU32::MAX)] {
        assert_eq!(command(tab, window, "a".into()).encode(), Err(Error::InvalidWorker));
    }
    for byte in 0u8..=127 {
        let name = String::from(char::from(byte));
        let valid = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        let event = command(first, last, name);
        let mut packet = command(first, last, "a".into()).encode().unwrap();
        packet[23] = byte;
        if valid {
            assert_eq!(ToPage::decode(&packet), Ok(event.clone()), "byte {byte}");
            assert_eq!(event.encode(), Ok(packet), "byte {byte}");
        } else {
            assert_eq!(event.encode(), Err(Error::InvalidWorker), "byte {byte}");
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorker), "byte {byte}");
        }
    }
    for name in ["", "é", "a b", "a.b"] {
        assert_eq!(command(first, last, name.into()).encode(), Err(Error::InvalidWorker));
    }
    assert_eq!(command(first, last, "a".repeat(65)).encode(), Err(Error::PacketTooLarge));
    let mut empty = command(first, last, "a".into()).encode().unwrap();
    empty[21..23].copy_from_slice(&0u16.to_le_bytes());
    empty.pop();
    assert_eq!(ToPage::decode(&empty), Err(Error::InvalidWorker));
    let mut long = command(first, last, "a".repeat(64)).encode().unwrap();
    long[21..23].copy_from_slice(&65u16.to_le_bytes());
    long.push(b'a');
    assert_eq!(ToPage::decode(&long), Err(Error::PacketTooLarge));
    let mut non_ascii = command(first, last, "aa".into()).encode().unwrap();
    non_ascii[23..].copy_from_slice("é".as_bytes());
    assert_eq!(ToPage::decode(&non_ascii), Err(Error::InvalidWorker));
    non_ascii[23] = 0xff;
    assert_eq!(ToPage::decode(&non_ascii), Err(Error::InvalidUtf8));
}

#[test]
fn worker_dispatch_has_a_browser_supplied_tab_number_or_a_popup() {
    let command = |tab, json| ToPage::DispatchExtension {
        id: ID, serial: NonZeroU32::MAX, tab, payload: ExtensionPayload::Message(json),
    };
    for tab in [None, NonZeroU32::new(1), NonZeroU32::new(i32::MAX as u32)] {
        let largest = command(tab, "1".repeat(MAX_WORKER_MESSAGE));
        let mut full = largest.encode().unwrap();
        assert_eq!(ToPage::decode(&full).as_ref(), Ok(&largest));
        full.push(0);
        assert_eq!(ToPage::decode(&full), Err(Error::PacketTooLarge));
        let call = command(tab, "1".repeat(MAX_WORKER_MESSAGE - 1));
        let mut packet = call.encode().unwrap();
        assert_eq!(packet[4], 89);
        assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&call));
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&call), Ok(()));
        corruptions(&packet, ToPage::decode);
        packet[17..21].fill(255);
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorker));
        packet[13..17].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
    }
    assert_eq!(command(None, String::new()).encode(), Err(Error::InvalidWorker));
    assert_eq!(command(Some(NonZeroU32::MAX), "0".into()).encode(), Err(Error::InvalidWorker));
    assert_eq!(command(None, "1".repeat(MAX_WORKER_MESSAGE + 1)).encode(), Err(Error::PacketTooLarge));
}

#[test]
fn only_the_browser_can_bootstrap_a_packaged_worker() {
    let command = |address: &str, preload_bytes, bytes| ToPage::Worker {
        id: ID, serial: NonZeroU64::MIN,
        event: WorkerEvent::RunExtension { address: address.into(), preload_bytes, bytes, allow_wasm: false },
    };
    let url = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/app.js";
    let entry = command(url, 2, 7);
    let mut packet = entry.encode().unwrap();
    assert_eq!(entry.attachment_len(), Ok(Some(7)));
    assert_eq!(packet[4], 86);
    assert_eq!(ToPage::decode(&packet), Ok(entry));
    corruptions(&packet, ToPage::decode);
    packet[3] = 2;
    assert_eq!(FromPage::decode(&packet), Err(Error::UnknownTag(86)));
    let wasm = ToPage::Worker {
        id: ID, serial: NonZeroU64::MIN,
        event: WorkerEvent::RunExtension { address: url.into(), preload_bytes: 2, bytes: 7, allow_wasm: true },
    };
    let mut granted = wasm.encode().unwrap();
    assert_eq!(granted[4], 158);
    assert_eq!(ToPage::decode(&granted), Ok(wasm));
    corruptions(&granted, ToPage::decode);
    granted[3] = 2;
    assert_eq!(FromPage::decode(&granted), Err(Error::UnknownTag(158)));
    for invalid in [command(url, 0, 7), command(url, 7, 7), command(url, 8, 7), command("https://example.com/app.js", 1, 2)] {
        assert_eq!(invalid.encode(), Err(Error::InvalidWorker));
    }
}

#[test]
fn workers_keep_the_script_out_of_the_control_packet() {
    let id = ID;
    let serial = NonZeroU64::MAX;
    let action = |action| FromPage::Worker { id, serial, action };
    let command = |event| ToPage::Worker { id, serial, event };
    let start = |url: &str, size| action(WorkerAction::Start { reference: url.into(), kind: WorkerKind::Dedicated("茶".into()), environment: vec![255; size] });
    let run = |address: &str, size, bytes| command(WorkerEvent::Run {
        address: address.into(), kind: WorkerKind::Dedicated("茶".into()), environment: vec![255; size], bytes,
    });
    for turn in [
        start("/worker.js?v=1", 100),
        action(WorkerAction::Start { reference: "/index.js?v=2".into(), kind: WorkerKind::DedicatedModule("茶".into()), environment: vec![8] }),
        action(WorkerAction::Start { reference: "/a".into(), kind: WorkerKind::Dedicated(String::new()), environment: vec![8] }),
        action(WorkerAction::Start { reference: "/sw.js".into(), kind: WorkerKind::Service, environment: vec![8] }),
        action(WorkerAction::Start { reference: "/sw.js".into(), kind: WorkerKind::ServiceModule, environment: vec![8] }),
        action(WorkerAction::Registration(ServiceState::Installing)),
        action(WorkerAction::Registration(ServiceState::Active { claimed: true })),
        action(WorkerAction::Message(vec![0; 128])), action(WorkerAction::Terminate),
    ] {
        assert_eq!(turn.attachment_len(), Ok(None));
        let mut packet = turn.encode().unwrap();
        assert_eq!(FromPage::decode(&packet).as_ref(), Ok(&turn));
        corruptions(&packet, FromPage::decode);
        assert_eq!(turn.validate_reply(&ToPage::TakeRequest { id }), Ok(()));
        assert_eq!(turn.validate_reply(&ToPage::Stop { id }), Err(Error::UnexpectedReply));
        packet[13..21].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
    }
    let address = "http://localhost/worker.js";
    let size = MAX_WORKER_MESSAGE - address.len() - 8 - "茶".len();
    for (turn, expected) in [
        (run(address, 200, MAX_SCRIPT as u32), Some(MAX_SCRIPT)),
        (command(WorkerEvent::Run { address: address.into(), kind: WorkerKind::DedicatedModule("茶".into()), environment: vec![8], bytes: 41 }), Some(41)),
        (command(WorkerEvent::Run { address: address.into(), kind: WorkerKind::Service, environment: vec![8], bytes: 17 }), Some(17)),
        (command(WorkerEvent::Run { address: address.into(), kind: WorkerKind::ServiceModule, environment: vec![8], bytes: 17 }), Some(17)),
        (command(WorkerEvent::Registration(ServiceState::Installing)), None),
        (command(WorkerEvent::Registration(ServiceState::Active { claimed: false })), None),
        (command(WorkerEvent::Message(vec![255; 128])), None),
        (command(WorkerEvent::Exit(WorkerExit::Closed)), None),
        (command(WorkerEvent::Exit(WorkerExit::Failed)), None),
        (command(WorkerEvent::Exit(WorkerExit::InvalidScriptType)), None),
    ] {
        assert_eq!(turn.attachment_len(), Ok(expected));
        let mut packet = turn.encode().unwrap();
        assert_eq!(ToPage::decode(&packet).as_ref(), Ok(&turn));
        corruptions(&packet, ToPage::decode);
        assert_eq!(FromPage::Completed { id }.validate_reply(&turn), Ok(()));
        packet[13..21].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
    }
    let mut state = command(WorkerEvent::Registration(ServiceState::Installing)).encode().unwrap();
    let mut report = action(WorkerAction::Registration(ServiceState::Installing)).encode().unwrap();
    for byte in [0, 4, u8::MAX] {
        *state.last_mut().unwrap() = byte;
        *report.last_mut().unwrap() = byte;
        assert_eq!(ToPage::decode(&state), Err(Error::InvalidWorker));
        assert_eq!(FromPage::decode(&report), Err(Error::InvalidWorker));
    }
    for turn in [start("/", MAX_WORKER_MESSAGE - 5 - "茶".len()), action(WorkerAction::Message(vec![0; MAX_WORKER_MESSAGE]))] {
        let mut packet = turn.encode().unwrap();
        assert_eq!(FromPage::decode(&packet), Ok(turn));
        packet.push(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::PacketTooLarge));
    }
    for turn in [run(address, size, 0), command(WorkerEvent::Message(vec![255; MAX_WORKER_MESSAGE]))] {
        let mut packet = turn.encode().unwrap();
        assert_eq!(ToPage::decode(&packet), Ok(turn));
        packet.push(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::PacketTooLarge));
    }
    assert_eq!(start("//elsewhere", 1).encode(), Err(Error::InvalidReference));
    assert_eq!(start("/", 0).encode(), Err(Error::InvalidWorker));
    assert_eq!(start("/", MAX_WORKER_MESSAGE - 4 - "茶".len()).encode(), Err(Error::PacketTooLarge));
    assert_eq!(run(address, size + 1, 0).encode(), Err(Error::PacketTooLarge));
    assert_eq!(run(address, 1, MAX_SCRIPT as u32 + 1).encode(), Err(Error::AttachmentTooLarge));
    assert_eq!(run("", size, 1).encode(), Err(Error::InvalidWorker));
    assert_eq!(action(WorkerAction::Message(Vec::new())).encode(), Err(Error::InvalidWorker));
    assert_eq!(command(WorkerEvent::Message(vec![1; MAX_WORKER_MESSAGE + 1])).encode(), Err(Error::InvalidWorker));
    let mut packet = action(WorkerAction::Message(vec![42])).encode().unwrap();
    packet[4] = 63;
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
    packet[4] = 60;
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
    packet[4] = 61;
    assert_eq!(FromPage::decode(&packet), Err(Error::UnknownTag(61)));
}

#[test]
fn socket_turns_are_framed_and_directional() {
    let id = ID;
    let serial = NonZeroU64::MAX;
    let take = ToPage::TakeRequest { id };
    let close = || Some(SocketClose { code: 3000, reason: "bye".into() });
    for action in [
        SocketAction::Open("/room?x=//".into()), SocketAction::Text("é\0".into()), SocketAction::Binary(vec![0, 255]),
        SocketAction::Close(None), SocketAction::Close(close()), SocketAction::Abort,
    ] {
        let message = FromPage::Socket { id, serial, action };
        let mut bytes = message.encode().unwrap();
        assert_eq!(FromPage::decode(&bytes).as_ref(), Ok(&message));
        corruptions(&bytes, FromPage::decode);
        assert_eq!(message.validate_reply(&take), Ok(()));
        assert_eq!(message.validate_reply(&ToPage::Title { id }), Err(Error::UnexpectedReply));
        bytes[13..21].fill(0);
        assert_eq!(FromPage::decode(&bytes), Err(Error::ZeroSerial));
    }
    for event in [
        SocketEvent::Opened, SocketEvent::Sent(0), SocketEvent::Text(String::new()), SocketEvent::Binary(vec![0, 255]),
        SocketEvent::Closed(None), SocketEvent::Closed(close()), SocketEvent::Failed,
    ] {
        let message = ToPage::Socket { id, serial, event };
        let mut bytes = message.encode().unwrap();
        assert_eq!(ToPage::decode(&bytes).as_ref(), Ok(&message));
        corruptions(&bytes, ToPage::decode);
        assert_eq!(FromPage::Completed { id }.validate_reply(&message), Ok(()));
        assert_eq!(FromPage::Completed { id: serial }.validate_reply(&message), Err(Error::UnexpectedReply));
        bytes[13..21].fill(0);
        assert_eq!(ToPage::decode(&bytes), Err(Error::ZeroSerial));
    }
}

#[test]
fn socket_data_and_close_limits_apply_in_both_directions() {
    let action = |action| FromPage::Socket { id: ID, serial: ID, action };
    let event = |event| ToPage::Socket { id: ID, serial: ID, event };
    for path in ["", "//host", "/x//y", "ws://host/x", "/a#b", "/\\host", "/\n"] {
        assert_eq!(action(SocketAction::Open(path.into())).encode(), Err(Error::InvalidReference));
    }
    let open = action(SocketAction::Open(format!("/{}", "x".repeat(MAX_REFERENCE - 1))));
    assert_eq!(FromPage::decode(&open.encode().unwrap()), Ok(open));
    let full = action(SocketAction::Binary(vec![255; MAX_SOCKET_MESSAGE]));
    assert_eq!(FromPage::decode(&full.encode().unwrap()), Ok(full));
    let text = event(SocketEvent::Text("é".repeat(MAX_SOCKET_MESSAGE / 2)));
    assert_eq!(ToPage::decode(&text.encode().unwrap()), Ok(text));
    assert_eq!(action(SocketAction::Text("x".repeat(MAX_SOCKET_MESSAGE + 1))).encode(), Err(Error::InvalidSocket));
    assert_eq!(event(SocketEvent::Binary(vec![0; MAX_SOCKET_MESSAGE + 1])).encode(), Err(Error::InvalidSocket));
    assert_eq!(event(SocketEvent::Sent(MAX_SOCKET_MESSAGE as u32 + 1)).encode(), Err(Error::InvalidSocket));
    let close = |code, bytes| Some(SocketClose { code, reason: "x".repeat(bytes) });
    assert!(event(SocketEvent::Closed(close(1001, 123))).encode().is_ok());
    let gateway = event(SocketEvent::Closed(close(1014, 123)));
    assert_eq!(ToPage::decode(&gateway.encode().unwrap()), Ok(gateway));
    assert_eq!(action(SocketAction::Close(close(1014, 0))).encode(), Err(Error::InvalidSocket));
    assert_eq!(event(SocketEvent::Closed(close(1015, 0))).encode(), Err(Error::InvalidSocket));
    assert!(action(SocketAction::Close(close(4999, 123))).encode().is_ok());
    assert_eq!(action(SocketAction::Close(close(1001, 0))).encode(), Err(Error::InvalidSocket));
    assert_eq!(event(SocketEvent::Closed(close(1006, 0))).encode(), Err(Error::InvalidSocket));
    assert_eq!(event(SocketEvent::Closed(close(1000, 124))).encode(), Err(Error::InvalidSocket));
    let mut packet = action(SocketAction::Text("a".into())).encode().unwrap();
    *packet.last_mut().unwrap() = 0xff;
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidUtf8));
    let mut packet = event(SocketEvent::Closed(close(3000, 0))).encode().unwrap();
    packet[23..25].copy_from_slice(&1005u16.to_le_bytes());
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidSocket));
    let mut packet = event(SocketEvent::Sent(0)).encode().unwrap();
    packet[3] = 2;
    assert_eq!(FromPage::decode(&packet), Err(Error::UnknownTag(57)));
}

#[test]
fn version_one_browser_packets() {
    let slot = WorldSlot::new(32).unwrap();
    let id = NonZeroU64::new(0x0807_0605_0403_0201).unwrap();
    let serial = NonZeroU64::new(0x1817_1615_1413_1211).unwrap();
    let cookie = NonZeroU32::new(0x1413_1211).unwrap();
    for (request, packet, size) in [
        (ToPage::Keyboard { id, input: KeyboardInput::Text("é".into()) },
            &b"VP\x01\x01\x2d\x01\x02\x03\x04\x05\x06\x07\x08\0\x02\0\xc3\xa9"[..], None),
        (ToPage::CookieValue { id, serial: cookie, bytes: 258 },
            &b"VP\x01\x01\x1e\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x02\x01\0\0"[..], Some(258)),
        (ToPage::CookieWritten { id, serial: cookie },
            &b"VP\x01\x01\x1f\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14"[..], None),
        (ToPage::CookieFailed { id, serial: cookie, reason: CookieFailure::Denied },
            &b"VP\x01\x01\x20\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x01"[..], None),
        (ToPage::CookieFailed { id, serial: cookie, reason: CookieFailure::Limit },
            &b"VP\x01\x01\x20\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x02"[..], None),
        (ToPage::TakeRequest { id }, &b"VP\x01\x01\x10\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Viewport { id, width: 800, height: 600 },
            &b"VP\x01\x01\x17\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0"[..], None),
        (ToPage::Scroll { id, width: 800, height: 600, x: 258, y: 515 },
            &b"VP\x01\x01\x18\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x02\x01\0\0\x03\x02\0\0"[..], None),
        (ToPage::Reveal { id, width: 800, height: 600, node: 258 },
            &b"VP\x01\x01\x19\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x02\x01\0\0"[..], None),
        (ToPage::CheckRequest { id, serial },
            &b"VP\x01\x01\x16\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18"[..], None),
        (ToPage::Counters { id }, &b"VP\x01\x01\x13\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::HeapUsage { id }, &b"VP\x01\x01\x1a\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::CollectGarbage { id }, &b"VP\x01\x01\x1b\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (emulation(id),
            &b"VP\x01\x01\x2f\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x05\0fr-CA\x03\0UTC"[..], None),
        (ToPage::SetIdentity { id, identity: identity() },
            &b"VP\x01\x01\x1d\x01\x02\x03\x04\x05\x06\x07\x08\x01\0A\x01\0B\x02\x02\0fr\x02\0\xc3\xa9"[..], None),
        (ToPage::NavigateFragment { id, bytes: 0x010203 },
            &b"VP\x01\x01\x33\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\0"[..], Some(0x010203)),
        (ToPage::TraverseFragment { id, bytes: 0x010203, delta: -49 },
            &b"VP\x01\x01\x99\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\0\xcf\xff\xff\xff"[..], Some(0x010203)),
        (ToPage::SetRelayedAddress { id, bytes: 0x010203 },
            &b"VP\x01\x01\x8d\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\0"[..], Some(0x010203)),
        (ToPage::SetAddress { id, bytes: 0x010203 },
            &b"VP\x01\x01\x22\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\0"[..], Some(0x010203)),
        (ToPage::Capture { id, width: 800, height: 600, content_width: 785, content_height: 1200 },
            &b"VP\x01\x01\x1c\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x11\x03\0\0\xb0\x04\0\0"[..], None),
        (ToPage::HitTest { id, width: 800, height: 600, x: 799, y: 599 },
            &b"VP\x01\x01\x14\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x1f\x03\0\0\x57\x02\0\0"[..], None),
        (ToPage::ClientRects { id, width: 800, height: 600, node: 258 },
            &b"VP\x01\x01\x15\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x02\x01\0\0"[..], None),
        (ToPage::ContentQuads { id, width: 800, height: 600, node: 258 },
            &b"VP\x01\x01\x25\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x02\x01\0\0"[..], None),
        (ToPage::InspectorBounds { id, width: 800, height: 600, node: 258 },
            &b"VP\x01\x01\x26\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\0\0\x58\x02\0\0\x02\x01\0\0"[..], None),
        (ToPage::Response { id, serial, status: 404, format: ResponseFormat::Wasm, bytes: 258 },
            &b"VP\x01\x01\x2e\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18\x94\x01\x02\x01\0\0"[..],
            Some(258)),
        (ToPage::Response { id, serial, status: 404, format: ResponseFormat::Text, bytes: 258 },
            &b"VP\x01\x01\x11\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18\x94\x01\x02\x01\0\0"[..],
            Some(258)),
        (ToPage::NetworkError { id, serial },
            &b"VP\x01\x01\x12\x01\x02\x03\x04\x05\x06\x07\x08\x11\x12\x13\x14\x15\x16\x17\x18"[..], None),
        (ToPage::Commit { id, path: "/é".into(), bytes: 0x0001_0203 },
            &b"VP\x01\x01\x01\x01\x02\x03\x04\x05\x06\x07\x08\x03\x02\x01\x00\x03\x00/\xc3\xa9"[..], Some(0x0001_0203)),
        (ToPage::CreateWorld { id, slot }, &b"VP\x01\x01\x27\x01\x02\x03\x04\x05\x06\x07\x08\x20"[..], None),
        (ToPage::EvaluateWorld { id, slot, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x28\x01\x02\x03\x04\x05\x06\x07\x08\x20\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::EvaluateWorldByValue { id, slot, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x29\x01\x02\x03\x04\x05\x06\x07\x08\x20\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::Evaluate { id, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x04\x01\x02\x03\x04\x05\x06\x07\x08\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::EvaluateByValue { id, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x24\x01\x02\x03\x04\x05\x06\x07\x08\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::AwaitValue { id, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x30\x01\x02\x03\x04\x05\x06\x07\x08\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::PollEvaluation { id, evaluation: ID },
            &b"VP\x01\x01\x31\x01\x02\x03\x04\x05\x06\x07\x08\x01\0\0\0\0\0\0\0"[..], None),
        (ToPage::CancelEvaluation { id, evaluation: ID },
            &b"VP\x01\x01\x32\x01\x02\x03\x04\x05\x06\x07\x08\x01\0\0\0\0\0\0\0"[..], None),
        (ToPage::Execute { id, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x0a\x01\x02\x03\x04\x05\x06\x07\x08\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::PreloadWorld { id, slot, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x50\x01\x02\x03\x04\x05\x06\x07\x08\x20\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::Preload { id, bytes: 0x0001_0204 },
            &b"VP\x01\x01\x09\x01\x02\x03\x04\x05\x06\x07\x08\x04\x02\x01\x00"[..], Some(0x0001_0204)),
        (ToPage::ObserveChanges { id }, &b"VP\x01\x01\x2a\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::DrainChanges { id }, &b"VP\x01\x01\x2b\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::DisableChanges { id }, &b"VP\x01\x01\x2c\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Snapshot { id }, &b"VP\x01\x01\x0b\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Query { id, scope: 258, bytes: 4 },
            &b"VP\x01\x01\x0c\x01\x02\x03\x04\x05\x06\x07\x08\x02\x01\0\0\x04\0\0\0"[..], Some(4)),
        (ToPage::OuterHtml { id, node: 258 },
            &b"VP\x01\x01\x0d\x01\x02\x03\x04\x05\x06\x07\x08\x02\x01\0\0"[..], None),
        (ToPage::ResolveNode { id, node: 258 },
            &b"VP\x01\x01\x98\x01\x02\x03\x04\x05\x06\x07\x08\x02\x01\0\0"[..], None),
        (ToPage::Title { id }, &b"VP\x01\x01\x05\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Serialize { id }, &b"VP\x01\x01\x06\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Accessibility { id }, &b"VP\x01\x01\x97\x01\x02\x03\x04\x05\x06\x07\x08"[..], None),
        (ToPage::Present { id, width: 800, height: 600 },
            &b"VP\x01\x01\x8c\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\x00\x00\x58\x02\x00\x00"[..], None),
        (ToPage::Render { id, width: 800, height: 600 },
            &b"VP\x01\x01\x02\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\x00\x00\x58\x02\x00\x00"[..], None),
        (ToPage::Boxes { id, width: 800, height: 600 },
            &b"VP\x01\x01\x0e\x01\x02\x03\x04\x05\x06\x07\x08\x20\x03\x00\x00\x58\x02\x00\x00"[..], None),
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
fn resolved_nodes_require_a_node_handle() {
    let request = ToPage::ResolveNode { id: ID, node: 1 };
    assert_eq!(FromPage::Retained { id: ID, kind: ObjectKind::Node }.validate_reply(&request), Ok(()));
    assert_eq!(FromPage::Failed { id: ID, reason: Failure::Limit }.validate_reply(&request), Ok(()));
    assert_eq!(FromPage::Retained { id: ID, kind: ObjectKind::Object }.validate_reply(&request), Err(Error::UnexpectedReply));
    assert!(ToPage::ResolveNode { id: ID, node: MAX_NODES as u32 }.encode().is_err());
}

#[test]
fn accessibility_only_returns_a_value_or_failure() {
    let request = ToPage::Accessibility { id: ID };
    assert_eq!(FromPage::ByValue { id: ID, bytes: 8 }.validate_reply(&request), Ok(()));
    assert_eq!(FromPage::Failed { id: ID, reason: Failure::Limit }.validate_reply(&request), Ok(()));
    assert_eq!(FromPage::Serialized { id: ID, bytes: 8 }.validate_reply(&request), Err(Error::UnexpectedReply));
    assert_eq!(FromPage::Snapshot { id: ID, bytes: 100 }.validate_reply(&request), Err(Error::UnexpectedReply));
}

#[test]
fn version_one_page_packets() {
    let id = NonZeroU64::MAX;
    let serial = NonZeroU64::new(0x0807_0605_0403_0201).unwrap();
    let cookie = NonZeroU32::new(0x1413_1211).unwrap();
    for (reply, payload, size) in [
        (FromPage::KeyboardProcessed { id }, &[40][..], None),
        (FromPage::ReadCookie { id, serial: cookie }, &[27, 17, 18, 19, 20][..], None),
        (FromPage::WriteCookie { id, serial: cookie, bytes: 258 }, &[28, 17, 18, 19, 20, 2, 1, 0, 0][..], Some(258)),
        (FromPage::Request { kind: RequestKind::Fetch, id, serial, reference: "/é".into() },
            &[16, 1, 2, 3, 4, 5, 6, 7, 8, 3, 0, b'/', 0xc3, 0xa9][..], None),
        (FromPage::Request { id, serial, kind: RequestKind::Style, reference: "/a".into() },
            &[45, 1, 2, 3, 4, 5, 6, 7, 8, 2, 0, b'/', b'a'][..], None),
        (FromPage::InterceptExtensionRead { id, serial, reference: "https://a/".into() },
            &[143, 1, 2, 3, 4, 5, 6, 7, 8, 10, 0, b'h', b't', b't', b'p', b's', b':', b'/', b'/', b'a', b'/'][..], None),
        (FromPage::Request { id, serial, kind: RequestKind::Script, reference: "/b".into() },
            &[46, 1, 2, 3, 4, 5, 6, 7, 8, 2, 0, b'/', b'b'][..], None),
        (FromPage::Navigate { id, mode: NavigationMode::Push, reference: "/x".into() }, &[47, 2, 0, b'/', b'x'][..], None),
        (FromPage::Navigate { id, mode: NavigationMode::Replace, reference: "/".into() }, &[48, 1, 0, b'/'][..], None),
        (FromPage::FragmentChanged { id, mode: NavigationMode::Push, address: "about:blank#".into() },
            &[154, 12, 0, b'a', b'b', b'o', b'u', b't', b':', b'b', b'l', b'a', b'n', b'k', b'#'][..], None),
        (FromPage::FragmentChanged { id, mode: NavigationMode::Replace, address: "http://a/#x".into() },
            &[155, 11, 0, b'h', b't', b't', b'p', b':', b'/', b'/', b'a', b'/', b'#', b'x'][..], None),
        (FromPage::Idle { id }, &[17][..], None),
        (FromPage::WakeAfter { id, milliseconds: NonZeroU32::new(0x0403_0201).unwrap() }, &[39, 1, 2, 3, 4][..], None),
        (FromPage::Completed { id }, &[18][..], None),
        (FromPage::HeapUsage { id, used: 0x0102_0304, allocated: 0x0807_0605 },
            &[24, 4, 3, 2, 1, 5, 6, 7, 8][..], None),
        (FromPage::GarbageCollected { id }, &[25][..], None),
        (FromPage::Emulated { id }, &[41][..], None),
        (FromPage::EvaluationPending { id }, &[42][..], None),
        (FromPage::EvaluationCanceled { id }, &[43][..], None),
        (FromPage::IdentitySet { id }, &[26][..], None),
        (FromPage::AddressSet { id }, &[30][..], None),
        (FromPage::FragmentNavigated { id }, &[44][..], None),
        (FromPage::ByValue { id, bytes: 0x010203 }, &[32, 3, 2, 1, 0][..], Some(0x010203)),
        (FromPage::ValueError { id, reason: ValueFailure::Chain }, &[33, 1][..], None),
        (FromPage::ValueError { id, reason: ValueFailure::Unsupported }, &[33, 2][..], None),
        (FromPage::ValueError { id, reason: ValueFailure::Internal }, &[33, 3][..], None),
        (FromPage::Viewport { id, metrics: metrics([85, 65, 258, 515, 1, 300]) },
            &[23, 85, 0, 0, 0, 65, 0, 0, 0, 2, 1, 0, 0, 3, 2, 0, 0, 1, 0, 0, 0, 44, 1, 0, 0][..], None),
        (FromPage::RequestState { id, serial, state: RequestState::Live },
            &[22, 1, 2, 3, 4, 5, 6, 7, 8, 1][..], None),
        (FromPage::RequestState { id, serial, state: RequestState::Aborted },
            &[22, 1, 2, 3, 4, 5, 6, 7, 8, 2][..], None),
        (FromPage::Counters { id, nodes: 258, listeners: 0x0403_0201 }, &[19, 2, 1, 0, 0, 1, 2, 3, 4][..], None),
        (FromPage::HitTest { id, node: NonZeroU32::new(258) }, &[20, 2, 1, 0, 0][..], None),
        (FromPage::HitTest { id, node: None }, &[20, 0, 0, 0, 0][..], None),
        (FromPage::ClientRects { id, bytes: 39 }, &[21, 39, 0, 0, 0][..], Some(39)),
        (FromPage::ContentQuads { id, bytes: 71 }, &[34, 71, 0, 0, 0][..], Some(71)),
        (FromPage::InspectorBounds { id, bytes: 7 }, &[35, 7, 0, 0, 0][..], Some(7)),
        (FromPage::Loaded { id, bytes: 0x10_20 }, &[1u8, 0x20, 0x10, 0, 0][..], Some(0x10_20)),
        (FromPage::Frame { id, width: 512, height: 3 }, &[2, 0, 2, 0, 0, 3, 0, 0, 0][..], Some(6144)),
        (FromPage::Failed { id, reason: Failure::Unsupported }, &[3, 1][..], None),
        (FromPage::Failed { id, reason: Failure::Resource }, &[3, 2][..], None),
        (FromPage::Failed { id, reason: Failure::Limit }, &[3, 3][..], None),
        (FromPage::Failed { id, reason: Failure::Internal }, &[3, 4][..], None),
        (FromPage::Failed { id, reason: Failure::Exception }, &[3, 5][..], None),
        (FromPage::Failed { id, reason: Failure::Interrupted }, &[3, 6][..], None),
        (FromPage::Stopped { id }, &[4][..], None),
        (FromPage::Prepared { id }, &[10][..], None),
        (FromPage::Changes { id, bytes: 258 }, &[37, 2, 1, 0, 0][..], Some(258)),
        (FromPage::ChangesDisabled { id }, &[38][..], None),
        (FromPage::Snapshot { id, bytes: 258 }, &[12, 2, 1, 0, 0][..], Some(258)),
        (FromPage::Boxes { id, bytes: 139 }, &[14, 139, 0, 0, 0][..], Some(139)),
        (FromPage::MouseProcessed { id }, &[15][..], None),
        (FromPage::WheelProcessed { id }, &[29][..], None),
        (FromPage::Selected { id, node: None }, &[13, 0, 0, 0, 0][..], None),
        (FromPage::Selected { id, node: NonZeroU32::new(258) }, &[13, 2, 1, 0, 0][..], None),
        (FromPage::Executed { id }, &[11][..], None),
        (FromPage::WorldCreated { id, slot: WorldSlot::new(32).unwrap() }, &[36, 32][..], None),
        (FromPage::Evaluated { id, value: Primitive::Undefined }, &[5, 1][..], None),
        (FromPage::Evaluated { id, value: Primitive::Null }, &[5, 2][..], None),
        (FromPage::Evaluated { id, value: Primitive::Boolean(false) }, &[5, 3][..], None),
        (FromPage::Evaluated { id, value: Primitive::Boolean(true) }, &[5, 4][..], None),
        (FromPage::Evaluated { id, value: Primitive::Number(0x0102_0304_0506_0708) },
            &[5, 5, 8, 7, 6, 5, 4, 3, 2, 1][..], None),
        (FromPage::Evaluated { id, value: Primitive::String { bytes: 0x1002 } },
            &[5, 6, 2, 16, 0, 0][..], Some(0x1002)),
        (FromPage::Evaluated { id, value: Primitive::BigInt { bytes: 0x10203 } },
            &[5, 7, 3, 2, 1, 0][..], Some(0x10203)),
        (FromPage::Title { id, bytes: 0x1020 }, &[6, 0x20, 0x10, 0, 0][..], Some(0x1020)),
        (FromPage::Thrown { id, value: Primitive::Number((-0.0_f64).to_bits()) },
            &[7, 5, 0, 0, 0, 0, 0, 0, 0, 128][..], None),
        (FromPage::Thrown { id, value: Primitive::String { bytes: 0 } }, &[7, 6, 0, 0, 0, 0][..], Some(0)),
        (FromPage::Thrown { id, value: Primitive::BigInt { bytes: 1 } }, &[7, 7, 1, 0, 0, 0][..], Some(1)),
        (FromPage::Serialized { id, bytes: 0x1021 }, &[8, 0x21, 0x10, 0, 0][..], Some(0x1021)),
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
}

#[test]
fn a_wake_hint_requires_a_positive_delay_and_an_outstanding_poll() {
    let wake = FromPage::WakeAfter { id: ID, milliseconds: NonZeroU32::MIN };
    let mut packet = wake.encode().unwrap();
    assert_eq!(FromPage::decode(&packet), Ok(wake.clone()));
    assert_eq!(wake.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
    assert_eq!(wake.validate_reply(&ToPage::Stop { id: ID }), Err(Error::UnexpectedReply));
    packet[13..].fill(0);
    assert_eq!(FromPage::decode(&packet), Err(Error::ZeroWakeDelay));
}

#[test]
fn audio_is_one_inline_stereo_block_for_an_outstanding_poll() {
    let mut pcm = Box::new([0; AUDIO_BYTES]);
    pcm[..4].copy_from_slice(&[0, 128, 255, 127]);
    pcm[AUDIO_BYTES - 1] = 41;
    let block = FromPage::Audio { id: ID, milliseconds: NonZeroU32::new(7).unwrap(), pcm };
    let mut packet = block.encode().unwrap();
    assert_eq!(packet[4], 146);
    assert_eq!(packet.len(), 13 + 4 + 1920);
    assert_eq!(packet[13..21], [7, 0, 0, 0, 0, 128, 255, 127]);
    assert_eq!(packet.last(), Some(&41));
    assert_eq!(FromPage::decode(&packet), Ok(block.clone()));
    assert_eq!(block.attachment_len(), Ok(None));
    assert_eq!(block.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
    let other = NonZeroU64::new(2).unwrap();
    assert_eq!(block.validate_reply(&ToPage::TakeRequest { id: other }), Err(Error::UnexpectedReply));
    assert_eq!(block.validate_reply(&ToPage::Stop { id: ID }), Err(Error::UnexpectedReply));
    assert_eq!(FromPage::decode(&packet[..packet.len() - 1]), Err(Error::Truncated));
    packet.push(0);
    assert_eq!(FromPage::decode(&packet), Err(Error::TrailingData));
    packet.pop();
    packet[13] = 0;
    assert_eq!(FromPage::decode(&packet), Err(Error::ZeroWakeDelay));
}

#[test]
fn no_aliases_for_message_primitive_or_failure_tags() {
    let mut request = ToPage::Stop { id: ID }.encode().unwrap();
    let mut reply = FromPage::Stopped { id: ID }.encode().unwrap();
    request[4] = 98;
    assert_eq!(ToPage::decode(&request), Err(Error::Truncated));
    request[4] = 89;
    assert_eq!(ToPage::decode(&request), Err(Error::Truncated));
    request[4] = 81;
    reply[4] = 81;
    assert_eq!(ToPage::decode(&request), Err(Error::Truncated));
    assert_eq!(FromPage::decode(&reply), Err(Error::Truncated));
    let mut primitive = FromPage::Evaluated { id: ID, value: Primitive::Undefined }.encode().unwrap();
    let mut thrown = FromPage::Thrown { id: ID, value: Primitive::Null }.encode().unwrap();
    let mut failure = FromPage::Failed { id: ID, reason: Failure::Internal }.encode().unwrap();
    let mut value_error = FromPage::ValueError { id: ID, reason: ValueFailure::Chain }.encode().unwrap();
    for tag in u8::MIN..=u8::MAX {
        if !matches!(tag, 1..=64 | 67..=69 | 74..=81 | 86..=87 | 89..=91 | 94 | 98 | 100..=104 | 116..=117 | 120..=121 | 124..=125 | 127..=129 | 134 | 136 | 138..=142 | 149..=153 | 156 | 158) {
            request[4] = tag;
            assert_eq!(ToPage::decode(&request), Err(Error::UnknownTag(tag)));
        }
        if !matches!(tag, 1..=48 | 52..=56 | 58..=60 | 62..=63 | 65..=66 | 68 | 70..=74 | 76..=77 | 79 | 81..=85 | 87..=88 | 92..=93 | 95..=97 | 99..=101 | 105..=119 | 122..=123 | 126 | 130..=133 | 135 | 137 | 143..=148 | 154..=155 | 157 | 159..=161) {
            reply[4] = tag;
            assert_eq!(FromPage::decode(&reply), Err(Error::UnknownTag(tag)));
        }
        if !(1..=3).contains(&tag) {
            value_error[13] = tag;
            assert_eq!(FromPage::decode(&value_error), Err(Error::UnknownFailure(tag)));
        }
        if !(1..=6).contains(&tag) {
            failure[13] = tag;
            assert_eq!(FromPage::decode(&failure), Err(Error::UnknownFailure(tag)));
        }
        if !(1..=7).contains(&tag) {
            thrown[13] = tag;
            assert_eq!(FromPage::decode(&thrown), Err(Error::UnknownPrimitive(tag)));
            primitive[13] = tag;
            assert_eq!(FromPage::decode(&primitive), Err(Error::UnknownPrimitive(tag)));
        }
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
    assert_eq!(packet.len(), 13 + 4 + 2 + MAX_PATH);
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
        assert_eq!(reply.validate_reply(&ToPage::Present { id, width, height }), Ok(()));
        assert_eq!(ToPage::Boxes { id, width, height }.attachment_len(), Ok(None));
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(reply.attachment_len(), Ok(Some((width * height * 4) as usize)));
        assert_eq!(reply.validate_reply(&request), Ok(()));
    }
    for (width, height) in [(0, 1), (1, 0), (0, 0), (1, MAX_PIXELS as u32 + 1),
                            (65537, 65536), (u32::MAX, u32::MAX)] {
        assert_eq!(ToPage::Present { id, width, height }.encode(), Err(Error::InvalidDimensions));
        assert_eq!(ToPage::Render { id, width, height }.encode(), Err(Error::InvalidDimensions));
        assert_eq!(ToPage::Boxes { id, width, height }.encode(), Err(Error::InvalidDimensions));
        assert_eq!(FromPage::Frame { id, width, height }.encode(), Err(Error::InvalidDimensions));
        let mut packet = ToPage::Render { id, width: 1, height: 1 }.encode().unwrap();
        packet[13..17].copy_from_slice(&width.to_le_bytes());
        packet[17..21].copy_from_slice(&height.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
        packet[3] = 2;
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidDimensions));
        packet[3] = 1;
        packet[4] = 14;
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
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

#[test]
fn script_and_string_attachments_preserve_raw_utf16() {
    let units = [0xfeff, 0xd801, 0x0000, 0xdc00, 0xd83d, 0xde00];
    let bytes = [0xff, 0xfe, 1, 0xd8, 0, 0, 0, 0xdc, 0x3d, 0xd8, 0, 0xde];
    for role in [Utf16::Script, Utf16::String, Utf16::Storage] {
        assert_eq!(role.encode(&units).unwrap(), bytes);
        assert_eq!(role.decode(&bytes).unwrap(), units);
        assert!(role.encode(&[]).unwrap().is_empty());
        assert!(role.decode(&[]).unwrap().is_empty());
        assert_eq!(role.decode(&bytes[..11]), Err(Error::OddUtf16Length));
    }
    let medium = vec![0; MAX_SCRIPT + 2];
    assert_eq!(Utf16::Script.decode(&medium), Err(Error::AttachmentTooLarge));
    assert_eq!(Utf16::String.decode(&medium).unwrap().len(), medium.len() / 2);
    for (role, max) in [
        (Utf16::Script, MAX_SCRIPT), (Utf16::String, MAX_STRING), (Utf16::Storage, MAX_STORAGE_BYTES),
    ] {
        assert_eq!(role.encode(&vec![0; max / 2 + 1]), Err(Error::AttachmentTooLarge));
        assert_eq!(role.decode(&vec![0; max + 2]), Err(Error::AttachmentTooLarge));
    }
}

#[test]
fn attachment_metadata_is_even_and_bounded_on_both_wire_paths() {
    let source = |bytes| ToPage::Evaluate { id: ID, bytes };
    let string = |bytes| FromPage::Evaluated { id: ID, value: Primitive::String { bytes } };
    for len in [0, MAX_SCRIPT] {
        let request = source(len as u32);
        assert_eq!(request.attachment_len(), Ok(Some(len)));
        assert_eq!(ToPage::decode(&request.encode().unwrap()), Ok(request));
    }
    for len in [0, MAX_STRING] {
        let reply = string(len as u32);
        assert_eq!(reply.attachment_len(), Ok(Some(len)));
        assert_eq!(FromPage::decode(&reply.encode().unwrap()), Ok(reply));
    }
    for (len, error) in [(1, Error::OddUtf16Length), (MAX_SCRIPT as u32 - 1, Error::OddUtf16Length),
                         (MAX_SCRIPT as u32 + 2, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge)] {
        let mut packet = source(0).encode().unwrap();
        packet[13..].copy_from_slice(&len.to_le_bytes());
        assert_eq!(source(len).encode(), Err(error));
        assert_eq!(ToPage::decode(&packet), Err(error));
    }
    for (len, error) in [(1, Error::OddUtf16Length), (MAX_STRING as u32 - 1, Error::OddUtf16Length),
                         (MAX_STRING as u32 + 2, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge)] {
        let mut packet = string(0).encode().unwrap();
        packet[14..].copy_from_slice(&len.to_le_bytes());
        assert_eq!(string(len).encode(), Err(error));
        assert_eq!(FromPage::decode(&packet), Err(error));
    }
}

#[test]
fn numbers_preserve_signed_zero_infinities_and_nan_payloads() {
    for bits in [0, (-0.0_f64).to_bits(), 1, f64::INFINITY.to_bits(), f64::NEG_INFINITY.to_bits(),
                 0x7ff0_0000_0000_0001, 0xfff8_1234_5678_9abc] {
        let reply = FromPage::Evaluated { id: ID, value: Primitive::Number(bits) };
        assert_eq!(reply.attachment_len(), Ok(None));
        assert_eq!(FromPage::decode(&reply.encode().unwrap()), Ok(reply));
    }
}

#[test]
fn evaluation_replies_reject_mismatched_ids_and_operations() {
    let id = ID;
    let request = ToPage::Evaluate { id, bytes: 0 };
    let value = Primitive::Undefined;
    for reply in [FromPage::Evaluated { id, value }, FromPage::Failed { id, reason: Failure::Exception }] {
        assert_eq!(reply.validate_reply(&request), Ok(()));
        for other in [commit("/", 0), ToPage::Render { id, width: 1, height: 1 }, ToPage::Stop { id },
                      ToPage::Evaluate { id: NonZeroU64::MAX, bytes: 0 }] {
            assert_eq!(reply.validate_reply(&other), Err(Error::UnexpectedReply));
        }
    }
    for reason in [Failure::Unsupported, Failure::Limit, Failure::Internal, Failure::Resource] {
        assert_eq!(FromPage::Failed { id, reason }.validate_reply(&request), Ok(()));
    }
    for reply in [FromPage::Loaded { id, bytes: 0 }, FromPage::Frame { id, width: 1, height: 1 },
                  FromPage::Stopped { id }, FromPage::Evaluated { id: NonZeroU64::MAX, value }] {
        assert_eq!(reply.validate_reply(&request), Err(Error::UnexpectedReply));
    }
}

#[test]
fn polls_and_cancellations_name_earlier_evaluations_without_running_script() {
    let id = NonZeroU64::new(2).unwrap();
    let poll = ToPage::PollEvaluation { id, evaluation: ID };
    let cancel = ToPage::CancelEvaluation { id, evaluation: ID };
    let serial = NonZeroU32::MIN;
    let storage = FromPage::LocalStorage { id, serial, request: StorageRequest::Length };
    for command in [&poll, &cancel] {
        let mut packet = command.encode().unwrap();
        let last = packet.len() - 8;
        for n in [2u64, 3, u64::MAX] {
            packet[last..].copy_from_slice(&n.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidEvaluation));
        }
        packet[last..].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
        assert_eq!(storage.validate_storage(command, serial), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::EvaluationPending { id: ID }.validate_reply(command), Err(Error::UnexpectedReply));
    }
    for reply in [
        FromPage::EvaluationPending { id },
        FromPage::ByValue { id, bytes: 8 },
        FromPage::ValueError { id, reason: ValueFailure::Unsupported },
        FromPage::Evaluated { id, value: Primitive::Undefined },
        FromPage::Thrown { id, value: Primitive::Null },
        FromPage::Failed { id, reason: Failure::Exception },
    ] {
        assert_eq!(reply.validate_reply(&poll), Ok(()));
        assert_eq!(reply.validate_reply(&cancel), Err(Error::UnexpectedReply));
    }
    let canceled = FromPage::EvaluationCanceled { id };
    assert_eq!(canceled.validate_reply(&poll), Err(Error::UnexpectedReply));
    assert_eq!(canceled.validate_reply(&cancel), Ok(()));
    assert_eq!(canceled.validate_reply(&ToPage::AwaitValue { id, bytes: 2 }), Err(Error::UnexpectedReply));
}

#[test]
fn inspection_and_evaluation_replies_match_only_their_operations() {
    let id = ID;
    let value = Primitive::Undefined;
    let slot = WorldSlot::new(1).unwrap();
    let requests = [
        commit("/", 0), ToPage::Render { id, width: 1, height: 1 }, ToPage::Stop { id },
        ToPage::Evaluate { id, bytes: 0 }, ToPage::Title { id }, ToPage::Serialize { id },
        ToPage::Preload { id, bytes: 0 }, ToPage::Execute { id, bytes: 0 },
        ToPage::Snapshot { id }, ToPage::Query { id, scope: 0, bytes: 0 }, ToPage::OuterHtml { id, node: 0 },
        ToPage::Boxes { id, width: 1, height: 1 },
        mouse_request(1, 1),
        ToPage::TakeRequest { id },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Text, bytes: 0 },
        ToPage::NetworkError { id, serial: ID },
        ToPage::Counters { id },
        ToPage::HitTest { id, width: 1, height: 1, x: 0, y: 0 },
        ToPage::ClientRects { id, width: 1, height: 1, node: 1 },
        ToPage::CheckRequest { id, serial: ID },
        ToPage::Viewport { id, width: 1, height: 1 },
        ToPage::Scroll { id, width: 1, height: 1, x: 1, y: 2 },
        ToPage::Reveal { id, width: 1, height: 1, node: 1 },
        ToPage::HeapUsage { id },
        ToPage::CollectGarbage { id },
        ToPage::Capture { id, width: 1, height: 1, content_width: 4, content_height: 3 },
        ToPage::SetIdentity { id, identity: identity() },
        ToPage::Wheel { id, width: 1, height: 1, input: WheelInput::new(0., 0., 0., 1.).unwrap() },
        ToPage::SetAddress { id, bytes: 11 },
        ToPage::EvaluateByValue { id, bytes: 0 },
        ToPage::ContentQuads { id, width: 1, height: 1, node: 1 },
        ToPage::InspectorBounds { id, width: 1, height: 1, node: 1 },
        ToPage::CreateWorld { id, slot },
        ToPage::EvaluateWorld { id, slot, bytes: 0 },
        ToPage::EvaluateWorldByValue { id, slot, bytes: 0 },
        ToPage::ObserveChanges { id }, ToPage::DrainChanges { id }, ToPage::DisableChanges { id },
        ToPage::Keyboard { id, input: KeyboardInput::Up('a') },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Wasm, bytes: 0 },
        emulation(id),
        ToPage::AwaitValue { id, bytes: 0 },
        ToPage::NavigateFragment { id, bytes: 12 },
        ToPage::Socket { id, serial: ID, event: SocketEvent::Opened },
        ToPage::TraverseFragment { id, bytes: 12, delta: -1 },
    ];
    let serial = NonZeroU32::MIN;
    for parent in &requests {
        let can_run = matches!(parent, ToPage::Commit { .. } | ToPage::Execute { .. } | ToPage::Evaluate { .. }
            | ToPage::EvaluateByValue { .. } | ToPage::AwaitValue { .. } | ToPage::NavigateFragment { .. } | ToPage::TraverseFragment { .. }
            | ToPage::EvaluateWorld { .. } | ToPage::EvaluateWorldByValue { .. }
            | ToPage::Mouse { .. } | ToPage::Wheel { .. } | ToPage::Keyboard { .. } | ToPage::TakeRequest { .. }
            | ToPage::Response { .. } | ToPage::NetworkError { .. } | ToPage::Socket { .. });
        let expected = if can_run { Ok(()) } else { Err(Error::UnexpectedReply) };
        let storage = FromPage::LocalStorage { id, serial, request: StorageRequest::Length };
        assert_eq!(storage.validate_storage(parent, serial), expected, "{parent:?}");
        assert_eq!(storage.validate_reply(parent), Err(Error::UnexpectedReply));
        for callback in [FromPage::ReadCookie { id, serial }, FromPage::WriteCookie { id, serial, bytes: 0 }] {
            assert_eq!(callback.validate_cookie(parent, serial), expected, "{parent:?} {callback:?}");
            assert_eq!(callback.validate_reply(parent), Err(Error::UnexpectedReply), "{parent:?} {callback:?}");
        }
    }
    for (reply, request_index) in [
        (FromPage::Loaded { id, bytes: 0 }, 0),
        (FromPage::Frame { id, width: 1, height: 1 }, 1),
        (FromPage::Stopped { id }, 2),
        (FromPage::Evaluated { id, value }, 3),
        (FromPage::Thrown { id, value }, 3),
        (FromPage::Title { id, bytes: 0 }, 4),
        (FromPage::Serialized { id, bytes: 0 }, 5),
        (FromPage::Prepared { id }, 6),
        (FromPage::Executed { id }, 7),
        (FromPage::Snapshot { id, bytes: 100 }, 8),
        (FromPage::Boxes { id, bytes: 7 }, 11),
        (FromPage::MouseProcessed { id }, 12),
        (FromPage::Request { kind: RequestKind::Fetch, id, serial: ID, reference: "x".into() }, 13),
        (FromPage::Request { id, serial: ID, kind: RequestKind::Style, reference: "s".into() }, 13),
        (FromPage::Request { id, serial: ID, kind: RequestKind::Script, reference: "j".into() }, 13),
        (FromPage::InterceptExtensionRead { id, serial: ID, reference: "https://a/".into() }, 13),
        (FromPage::Navigate { id, mode: NavigationMode::Push, reference: "/new".into() }, 13),
        (FromPage::Navigate { id, mode: NavigationMode::Replace, reference: "/replace".into() }, 13),
        (FromPage::FragmentChanged { id, mode: NavigationMode::Push, address: "https://a/#x".into() }, 13),
        (FromPage::FragmentChanged { id, mode: NavigationMode::Replace, address: "about:blank#".into() }, 13),
        (FromPage::Socket { id, serial: ID, action: SocketAction::Open("/".into()) }, 13),
        (FromPage::Idle { id }, 13),
        (FromPage::WakeAfter { id, milliseconds: NonZeroU32::MAX }, 13),
        (FromPage::Completed { id }, 14),
        (FromPage::Counters { id, nodes: 1, listeners: 0 }, 16),
        (FromPage::HitTest { id, node: None }, 17),
        (FromPage::HitTest { id, node: Some(NonZeroU32::MIN) }, 17),
        (FromPage::ClientRects { id, bytes: 7 }, 18),
        (FromPage::RequestState { id, serial: ID, state: RequestState::Live }, 19),
        (FromPage::RequestState { id, serial: ID, state: RequestState::Aborted }, 19),
        (FromPage::Viewport { id, metrics: metrics([1, 1, 1, 1, 0, 0]) }, 20),
        (FromPage::HeapUsage { id, used: 1, allocated: 2 }, 23),
        (FromPage::GarbageCollected { id }, 24),
        (FromPage::Frame { id, width: 4, height: 3 }, 25),
        (FromPage::IdentitySet { id }, 26),
        (FromPage::WheelProcessed { id }, 27),
        (FromPage::AddressSet { id }, 28),
        (FromPage::ByValue { id, bytes: 8 }, 29),
        (FromPage::ContentQuads { id, bytes: 7 }, 30),
        (FromPage::InspectorBounds { id, bytes: 7 }, 31),
        (FromPage::WorldCreated { id, slot }, 32),
        (FromPage::Changes { id, bytes: 4 }, 36),
        (FromPage::ChangesDisabled { id }, 37),
        (FromPage::KeyboardProcessed { id }, 38),
        (FromPage::Emulated { id }, 40),
        (FromPage::EvaluationPending { id }, 41),
        (FromPage::FragmentNavigated { id }, 42),
        (FromPage::ValueError { id, reason: ValueFailure::Internal }, 29),
        (FromPage::Selected { id, node: None }, 9),
        (FromPage::Selected { id, node: Some(NonZeroU32::MIN) }, 9),
    ] {
        for (i, request) in requests.iter().enumerate() {
            let outer = matches!((request, &reply), (ToPage::OuterHtml { .. }, FromPage::Serialized { .. }));
            let completed = matches!((request, &reply), (ToPage::Response { .. } | ToPage::NetworkError { .. } | ToPage::Socket { .. },
                FromPage::Completed { .. }));
            let scroll = matches!((request, &reply),
                (ToPage::Scroll { .. } | ToPage::Reveal { .. }, FromPage::Viewport { .. }));
            let primitive = matches!((request, &reply),
                (ToPage::EvaluateByValue { .. } | ToPage::AwaitValue { .. }
                | ToPage::EvaluateWorld { .. } | ToPage::EvaluateWorldByValue { .. },
                    FromPage::Evaluated { .. } | FromPage::Thrown { .. }));
            let copied = matches!((request, &reply),
                (ToPage::AwaitValue { .. } | ToPage::EvaluateWorldByValue { .. },
                    FromPage::ByValue { .. } | FromPage::ValueError { .. }));
            let baseline = matches!((request, &reply), (ToPage::ObserveChanges { .. }, FromPage::Snapshot { .. }));
            let traversal = matches!((request, &reply), (ToPage::TraverseFragment { .. }, FromPage::FragmentNavigated { .. }));
            let expected = if i == request_index || outer || completed || scroll || primitive || copied || baseline || traversal {
                Ok(())
            } else { Err(Error::UnexpectedReply) };
            assert_eq!(reply.validate_reply(request), expected, "{request:?} {reply:?}");
        }
    }
    let exception = FromPage::Failed { id, reason: Failure::Exception };
    for request in &requests {
        let expected = match request {
            ToPage::Evaluate { .. } | ToPage::EvaluateByValue { .. } | ToPage::Execute { .. } | ToPage::AwaitValue { .. }
            | ToPage::EvaluateWorld { .. } | ToPage::EvaluateWorldByValue { .. } => Ok(()),
            _ => Err(Error::UnexpectedReply),
        };
        assert_eq!(exception.validate_reply(request), expected, "{request:?}");
        let interrupted = FromPage::Failed { id, reason: Failure::Interrupted };
        let allowed = !matches!(request, ToPage::Stop { .. });
        assert_eq!(interrupted.validate_reply(request).is_ok(), allowed, "{request:?}");
    }
    for request in &requests[4..] {
        for reason in [Failure::Unsupported, Failure::Resource, Failure::Limit, Failure::Internal] {
            assert_eq!(FromPage::Failed { id, reason }.validate_reply(request), Ok(()));
        }
    }
    let id = NonZeroU64::MAX;
    for reply in [FromPage::Title { id, bytes: 0 }, FromPage::Serialized { id, bytes: 0 },
                  FromPage::Boxes { id, bytes: 7 },
                  FromPage::MouseProcessed { id }, FromPage::WheelProcessed { id }, FromPage::KeyboardProcessed { id },
                  FromPage::Request { kind: RequestKind::Fetch, id, serial: ID, reference: "x".into() },
                  FromPage::Idle { id }, FromPage::WakeAfter { id, milliseconds: NonZeroU32::MIN }, FromPage::Completed { id },
                  FromPage::Counters { id, nodes: 1, listeners: 0 },
                  FromPage::HitTest { id, node: None }, FromPage::ClientRects { id, bytes: 7 },
                  FromPage::ContentQuads { id, bytes: 7 }, FromPage::InspectorBounds { id, bytes: 7 },
                  FromPage::WorldCreated { id, slot },
                  FromPage::RequestState { id, serial: ID, state: RequestState::Aborted },
                  FromPage::Viewport { id, metrics: metrics([1, 1, 1, 1, 0, 0]) },
                  FromPage::HeapUsage { id, used: 1, allocated: 2 }, FromPage::GarbageCollected { id },
                  FromPage::IdentitySet { id }, FromPage::AddressSet { id },
                  FromPage::Emulated { id }, FromPage::FragmentNavigated { id },
                  FromPage::ByValue { id, bytes: 8 }, FromPage::ValueError { id, reason: ValueFailure::Chain },
                  FromPage::Changes { id, bytes: 4 }, FromPage::ChangesDisabled { id },
                  FromPage::Snapshot { id, bytes: 100 }, FromPage::Selected { id, node: None },
                  FromPage::Failed { id, reason: Failure::Interrupted }, FromPage::Thrown { id, value }] {
        for request in &requests {
            assert_eq!(reply.validate_reply(request), Err(Error::UnexpectedReply));
        }
    }
}

#[test]
fn inspection_checks_dom_and_utf16_byte_counts_before_accepting_attachments() {
    let title = |bytes| FromPage::Title { id: ID, bytes };
    let thrown = |bytes| FromPage::Thrown { id: ID, value: Primitive::String { bytes } };
    let serialized = |bytes| FromPage::Serialized { id: ID, bytes };
    for (message, maximum, utf16) in [
        (title as fn(u32) -> FromPage, MAX_STRING, true),
        (thrown, MAX_STRING, true),
        (serialized, MAX_DOM, false),
    ] {
        for size in [0, maximum] {
            let reply = message(size as u32);
            assert_eq!(reply.attachment_len(), Ok(Some(size)));
            assert_eq!(FromPage::decode(&reply.encode().unwrap()), Ok(reply));
        }
        for len in [1, maximum as u32 - 1, maximum as u32 + 2, u32::MAX] {
            if len as usize <= maximum && !utf16 {
                assert_eq!(message(len).attachment_len(), Ok(Some(len as usize)));
                continue;
            }
            let error = if len as usize > maximum { Error::AttachmentTooLarge } else { Error::OddUtf16Length };
            assert_eq!(message(len).encode(), Err(error));
            let mut packet = message(0).encode().unwrap();
            let offset = packet.len() - 4;
            packet[offset..].copy_from_slice(&len.to_le_bytes());
            assert_eq!(FromPage::decode(&packet), Err(error));
        }
    }
    let units = [0xd800, 0, 0xdc00];
    let bytes = Utf16::String.encode(&units).unwrap();
    for reply in [title(6), thrown(6)] {
        assert_eq!(reply.attachment_len(), Ok(Some(bytes.len())));
        assert_eq!(Utf16::String.decode(&bytes).unwrap(), units);
    }
}

#[test]
fn thrown_primitives_keep_the_return_value_representation() {
    let id = ID;
    for value in [
        Primitive::Undefined, Primitive::Null, Primitive::Boolean(false), Primitive::Boolean(true),
        Primitive::Number(f64::INFINITY.to_bits()), Primitive::Number(f64::NEG_INFINITY.to_bits()),
        Primitive::Number(0xfff8_1234_5678_9abc), Primitive::String { bytes: 6 },
        Primitive::BigInt { bytes: 17 },
    ] {
        let thrown = FromPage::Thrown { id, value };
        let returned = FromPage::Evaluated { id, value };
        let packet = thrown.encode().unwrap();
        assert_eq!(FromPage::decode(&packet).unwrap(), thrown);
        assert_eq!(&packet[13..], &returned.encode().unwrap()[13..]);
        assert_eq!(thrown.attachment_len(), returned.attachment_len());
        assert_eq!(thrown.validate_reply(&ToPage::Evaluate { id, bytes: 2 }), Ok(()));
    }
}

fn fetch(serial: NonZeroU32, reference: &str) -> FromPage {
    FromPage::Fetch { id: ID, serial, destination: Destination::ClassicScript, reference: reference.into() }
}

#[test]
fn parser_exchange_packets_and_closed_codes() {
    let id = ID;
    let serial = NonZeroU32::new(0xfedc_ba98).unwrap();
    for (destination, code) in [
        (Destination::Style, 1), (Destination::ClassicScript, 2),
        (Destination::Image, 3), (Destination::ChildDocument, 4), (Destination::Font, 5),
    ] {
        let request = FromPage::Fetch { id, serial, destination, reference: "é".into() };
        let mut packet = b"VP\x01\x02\x09\x01\0\0\0\0\0\0\0\x98\xba\xdc\xfe".to_vec();
        packet.extend([code, 2, 0, 0xc3, 0xa9]);
        assert_eq!(request.id(), id);
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(request.encode().unwrap(), packet);
        assert_eq!(FromPage::decode(&packet), Ok(request));
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, FromPage::decode);
        for invalid in [0, 6, 255] {
            packet[17] = invalid;
            assert_eq!(FromPage::decode(&packet), Err(Error::UnknownDestination(invalid)));
        }
        packet[13..17].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
    }

    let success = ToPage::Fetched { id, serial, path: "/a".into(), bytes: 0x010203 };
    let mut packet = b"VP\x01\x01\x07\x01\0\0\0\0\0\0\0\x98\xba\xdc\xfe\x03\x02\x01\0\x02\0/a".to_vec();
    assert_eq!(success.encode().unwrap(), packet);
    assert_eq!(success.id(), id);
    assert_eq!(success.attachment_len(), Ok(Some(0x010203)));
    assert_eq!(ToPage::decode(&packet), Ok(success));
    assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
    corruptions(&packet, ToPage::decode);
    packet[13..17].fill(0);
    assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));

    let mut packet = b"VP\x01\x01\x08\x01\0\0\0\0\0\0\0\x98\xba\xdc\xfe\x01".to_vec();
    for (reason, code) in [(FetchFailure::Unsupported, 1), (FetchFailure::Resource, 2),
                           (FetchFailure::Limit, 3), (FetchFailure::Internal, 4)] {
        packet[17] = code;
        let reply = ToPage::FetchFailed { id, serial, reason };
        assert_eq!(reply.id(), id);
        assert_eq!(reply.attachment_len(), Ok(None));
        assert_eq!(reply.encode().unwrap(), packet);
        assert_eq!(ToPage::decode(&packet), Ok(reply));
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, ToPage::decode);
    }
    for code in [0, 5, 6, 255] {
        packet[17] = code;
        assert_eq!(ToPage::decode(&packet), Err(Error::UnknownFailure(code)));
    }
    packet[13..17].fill(0);
    assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
}

#[test]
fn references_are_unresolved_utf8_and_bounded_before_use() {
    let serial = NonZeroU32::MAX;
    for reference in ["../lib/%2E.js?x=1#hash", "/a b", &"é".repeat(MAX_REFERENCE / 2)] {
        let request = fetch(serial, reference);
        assert_eq!(FromPage::decode(&request.encode().unwrap()), Ok(request));
    }
    for reference in ["", "a\0b", "/a\nb", "\u{0080}", &"a".repeat(MAX_REFERENCE + 1)] {
        assert_eq!(fetch(serial, reference).encode(), Err(Error::InvalidReference));
        let mut packet = fetch(serial, "x").encode().unwrap();
        packet.truncate(18);
        packet.extend((reference.len() as u16).to_le_bytes());
        packet.extend(reference.as_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidReference));
    }
    let mut packet = fetch(serial, "x").encode().unwrap();
    packet[20] = 0xff;
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidUtf8));
    packet[18..20].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(FromPage::decode(&packet), Err(Error::Truncated));
}

#[test]
fn resource_success_requires_an_exact_sealed_body_and_a_decoded_path() {
    let response = |path: &str, bytes| ToPage::Fetched {
        id: ID, serial: NonZeroU32::MIN, path: path.into(), bytes,
    };
    let path = format!("/{}", "a".repeat(MAX_PATH - 1));
    for bytes in [0, MAX_RESOURCE as u32] {
        let reply = response(&path, bytes);
        let packet = reply.encode().unwrap();
        assert_eq!(packet.len(), MAX_RESOURCE_PACKET);
        assert_eq!(reply.attachment_len(), Ok(Some(bytes as usize)));
        assert_eq!(ToPage::decode(&packet), Ok(reply));
    }
    for bytes in [MAX_RESOURCE as u32 + 1, u32::MAX] {
        assert_eq!(response("/a", bytes).encode(), Err(Error::AttachmentTooLarge));
        let mut packet = response("/a", 0).encode().unwrap();
        packet[17..21].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::AttachmentTooLarge));
    }
    assert_eq!(response("/a/../b", 0).encode(), Err(Error::InvalidPath));
    assert_eq!(response(&(path + "x"), 0).encode(), Err(Error::InvalidPath));
    let mut packet = response("/a", 0).encode().unwrap();
    packet[23] = b'.';
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidPath));
    packet[23] = 0xff;
    assert_eq!(ToPage::decode(&packet), Err(Error::InvalidUtf8));
    packet[21..23].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(ToPage::decode(&packet), Err(Error::Truncated));
}

#[test]
fn binary_images_use_the_commit_serial_and_cannot_fetch_during_paint() {
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = serial.checked_add(1).unwrap();
    let fetch = FromPage::Fetch { id, serial, destination: Destination::Image, reference: "/tile.png".into() };
    let paint = ToPage::Render { id, width: 128, height: 96 };
    let wrong = Err(Error::UnexpectedReply);
    assert_eq!(fetch.validate_fetch(&commit("/doc", 44), serial), Ok(()));
    assert_eq!(fetch.validate_fetch(&paint, serial), wrong);
    let response = |serial| ToPage::Fetched { id, serial, path: "/tile.png".into(), bytes: 70 };
    assert_eq!(response(serial).validate_fetch_reply(&fetch), Ok(()));
    assert_eq!(response(next).validate_fetch_reply(&fetch), wrong);
    assert_eq!(ToPage::FetchFailed { id, serial: next, reason: FetchFailure::Resource }.validate_fetch_reply(&fetch), wrong);
}

#[test]
fn child_documents_must_fit_the_html_budget_and_belong_to_the_commit() {
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = serial.checked_add(1).unwrap();
    let child = FromPage::Fetch { id, serial, destination: Destination::ChildDocument, reference: "/frame".into() };
    let parent = commit("/doc", 44);
    assert_eq!(child.validate_fetch(&parent, serial), Ok(()));
    assert_eq!(child.validate_fetch(&parent, next), Err(Error::UnexpectedReply));
    assert_eq!(child.validate_fetch(&ToPage::Render { id, width: 20, height: 20 }, serial), Err(Error::UnexpectedReply));
    let reply = |serial, bytes| ToPage::Fetched { id, serial, path: "/frame".into(), bytes };
    assert_eq!(reply(serial, MAX_HTML as u32).validate_fetch_reply(&child), Ok(()));
    let large = reply(serial, MAX_HTML as u32 + 1);
    assert_eq!(large.validate_fetch_reply(&child), Err(Error::AttachmentTooLarge));
    assert_eq!(large.validate_fetch_reply(&fetch(serial, "script.js")), Ok(()));
    assert_eq!(reply(next, 0).validate_fetch_reply(&child), Err(Error::UnexpectedReply));
}

#[test]
fn one_fetch_at_a_time_never_finishes_the_commit() {
    let slot = WorldSlot::new(1).unwrap();
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = serial.checked_add(1).unwrap();
    let pending = commit("/doc", 44);
    let request = fetch(serial, "main.js");
    let second = fetch(next, "more.js");
    let stale = ToPage::Commit { id: NonZeroU64::MAX, path: "/old".into(), bytes: 0 };
    let loaded = FromPage::Loaded { id, bytes: 22 };
    let failed = FromPage::Failed { id, reason: Failure::Resource };
    let wrong = Err(Error::UnexpectedReply);
    assert_eq!(request.validate_fetch(&pending, serial), Ok(()));
    assert_eq!(request.validate_fetch(&pending, next), wrong);
    assert_eq!(second.validate_fetch(&pending, serial), wrong);
    assert_eq!(request.validate_fetch(&stale, serial), wrong);
    assert_eq!(loaded.validate_fetch(&pending, serial), wrong);
    assert_eq!(failed.validate_fetch(&pending, serial), wrong);
    assert_eq!(request.validate_reply(&pending), wrong);
    assert_eq!(pending.validate_fetch_reply(&request), wrong);
    for other in [
        ToPage::Title { id }, ToPage::Serialize { id }, ToPage::Render { id, width: 1, height: 1 },
        ToPage::Evaluate { id, bytes: 0 }, ToPage::Preload { id, bytes: 0 }, ToPage::Stop { id },
        ToPage::Execute { id, bytes: 0 },
        ToPage::Snapshot { id }, ToPage::Query { id, scope: 0, bytes: 0 }, ToPage::OuterHtml { id, node: 0 },
        ToPage::Boxes { id, width: 1, height: 1 },
        mouse_request(1, 1),
        ToPage::TakeRequest { id },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Text, bytes: 0 },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Wasm, bytes: 0 },
        ToPage::NetworkError { id, serial: ID },
        ToPage::Counters { id },
        ToPage::HitTest { id, width: 1, height: 1, x: 0, y: 0 },
        ToPage::ClientRects { id, width: 1, height: 1, node: 1 },
        ToPage::CheckRequest { id, serial: ID },
        ToPage::Viewport { id, width: 1, height: 1 },
        ToPage::Scroll { id, width: 1, height: 1, x: 1, y: 2 },
        ToPage::Reveal { id, width: 1, height: 1, node: 1 },
        ToPage::HeapUsage { id },
        ToPage::CollectGarbage { id },
        ToPage::Capture { id, width: 1, height: 1, content_width: 4, content_height: 3 },
        ToPage::SetIdentity { id, identity: identity() },
        emulation(id),
        ToPage::NavigateFragment { id, bytes: 12 },
        ToPage::TraverseFragment { id, bytes: 12, delta: -1 },
        ToPage::SetAddress { id, bytes: 11 },
        ToPage::EvaluateByValue { id, bytes: 0 },
        ToPage::ContentQuads { id, width: 1, height: 1, node: 1 },
        ToPage::InspectorBounds { id, width: 1, height: 1, node: 1 },
        ToPage::CreateWorld { id, slot },
        ToPage::EvaluateWorld { id, slot, bytes: 0 },
        ToPage::EvaluateWorldByValue { id, slot, bytes: 0 },
    ] {
        assert_eq!(request.validate_fetch(&other, serial), wrong);
        assert_eq!(request.validate_reply(&other), wrong);
        assert_eq!(other.validate_fetch_reply(&request), wrong);
    }
    for response in [
        ToPage::Fetched { id, serial, path: "/main.js".into(), bytes: 7 },
        ToPage::FetchFailed { id, serial, reason: FetchFailure::Unsupported },
    ] {
        assert_eq!(response.validate_fetch_reply(&request), Ok(()));
        assert_eq!(response.validate_fetch_reply(&second), wrong);
        let stale_request = FromPage::Fetch {
            id: NonZeroU64::MAX, serial, destination: Destination::Style, reference: "x".into(),
        };
        assert_eq!(response.validate_fetch_reply(&stale_request), wrong);
        assert_eq!(response.validate_fetch_reply(&loaded), wrong);
        assert_eq!(response.validate_fetch_reply(&failed), wrong);
        assert_eq!(request.validate_fetch(&response, serial), wrong);
        assert_eq!(loaded.validate_reply(&response), wrong);
        assert_eq!(failed.validate_reply(&response), wrong);
        assert_eq!(FromPage::Failed { id, reason: Failure::Interrupted }.validate_reply(&response), wrong);
    }
    assert_eq!(second.validate_fetch(&pending, next), Ok(()));
    assert_eq!(loaded.validate_reply(&pending), Ok(()));
    assert_eq!(loaded.validate_reply(&stale), wrong);
    assert_eq!(failed.validate_reply(&stale), wrong);
}

#[test]
fn preloads_require_one_bounded_utf16_script_and_matching_acknowledgement() {
    assert_eq!((MAX_PRELOADS, MAX_SCRIPT), (128, 1 << 20));
    check_script_ack(|id, bytes| ToPage::Preload { id, bytes }, FromPage::Prepared { id: ID });
    check_script_ack(|id, bytes| ToPage::PreloadWorld {
        id, slot: WorldSlot::new(MAX_WORLDS).unwrap(), bytes,
    }, FromPage::Prepared { id: ID });
}

#[test]
fn execution_discards_completion_values_and_reports_throws_without_handles() {
    check_script_ack(|id, bytes| ToPage::Execute { id, bytes }, FromPage::Executed { id: ID });
    let id = ID;
    let request = ToPage::Execute { id, bytes: 8 };
    let ack = FromPage::Executed { id };
    let exception = FromPage::Failed { id, reason: Failure::Exception };
    for reply in [ack, exception] {
        assert_eq!(reply.attachment_len(), Ok(None));
        assert_eq!(reply.validate_reply(&request), Ok(()));
        let mut packet = reply.encode().unwrap();
        packet.extend_from_slice(&1u64.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::TrailingData));
    }
    let value = Primitive::String { bytes: 8 };
    for reply in [FromPage::Evaluated { id, value }, FromPage::Thrown { id, value },
                  FromPage::Failed { id: NonZeroU64::MAX, reason: Failure::Exception }] {
        assert_eq!(reply.validate_reply(&request), Err(Error::UnexpectedReply));
    }
}

fn check_script_ack(request: fn(NonZeroU64, u32) -> ToPage, ack: FromPage) {
    let id = ID;
    let script = |bytes| request(id, bytes);
    for size in [0, MAX_SCRIPT] {
        let request = script(size as u32);
        assert_eq!(request.attachment_len(), Ok(Some(size)));
        assert_eq!(ack.validate_reply(&request), Ok(()));
        assert_eq!(ToPage::decode(&request.encode().unwrap()), Ok(request));
    }
    let bytes = Utf16::Script.encode(&[0xd800, 0, 0xdc00]).unwrap();
    assert_eq!(script(6).attachment_len(), Ok(Some(bytes.len())));
    for (size, error) in [
        (1, Error::OddUtf16Length), (MAX_SCRIPT as u32 - 1, Error::OddUtf16Length),
        (MAX_SCRIPT as u32 + 2, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge),
    ] {
        assert_eq!(script(size).encode(), Err(error));
        assert_eq!(ack.validate_reply(&script(size)), Err(error));
        let mut packet = script(0).encode().unwrap();
        let offset = packet.len() - 4;
        packet[offset..].copy_from_slice(&size.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(error));
    }
    let wrong = Err(Error::UnexpectedReply);
    assert_eq!(ack.validate_reply(&request(NonZeroU64::MAX, 0)), wrong);
    let serial = NonZeroU32::MIN;
    for response in [
        ToPage::Fetched { id, serial, path: "/script".into(), bytes: 0 },
        ToPage::FetchFailed { id, serial, reason: FetchFailure::Unsupported },
    ] {
        assert_eq!(ack.validate_reply(&response), wrong);
        assert_eq!(response.validate_fetch_reply(&ack), wrong);
    }
}

mod nodes;

fn model(node: u32) -> BoxModel {
    BoxModel {
        node,
        content: Rect { x: 1.25, y: -0.0, width: 3.5, height: 4.0 },
        padding: Rect { x: -1.0, y: -2.0, width: 6.0, height: 7.0 },
        border: Rect { x: -2.0, y: -3.0, width: 8.0, height: 9.0 },
        margin: Rect { x: 5.0, y: 4.0, width: 0.0, height: 0.0 },
    }
}

#[test]
fn boxes_preserve_wire_order_fractional_pixels_and_empty_layout() {
    let mut expected = b"VB\x01\x01\0\0\0\x02\x01\0\0".to_vec();
    for scalar in [1.25_f64, -0.0, 3.5, 4.0, -1.0, -2.0, 6.0, 7.0,
                   -2.0, -3.0, 8.0, 9.0, 5.0, 4.0, 0.0, 0.0] {
        expected.extend_from_slice(&scalar.to_le_bytes());
    }
    assert_eq!(encode_boxes(&[model(258)]), Ok(expected.clone()));
    let decoded = decode_boxes(&expected).unwrap();
    assert_eq!(decoded, [model(258)]);
    assert!(decoded[0].content.y.is_sign_negative());
    assert_eq!(encode_boxes(&[]).unwrap(), b"VB\x01\0\0\0\0");
    assert_eq!(decode_boxes(b"VB\x01\0\0\0\0").unwrap(), []);
    for end in 0..expected.len() {
        assert!(decode_boxes(&expected[..end]).is_err());
    }
    for index in 0..3 {
        let mut bad = expected.clone();
        bad[index] ^= 1;
        assert_eq!(decode_boxes(&bad), Err(Error::InvalidHeader));
    }
    for count in [0_u32, 2, u32::MAX] {
        let mut bad = expected.clone();
        bad[3..7].copy_from_slice(&count.to_le_bytes());
        assert_eq!(decode_boxes(&bad), Err(Error::InvalidBoxes));
    }
    expected.push(0);
    assert_eq!(decode_boxes(&expected), Err(Error::InvalidBoxes));
}

#[test]
fn boxes_bound_the_reply_before_accepting_a_sealed_attachment() {
    let request = ToPage::Boxes { id: ID, width: 800, height: 600 };
    let reply = |bytes| FromPage::Boxes { id: ID, bytes };
    let mut all: Vec<_> = (1..MAX_NODES as u32).map(model).collect();
    let mut data = encode_boxes(&all).unwrap();
    assert_eq!(data.len(), MAX_BOX_BYTES);
    assert_eq!(decode_boxes(&data), Ok(all.clone()));
    let max = MAX_BOX_BYTES as u32;
    assert_eq!(reply(max).validate_reply(&request), Ok(()));
    all.push(model(MAX_NODES as u32));
    assert_eq!(encode_boxes(&all), Err(Error::AttachmentTooLarge));
    data.push(0);
    assert_eq!(decode_boxes(&data), Err(Error::AttachmentTooLarge));
    for (bytes, error) in [(0, Error::Truncated), (6, Error::Truncated), (8, Error::InvalidBoxes),
                           (max - 1, Error::InvalidBoxes), (max + 1, Error::AttachmentTooLarge),
                           (u32::MAX, Error::AttachmentTooLarge)] {
        let mut packet = reply(7).encode().unwrap();
        packet[13..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(error));
        assert_eq!(reply(bytes).encode(), Err(error));
        assert_eq!(reply(bytes).validate_reply(&request), Err(error));
    }
}

#[test]
fn boxes_allow_gaps_but_require_strict_preorder_and_valid_node_numbers() {
    let mut bytes = encode_boxes(&[model(3), model(8)]).unwrap();
    assert_eq!(decode_boxes(&bytes).unwrap(), [model(3), model(8)]);
    for node in [0, 2, 3, MAX_NODES as u32, u32::MAX] {
        assert_eq!(encode_boxes(&[model(3), model(node)]), Err(Error::InvalidNode));
        bytes[139..143].copy_from_slice(&node.to_le_bytes());
        assert_eq!(decode_boxes(&bytes), Err(Error::InvalidNode));
    }
    assert_eq!(encode_boxes(&[model(0)]), Err(Error::InvalidNode));
    bytes[7..11].copy_from_slice(&0_u32.to_le_bytes());
    bytes[139..143].copy_from_slice(&8_u32.to_le_bytes());
    assert_eq!(decode_boxes(&bytes), Err(Error::InvalidNode));
}

#[test]
fn boxes_check_every_scalar_in_both_directions() {
    let limit = MAX_BOX_COORDINATE;
    let mut valid = model(1);
    valid.margin = Rect { x: -limit, y: limit, width: limit, height: limit };
    assert_eq!(decode_boxes(&encode_boxes(&[valid]).unwrap()).unwrap(), [valid]);
    for index in 0..16 {
        let lower = if index % 4 < 2 { -limit } else { 0.0 };
        for value in [lower - 0.25, limit + 0.25, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = model(1);
            let rect = [&mut bad.content, &mut bad.padding, &mut bad.border, &mut bad.margin];
            let rect = &mut *rect[index / 4];
            *[&mut rect.x, &mut rect.y, &mut rect.width, &mut rect.height][index % 4] = value;
            assert_eq!(encode_boxes(&[bad]), Err(Error::InvalidBoxes));
            let mut bytes = encode_boxes(&[model(1)]).unwrap();
            let start = 11 + index * 8;
            bytes[start..start + 8].copy_from_slice(&value.to_le_bytes());
            assert_eq!(decode_boxes(&bytes), Err(Error::InvalidBoxes));
        }
    }
}

fn mouse_request(width: u32, height: u32) -> ToPage {
    let input = MouseInput::new(0.0, 0.0, MouseAction::Move).unwrap();
    ToPage::Mouse { id: ID, width, height, input }
}

#[test]
fn mouse_packets_pin_the_action_coordinates_and_count() {
    for (action, code) in [
        (MouseAction::Move, [1, 0]),
        (MouseAction::Press { click_count: 0 }, [2, 0]),
        (MouseAction::Press { click_count: 1 }, [2, 1]),
        (MouseAction::Release { click_count: 0 }, [3, 0]),
        (MouseAction::Release { click_count: 255 }, [3, 255]),
    ] {
        let id = NonZeroU64::new(0x0807_0605_0403_0201).unwrap();
        let input = MouseInput::new(1.25, -0.5, action).unwrap();
        let request = ToPage::Mouse { id, width: 800, height: 600, input };
        let mut packet = b"VP\x01\x01\x0f\x01\x02\x03\x04\x05\x06\x07\x08".to_vec();
        packet.extend([32, 3, 0, 0, 88, 2, 0, 0]);
        packet.extend([0, 0, 0, 0, 0, 0, 244, 63, 0, 0, 0, 0, 0, 0, 224, 191]);
        packet.extend(code);
        assert_eq!(request.id(), id);
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(request.encode().unwrap(), packet);
        assert_eq!(ToPage::decode(&packet), Ok(request));
        corruptions(&packet, ToPage::decode);
    }
}

#[test]
fn keyboard_validates_keys_phases_and_utf8_before_dispatch() {
    let request = |input| ToPage::Keyboard { id: ID, input };
    for (phase, input, key) in [
        (1, KeyboardInput::RawDown('a'), b'a'),
        (2, KeyboardInput::Down('\r'), b'\r'),
        (3, KeyboardInput::Character('0'), b'0'),
        (4, KeyboardInput::Up(' '), b' '),
        (2, KeyboardInput::Down('\x08'), 8),
        (4, KeyboardInput::Up('\x08'), 8),
    ] {
        let request = request(input);
        let mut bytes = request.encode().unwrap();
        let mut expected = b"VP\x01\x01\x2d\x01\0\0\0\0\0\0\0".to_vec();
        expected.extend([phase, key]);
        assert_eq!(bytes, expected);
        assert_eq!(ToPage::decode(&bytes), Ok(request));
        for invalid in [0, 9, 10, b'A', b'!', 0xff] {
            bytes[14] = invalid;
            assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidKeyboardInput));
        }
        bytes[14] = key;
        for invalid_phase in 7..=u8::MAX {
            bytes[13] = invalid_phase;
            assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidKeyboardInput));
        }
    }
    for (phase, input) in [(7, KeyboardInput::ShiftRawDown('A')), (8, KeyboardInput::ShiftCharacter('A')),
        (9, KeyboardInput::ShiftUp('A'))] {
        let event = request(input);
        let mut bytes = event.encode().unwrap();
        assert_eq!(&bytes[13..], &[phase, b'A']);
        assert_eq!(ToPage::decode(&bytes), Ok(event));
        for key in 0..=u8::MAX {
            bytes[14] = key;
            assert_eq!(ToPage::decode(&bytes).is_ok(), key.is_ascii_uppercase());
        }
    }
    for input in [KeyboardInput::RawDown('\x08'), KeyboardInput::Character('\x08'), KeyboardInput::ShiftUp('a')] {
        assert_eq!(request(input).encode(), Err(Error::InvalidKeyboardInput));
    }
    for key in ['\0', '\n', 'É', 'š', '🌱'] {
        assert_eq!(request(KeyboardInput::Down(key)).encode(), Err(Error::InvalidKeyboardInput));
    }
    for text in [String::new(), "é🌱".into(), "é".repeat(MAX_INSERT_TEXT / 2)] {
        let command = request(KeyboardInput::Text(text));
        assert_eq!(ToPage::decode(&command.encode().unwrap()), Ok(command));
    }
    let oversize = request(KeyboardInput::Text("x".repeat(MAX_INSERT_TEXT + 1)));
    assert_eq!(oversize.encode(), Err(Error::InvalidKeyboardInput));
    let mut bytes = request(KeyboardInput::Text("x".repeat(MAX_INSERT_TEXT))).encode().unwrap();
    bytes[16] = 0xff;
    assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidUtf8));
    bytes[16] = b'x';
    bytes.push(b'x');
    bytes[14..16].copy_from_slice(&((MAX_INSERT_TEXT + 1) as u16).to_le_bytes());
    assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidKeyboardInput));
}

#[test]
fn seat_selection_and_paste_are_bounded_and_correlated() {
    let copy = ToPage::CopySelection { id: ID };
    let packet = copy.encode().unwrap();
    assert_eq!(packet[4], 156);
    assert_eq!(ToPage::decode(&packet), Ok(copy.clone()));
    corruptions(&packet, ToPage::decode);
    for text in [String::new(), "é中🌱".into(), "é".repeat(MAX_INSERT_TEXT / 2)] {
        let paste = ToPage::Keyboard { id: ID, input: KeyboardInput::Paste(text.clone()) };
        let reply = FromPage::SelectionText { id: ID, text };
        let packet = paste.encode().unwrap();
        assert_eq!(packet[13], 10);
        assert_eq!(ToPage::decode(&packet), Ok(paste.clone()));
        let response = reply.clone().encode().unwrap();
        assert_eq!(response[4], 157);
        assert_eq!(FromPage::decode(&response), Ok(reply.clone()));
        assert_eq!(reply.validate_reply(&copy), Ok(()));
        assert_eq!(reply.validate_reply(&paste), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::KeyboardProcessed { id: ID }.validate_reply(&copy), Err(Error::UnexpectedReply));
    }
    let text = "x".repeat(MAX_INSERT_TEXT + 1);
    let paste = ToPage::Keyboard { id: ID, input: KeyboardInput::Paste(text.clone()) };
    assert_eq!(paste.encode(), Err(Error::InvalidKeyboardInput));
    assert_eq!(FromPage::SelectionText { id: ID, text }.encode(), Err(Error::InvalidKeyboardInput));
}

#[test]
fn keyboard_select_all_packets_are_bounded_and_round_trip() {
    for (phase, input) in [(5, KeyboardInput::SelectAllDown), (6, KeyboardInput::SelectAllUp)] {
        let request = ToPage::Keyboard { id: ID, input };
        let mut expected = b"VP\x01\x01\x2d\x01\0\0\0\0\0\0\0".to_vec();
        expected.extend([phase, b'a']);
        let mut bytes = request.encode().unwrap();
        assert_eq!(bytes, expected);
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(ToPage::decode(&bytes), Ok(request));
        corruptions(&bytes, ToPage::decode);
        for key in 0..=u8::MAX {
            if key != b'a' {
                bytes[14] = key;
                assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidKeyboardInput), "phase {phase}, key {key}");
            }
        }
    }
}

#[test]
fn mouse_input_rejects_unknown_actions_and_clicks_on_move() {
    let mut bytes = mouse_request(1, 1).encode().unwrap();
    for code in 0..=u8::MAX {
        if !(1..=3).contains(&code) {
            bytes[37] = code;
            assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidMouseInput));
        }
    }
    bytes[37] = 1;
    for count in 1..=u8::MAX {
        bytes[38] = count;
        assert_eq!(ToPage::decode(&bytes), Err(Error::InvalidMouseInput));
    }
}

#[test]
fn mouse_coordinates_are_bounded_before_and_after_transport() {
    let limit = MAX_BOX_COORDINATE;
    for (x, y) in [(limit, -limit), (-limit, limit), (-0.0, 0.0)] {
        let input = MouseInput::new(x, y, MouseAction::Move).unwrap();
        let request = ToPage::Mouse { id: ID, width: 1, height: 1, input };
        let bytes = request.encode().unwrap();
        let ToPage::Mouse { input, .. } = ToPage::decode(&bytes).unwrap() else { panic!() };
        assert_eq!(input.x().to_bits(), x.to_bits());
        assert_eq!(input.y().to_bits(), y.to_bits());
        assert_eq!(input.action(), MouseAction::Move);
    }
    let mut packet = mouse_request(1, 1).encode().unwrap();
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, limit + 0.25, -limit - 0.25] {
        assert_eq!(MouseInput::new(value, 0.0, MouseAction::Move), Err(Error::InvalidMouseInput));
        assert_eq!(MouseInput::new(0.0, value, MouseAction::Move), Err(Error::InvalidMouseInput));
        for start in [21, 29] {
            packet[start..start + 8].copy_from_slice(&value.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidMouseInput));
            packet[start..start + 8].fill(0);
        }
    }
}

#[test]
fn mouse_acknowledgement_requires_a_valid_viewport() {
    let ack = FromPage::MouseProcessed { id: ID };
    let max = MAX_PIXELS as u32;
    assert_eq!(ack.validate_reply(&mouse_request(max, 1)), Ok(()));
    let mut packet = mouse_request(1, 1).encode().unwrap();
    for (width, height) in [(0, 1), (1, 0), (1, max + 1), (65536, 65536), (u32::MAX, u32::MAX)] {
        let request = mouse_request(width, height);
        assert_eq!(request.encode(), Err(Error::InvalidDimensions));
        assert_eq!(ack.validate_reply(&request), Err(Error::InvalidDimensions));
        packet[13..17].copy_from_slice(&width.to_le_bytes());
        packet[17..21].copy_from_slice(&height.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
    }
}

#[test]
fn queued_references_share_parser_limits_but_use_page_serials() {
    let request = |reference| FromPage::Request { kind: RequestKind::Fetch, id: ID, serial: NonZeroU64::MAX, reference };
    let full = "é".repeat(MAX_REFERENCE / 2);
    let mut bytes = request(full.clone()).encode().unwrap();
    assert_eq!(bytes.len(), MAX_RESOURCE_PACKET);
    assert_eq!(FromPage::decode(&bytes), Ok(request(full.clone())));
    bytes.push(b'x');
    assert_eq!(FromPage::decode(&bytes), Err(Error::PacketTooLarge));
    assert_eq!(request(full + "x").encode(), Err(Error::InvalidReference));
    let mut packet = request("ok".into()).encode().unwrap();
    for reference in ["", "\n", "a\0", "\u{0085}"] {
        assert_eq!(request(reference.into()).encode(), Err(Error::InvalidReference));
        packet.truncate(23);
        packet[21..23].copy_from_slice(&(reference.len() as u16).to_le_bytes());
        packet.extend_from_slice(reference.as_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidReference));
    }
    packet[23] = 0xff;
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidUtf8));
    packet[23..].copy_from_slice(b"ok");
    packet[13..21].fill(0);
    assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
}

#[test]
fn page_navigation_accepts_only_a_bounded_path_and_query() {
    for mode in [NavigationMode::Push, NavigationMode::Replace] {
        let navigation = |reference: &str| FromPage::Navigate { id: ID, mode, reference: reference.into() };
        let full = format!("/?{}", "x".repeat(MAX_REFERENCE - 2));
        let packet = navigation(&full).encode().unwrap();
        assert_eq!(FromPage::decode(&packet), Ok(navigation(&full)));
        let query = navigation("/path?q=//");
        assert_eq!(FromPage::decode(&query.encode().unwrap()), Ok(query));
        for reference in ["", "relative", "http://localhost/", "//elsewhere", "/x//y", "/x#y", "/x\n", "/\\a", &(full.clone() + "x")] {
            assert_eq!(navigation(reference).encode(), Err(Error::InvalidReference));
            let mut raw = packet[..13].to_vec();
            raw.extend_from_slice(&(reference.len() as u16).to_le_bytes());
            raw.extend_from_slice(reference.as_bytes());
            assert_eq!(FromPage::decode(&raw), Err(Error::InvalidReference));
        }
        let error = ToPage::NetworkError { id: ID, serial: ID };
        assert_eq!(error.validate_completion(&navigation("/")), Err(Error::UnexpectedReply));
    }
}

#[test]
fn relayed_http_is_an_explicit_top_level_commit() {
    let relayed = |bytes| ToPage::SetRelayedAddress { id: ID, bytes };
    let url = "http://100.96.0.1:8080/tea?x=1";
    let message = relayed(url.len() as u32);
    assert_eq!(message.address_text(url.as_bytes()), Ok(url));
    assert_eq!(message.address_text(&url.as_bytes()[1..]), Err(Error::Truncated));
    assert_eq!(relayed(0).encode(), Err(Error::InvalidAddress));
    for bad in ["about:blank", "https://100.96.0.1/", "http://127.0.0.1/\n"] {
        assert_eq!(relayed(bad.len() as u32).address_text(bad.as_bytes()), Err(Error::InvalidAddress));
    }
    assert_eq!(FromPage::AddressSet { id: ID }.validate_reply(&message), Ok(()));
    assert!(FromPage::IdentitySet { id: ID }.validate_reply(&message).is_err());
}

#[test]
fn referred_address_binds_browser_metadata_to_a_sealed_address() {
    let address = b"http://localhost:3000/page";
    let message = |referrer: &str, bytes| ToPage::SetAddressWithReferrer { id: ID, bytes, referrer: referrer.into() };
    let bytes = address.len() as u32;
    for source in ["http://127.0.0.1:5000/", "http://localhost:3000/source?q=a"] {
        let request = message(source, bytes);
        let packet = request.encode().unwrap();
        assert_eq!(packet[4], 67);
        assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
        assert_eq!(request.address_text(address), Ok("http://localhost:3000/page"));
        assert_eq!(request.address_text(&address[1..]), Err(Error::Truncated));
        assert_eq!(FromPage::AddressSet { id: ID }.validate_reply(&request), Ok(()));
        assert_eq!(FromPage::IdentitySet { id: ID }.validate_reply(&request), Err(Error::UnexpectedReply));
        corruptions(&packet, ToPage::decode);
    }
    let secure = "https://shop.test:8443/receipt";
    let source = "https://shop.test:8443/menu?order=tea";
    let with_referrer = message(source, secure.len() as u32);
    let packet = with_referrer.encode().unwrap();
    assert_eq!(ToPage::decode(&packet), Ok(with_referrer.clone()));
    assert_eq!(with_referrer.address_text(secure.as_bytes()), Ok(secure));
    assert_eq!(message(source, bytes).address_text(address), Err(Error::InvalidAddress));
    assert_eq!(message("http://shop.test/", secure.len() as u32).address_text(secure.as_bytes()), Err(Error::InvalidAddress));
    corruptions(&packet, ToPage::decode);
    assert_eq!(message("http://a/", 0).encode(), Err(Error::InvalidAddress));
    for bad in ["", "/relative", "http://x/path#token", "http://u:p@x/", "http://x/\n",
                "https://x/path#token", "https://u:p@x/", "https:///missing"] {
        assert_eq!(message(bad, bytes).encode(), Err(Error::InvalidReference));
    }
}

#[test]
fn file_input_uses_a_bound_document_key_and_only_a_basename() {
    let select = |key, name: &str, bytes| ToPage::SelectFile {
        id: ID, key: NonZeroU32::new(key).unwrap(), filename: name.into(), bytes,
    };
    for size in [0, 150000, MAX_POST as u32] {
        let request = select(MAX_NODES as u32, "資料.bin", size);
        let mut data = request.encode().unwrap();
        assert_eq!(data[4], 125);
        assert_eq!(ToPage::decode(&data), Ok(request.clone()));
        assert_eq!(request.attachment_len(), Ok(Some(size as usize)));
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&request), Ok(()));
        assert_eq!(FromPage::Idle { id: ID }.validate_reply(&request), Err(Error::UnexpectedReply));
        data[wire::HEADER..wire::HEADER + 4].fill(0);
        assert_eq!(ToPage::decode(&data), Err(Error::InvalidNode));
    }
    assert_eq!(select(MAX_NODES as u32 + 1, "file", 0).encode(), Err(Error::InvalidNode));
    assert_eq!(select(1, "file", MAX_POST as u32 + 1).encode(), Err(Error::AttachmentTooLarge));
    for name in ["", ".settings", "a/b", "a\\b", "a\nb", &"a".repeat(256)] {
        assert_eq!(select(1, name, 1).encode(), Err(Error::InvalidReference));
    }
}

#[test]
fn a_post_redirect_returns_only_a_local_location_to_fetch() {
    let pending = FromPage::Post {
        id: ID, serial: ID, content: PostType::Form, bytes: 7, reference: "/submit".into(),
    };
    let get = FromPage::Request { id: ID, serial: ID, reference: "/submit".into(), kind: RequestKind::Fetch };
    let redirect = |status, bytes| ToPage::Response { id: ID, serial: ID, status, format: ResponseFormat::Location, bytes };
    for status in [301, 302, 303, 307, 308] {
        let response = redirect(status, 8);
        let packet = response.encode().unwrap();
        assert_eq!(packet[4], 124);
        assert_eq!(ToPage::decode(&packet), Ok(response.clone()));
        assert_eq!(response.validate_completion(&pending), Ok(()));
        assert_eq!(response.validate_completion(&get), Err(Error::UnexpectedReply));
        assert_eq!(response.redirect_location(b"/confirm"), Ok("/confirm"));
        assert_eq!(response.redirect_location(b"//remote"), Err(Error::InvalidReference));
        assert_eq!(response.redirect_location(b"/a\r\ntest"), Err(Error::InvalidReference));
        assert_eq!(response.redirect_location(b"/bad"), Err(Error::Truncated));
        assert_eq!(response.response_text(b"/confirm"), Err(Error::UnexpectedReply));
    }
    assert_eq!(redirect(200, 1).encode(), Err(Error::InvalidStatus));
    assert_eq!(redirect(307, 0).encode(), Err(Error::InvalidReference));
    assert_eq!(redirect(307, MAX_POST_PATH as u32 + 1).encode(), Err(Error::AttachmentTooLarge));
}

#[test]
fn post_has_bounded_bytes_and_cannot_choose_an_authority_or_header() {
    let reference = format!("/{}", "a".repeat(MAX_POST_PATH - 1));
    let post = |content, bytes, path: &str| FromPage::Post {
        id: ID, serial: ID, reference: path.into(), content, bytes,
    };
    for kind in [PostType::Untyped, PostType::Text, PostType::Binary, PostType::Json, PostType::Form] {
        for bytes in [0, 150000, MAX_POST as u32] {
            let request = post(kind, bytes, &reference);
            let mut data = request.encode().unwrap();
            assert_eq!(data.len(), MAX_RESOURCE_PACKET);
            assert_eq!(data[4], 123);
            assert_eq!(FromPage::decode(&data), Ok(request.clone()));
            assert_eq!(request.attachment_len(), Ok(Some(bytes as usize)));
            assert_eq!(request.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
            assert_eq!(request.validate_reply(&ToPage::Title { id: ID }), Err(Error::UnexpectedReply));
            let response = ToPage::Response { id: ID, serial: ID, status: 422, format: ResponseFormat::Text, bytes: 0 };
            assert_eq!(response.validate_completion(&request), Ok(()));
            data[wire::HEADER + 8] = 255;
            assert_eq!(FromPage::decode(&data), Err(Error::InvalidReference));
        }
    }
    for path in ["", "//host/upload", "/a\\b", "/#1", "https://host/", "/\r", &format!("{reference}x")] {
        assert_eq!(post(PostType::Text, 1, path).encode(), Err(Error::InvalidReference));
    }
    assert_eq!(post(PostType::Binary, MAX_POST as u32 + 1, "/upload").encode(), Err(Error::AttachmentTooLarge));
}

#[test]
fn download_offers_one_blob_and_a_basename_only_on_poll() {
    let url = "blob:http://localhost:8000/example";
    let offer = |address: &str, filename: &str, bytes| FromPage::Download {
        id: ID, address: address.into(), filename: filename.into(), bytes,
    };
    for bytes in [0, 15, MAX_RESOURCE as u32] {
        let message = offer(url, "文書.txt", bytes);
        let packet = message.encode().unwrap();
        assert_eq!(packet[4], 122);
        assert_eq!(FromPage::decode(&packet), Ok(message.clone()));
        assert_eq!(message.attachment_len(), Ok(Some(bytes as usize)));
        assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
        assert_eq!(message.validate_reply(&ToPage::Title { id: ID }), Err(Error::UnexpectedReply));
        corruptions(&packet, FromPage::decode);
    }
    let mut packet = offer(url, "ab", 15).encode().unwrap();
    packet.pop();
    packet.push(b'/');
    assert_eq!(FromPage::decode(&packet), Err(Error::InvalidReference));
    for name in ["", ".", "..", ".part", "/abc", "a/b", "a\\b", "a\0b", "a\nb", &"e".repeat(256)] {
        assert_eq!(offer(url, name, 0).encode(), Err(Error::InvalidReference));
    }
    let secure = offer("blob:https://shop.test:8443/aa-bb", "receipt.txt", 15);
    assert_eq!(FromPage::decode(&secure.encode().unwrap()), Ok(secure));
    for address in ["http://a/b", "blob:file:///x", "blob:http://abc@a/b", "blob:https://a@shop.test/b",
                    "blob:https:///b", "blob:https://shop.test/a#b", "blob:https://shop.test/a\\b",
                    "blob:https://shop.test//b", &format!("{url}{}", "a".repeat(2048))] {
        assert_eq!(offer(address, "a", 1).encode(), Err(Error::InvalidReference));
    }
    assert_eq!(offer(url, "a", MAX_RESOURCE as u32 + 1).encode(), Err(Error::AttachmentTooLarge));
}

#[test]
fn absolute_navigation_is_distinct_from_a_path_or_a_subresource() {
    let full = format!("http://a/{}", "x".repeat(MAX_REFERENCE - "http://a/".len()));
    for (mode, tag) in [(NavigationMode::Push, 65), (NavigationMode::Replace, 66)] {
        let request = |url: &str| FromPage::NavigateUrl { id: ID, mode, address: url.into() };
        for address in ["http://localhost:7000/?path=//", "http://[::1]/x", &full] {
            let turn = request(address);
            let packet = turn.encode().unwrap();
            assert_eq!(packet[4], tag);
            assert_eq!(FromPage::decode(&packet), Ok(turn.clone()));
            assert_eq!(turn.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
            assert_eq!(turn.validate_reply(&ToPage::Title { id: ID }), Err(Error::UnexpectedReply));
            corruptions(&packet, FromPage::decode);
        }
        for bad in ["", "/", "//host/", "http:///x", "https://example.org/", "http://a", "http://a//x",
                    "http://u@a/", "http://a?x/", "http://a#x/", "http://a/\\b", "http://a/a b",
                    "http://a/\n", "http://a/x#y", &(full.clone() + "x")] {
            assert_eq!(request(bad).encode(), Err(Error::InvalidReference));
            let mut raw = request(&full).encode().unwrap();
            raw.truncate(13);
            raw.extend_from_slice(&(bad.len() as u16).to_le_bytes());
            raw.extend_from_slice(bad.as_bytes());
            assert_eq!(FromPage::decode(&raw), Err(Error::InvalidReference));
        }
    }
}

#[test]
fn queued_styles_and_scripts_require_successful_text() {
    let serial = NonZeroU64::MAX;
    for kind in [RequestKind::Style, RequestKind::Script] {
        let pending = FromPage::Request { id: ID, serial, kind, reference: "/a".into() };
        let reply = |status, format| ToPage::Response { id: ID, serial, status, format, bytes: 0 };
        for status in [200, 203, 207, 299] {
            assert_eq!(reply(status, ResponseFormat::Text).validate_completion(&pending), Ok(()));
        }
        assert_eq!(ToPage::NetworkError { id: ID, serial }.validate_completion(&pending), Ok(()));
        assert_eq!(reply(200, ResponseFormat::Wasm).validate_completion(&pending), Err(Error::UnexpectedReply));
        for status in [204, 205, 206, 300, 301, 304, 404, 500] {
            assert_eq!(reply(status, ResponseFormat::Text).validate_completion(&pending), Err(Error::UnexpectedReply));
        }
    }
}

#[test]
fn completions_use_serials_across_independent_message_ids() {
    let serial = NonZeroU64::MAX;
    let pending = FromPage::Request { kind: RequestKind::Fetch, id: ID, serial, reference: "/a".into() };
    let other = FromPage::Request { kind: RequestKind::Fetch, id: ID, serial: ID, reference: "/b".into() };
    let parser = fetch(NonZeroU32::MIN, "/a");
    let id = NonZeroU64::new(2).unwrap();
    let wrong = Err(Error::UnexpectedReply);
    for completion in [
        ToPage::Response { id, serial, status: 404, format: ResponseFormat::Text, bytes: 0 },
        ToPage::Response { id, serial, status: 404, format: ResponseFormat::Wasm, bytes: 0 },
        ToPage::Response { id, serial, status: 200, format: ResponseFormat::Png, bytes: 2 },
        ToPage::NetworkError { id, serial },
    ] {
        assert_eq!(completion.validate_completion(&pending), Ok(()));
        assert_eq!(completion.validate_completion(&other), wrong);
        assert_eq!(completion.validate_completion(&parser), wrong);
        assert_eq!(completion.validate_completion(&FromPage::Idle { id: ID }), wrong);
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&completion), wrong);
        assert_eq!(FromPage::Completed { id }.validate_reply(&completion), Ok(()));
        let mut packet = completion.encode().unwrap();
        packet[13..21].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
    }
    let fetched = ToPage::Fetched { id: ID, serial: NonZeroU32::MIN, path: "/a".into(), bytes: 0 };
    assert_eq!(fetched.validate_completion(&other), wrong);
    assert_eq!(fetched.validate_fetch_reply(&other), wrong);
    assert_eq!(fetched.response_text(b""), Err(Error::UnexpectedReply));
    assert_eq!(ToPage::NetworkError { id, serial }.response_text(b""), Err(Error::UnexpectedReply));
}

#[test]
fn intercepted_extension_read_only_accepts_local_json_or_failure() {
    let read = |reference: &str| FromPage::InterceptExtensionRead { id: ID, serial: ID, reference: reference.into() };
    for reference in ["/item", "http://a/", "https://a/\n"] {
        assert_eq!(read(reference).encode(), Err(Error::InvalidReference));
    }
    let pending = read("https://a/item");
    let response = |status, format, serial| ToPage::Response { id: ID, serial, status, format, bytes: 2 };
    assert_eq!(response(200, ResponseFormat::Json, ID).validate_completion(&pending), Ok(()));
    assert_eq!(ToPage::NetworkError { id: ID, serial: ID }.validate_completion(&pending), Ok(()));
    for invalid in [
        response(200, ResponseFormat::Text, ID),
        response(200, ResponseFormat::Png, ID),
        response(404, ResponseFormat::Json, ID),
        response(200, ResponseFormat::Json, NonZeroU64::MAX),
        ToPage::NetworkError { id: ID, serial: NonZeroU64::MAX },
    ] {
        assert_eq!(invalid.validate_completion(&pending), Err(Error::UnexpectedReply));
    }
}

#[test]
fn json_response_keeps_the_mime_and_checks_utf8_only_for_fetch() {
    let json = ToPage::Response { id: ID, serial: ID, status: 200, format: ResponseFormat::Json, bytes: 2 };
    assert_eq!(ToPage::decode(&json.encode().unwrap()), Ok(json.clone()));
    assert_eq!(json.json_text(b"{}"), Ok("{}"));
    assert_eq!(json.json_text(b"["), Err(Error::Truncated));
    assert_eq!(json.json_text(b"\xff\xff"), Err(Error::InvalidUtf8));
    assert_eq!(json.response_text(b"{}"), Err(Error::UnexpectedReply));
    let request = |kind| FromPage::Request { id: ID, serial: ID, kind, reference: "/item".into() };
    assert_eq!(json.validate_completion(&request(RequestKind::Fetch)), Ok(()));
    for kind in [RequestKind::Script, RequestKind::Style] {
        assert_eq!(json.validate_completion(&request(kind)), Err(Error::UnexpectedReply));
    }
}

#[test]
fn png_response_carries_exact_opaque_bytes_only_for_fetch() {
    let png = ToPage::Response { id: ID, serial: ID, status: 200, format: ResponseFormat::Png, bytes: 2 };
    let packet = png.encode().unwrap();
    assert_eq!(ToPage::decode(&packet), Ok(png.clone()));
    assert_eq!(png.png_bytes(b"\0\xff"), Ok(&b"\0\xff"[..]));
    assert_eq!(png.png_bytes(b"a"), Err(Error::Truncated));
    assert_eq!(png.png_bytes(b"abc"), Err(Error::TrailingData));
    assert_eq!(png.response_text(b"ok"), Err(Error::UnexpectedReply));
    assert_eq!(png.wasm_bytes(b"ok"), Err(Error::UnexpectedReply));
    let request = |kind| FromPage::Request { id: ID, serial: ID, kind, reference: "/tile".into() };
    assert_eq!(png.validate_completion(&request(RequestKind::Fetch)), Ok(()));
    for kind in [RequestKind::Script, RequestKind::Style] {
        assert_eq!(png.validate_completion(&request(kind)), Err(Error::UnexpectedReply));
    }
    let text = ToPage::Response { id: ID, serial: ID, status: 200, format: ResponseFormat::Text, bytes: 2 };
    assert_eq!(text.png_bytes(b"hi"), Err(Error::UnexpectedReply));
}

#[test]
fn wasm_response_validates_status_size_and_format_without_decoding_text() {
    let response = |format, status, bytes| ToPage::Response { id: ID, serial: ID, status, format, bytes };
    let wasm = response(ResponseFormat::Wasm, 200, 2);
    assert_eq!(wasm.wasm_bytes(b"\0\xff"), Ok(&b"\0\xff"[..]));
    assert_eq!(wasm.wasm_bytes(b"a"), Err(Error::Truncated));
    assert_eq!(wasm.wasm_bytes(b"abc"), Err(Error::TrailingData));
    assert_eq!(wasm.response_text(b"ok"), Err(Error::UnexpectedReply));
    assert_eq!(response(ResponseFormat::Text, 200, 2).wasm_bytes(b"ok"), Err(Error::UnexpectedReply));
    assert_eq!(response(ResponseFormat::Wasm, 199, 0).wasm_bytes(b""), Err(Error::InvalidStatus));
    let oversized = response(ResponseFormat::Wasm, 200, MAX_RESOURCE as u32 + 1);
    assert_eq!(oversized.wasm_bytes(b""), Err(Error::AttachmentTooLarge));
    assert_eq!(ToPage::NetworkError { id: ID, serial: ID }.wasm_bytes(b""), Err(Error::UnexpectedReply));
}

#[test]
fn response_validates_status_and_exact_sealed_utf8_bytes() {
    let response = |status, bytes| ToPage::Response { id: ID, serial: ID, status, format: ResponseFormat::Text, bytes };
    let max = MAX_RESOURCE as u32;
    let full = "a".repeat(MAX_RESOURCE);
    assert_eq!(response(599, max).response_text(full.as_bytes()).unwrap().len(), MAX_RESOURCE);
    assert_eq!(response(200, 0).attachment_len(), Ok(Some(0)));
    assert_eq!(response(200, 0).response_text(b""), Ok(""));
    assert_eq!(response(404, 3).response_text("é\0".as_bytes()), Ok("é\0"));
    assert_eq!(response(200, 2).response_text(b"\xc0\x80"), Err(Error::InvalidUtf8));
    assert_eq!(response(200, 2).response_text(b"a"), Err(Error::Truncated));
    assert_eq!(response(200, 2).response_text(b"abc"), Err(Error::TrailingData));
    let mut packet = response(200, 0).encode().unwrap();
    for status in [0_u16, 199, 200, 599, 600, u16::MAX] {
        for bytes in [0_u32, max, max + 1, u32::MAX] {
            packet[21..23].copy_from_slice(&status.to_le_bytes());
            packet[23..27].copy_from_slice(&bytes.to_le_bytes());
            let message = response(status, bytes);
            let expected = match (status, bytes) {
                (200 | 599, n) if n <= max => Ok(()),
                (200 | 599, _) => Err(Error::AttachmentTooLarge),
                _ => Err(Error::InvalidStatus),
            };
            assert_eq!(FromPage::Completed { id: ID }.validate_reply(&message), expected);
            assert_eq!(message.encode(), expected.map(|_| packet.clone()));
            assert_eq!(ToPage::decode(&packet), expected.map(|_| message));
        }
    }
}

#[test]
fn counters_require_a_document_and_representable_counts() {
    let id = ID;
    let request = ToPage::Counters { id };
    let mut packet = FromPage::Counters { id, nodes: 1, listeners: 0 }.encode().unwrap();
    for nodes in [0, 1, MAX_NODES as u32, MAX_NODES as u32 + 1, u32::MAX] {
        for listeners in [0, 1, MAX_LISTENERS, MAX_LISTENERS + 1, u32::MAX] {
            let reply = FromPage::Counters { id, nodes, listeners };
            packet[13..17].copy_from_slice(&nodes.to_le_bytes());
            packet[17..21].copy_from_slice(&listeners.to_le_bytes());
            let expected = if nodes == 0 || nodes > MAX_NODES as u32 || i32::try_from(listeners).is_err() {
                Err(Error::InvalidCounters)
            } else { Ok(()) };
            assert_eq!(reply.validate_reply(&request), expected);
            assert_eq!(reply.encode(), expected.map(|_| packet.clone()));
            assert_eq!(FromPage::decode(&packet), expected.map(|_| reply));
        }
    }
}

#[test]
fn fragment_queries_require_valid_dimensions_pixels_and_element_numbers() {
    let id = ID;
    let hit = |x, y| ToPage::HitTest { id, width: 800, height: 600, x, y };
    let rects = |node| ToPage::ClientRects { id, width: 800, height: 600, node };
    let last = MAX_NODES as u32 - 1;
    let found = |number| FromPage::HitTest { id, node: NonZeroU32::new(number) };
    assert_eq!(found(last).validate_reply(&hit(799, 599)), Ok(()));
    assert_eq!(FromPage::ClientRects { id, bytes: 7 }.validate_reply(&rects(last)), Ok(()));
    for (x, y) in [(800, 0), (0, 600), (u32::MAX, u32::MAX)] {
        let mut packet = hit(0, 0).encode().unwrap();
        packet[21..25].copy_from_slice(&x.to_le_bytes());
        packet[25..].copy_from_slice(&y.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidPixel));
        assert_eq!(hit(x, y).encode(), Err(Error::InvalidPixel));
        assert_eq!(found(1).validate_reply(&hit(x, y)), Err(Error::InvalidPixel));
    }
    for number in [0, last + 1, u32::MAX] {
        let mut packet = rects(1).encode().unwrap();
        packet[21..].copy_from_slice(&number.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidNode));
        assert_eq!(rects(number).encode(), Err(Error::InvalidNode));
        if number != 0 {
            let mut reply = found(1).encode().unwrap();
            reply[13..].copy_from_slice(&number.to_le_bytes());
            assert_eq!(FromPage::decode(&reply), Err(Error::InvalidNode));
            assert_eq!(found(number).validate_reply(&hit(0, 0)), Err(Error::InvalidNode));
        }
    }
    for request in [hit(0, 0), rects(1)] {
        let mut packet = request.encode().unwrap();
        for width in [0, u32::MAX] {
            packet[13..17].copy_from_slice(&width.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
        }
    }
}

#[test]
fn client_rects_preserve_layout_order_empty_fragments_and_signed_coordinates() {
    let empty = b"VR\x01\0\0\0\0";
    assert_eq!(decode_rects(empty).unwrap(), []);
    assert_eq!(encode_rects(&[]).unwrap(), empty);
    assert_eq!(decode_boxes(empty), Err(Error::InvalidHeader));
    assert_eq!(decode_rects(&encode_boxes(&[]).unwrap()), Err(Error::InvalidHeader));
    let rects = [
        Rect { x: 9.25, y: -0.0, width: 0.0, height: 0.0 },
        Rect { x: -2.0, y: 1.25, width: 3.5, height: 4.0 },
    ];
    let mut bytes = b"VR\x01\x02\0\0\0".to_vec();
    for value in [9.25_f64, -0.0, 0.0, 0.0, -2.0, 1.25, 3.5, 4.0] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    assert_eq!(encode_rects(&rects).unwrap(), bytes);
    let decoded = decode_rects(&bytes).unwrap();
    assert_eq!(decoded, rects);
    assert!(decoded[0].y.is_sign_negative());
    for end in 0..bytes.len() {
        assert!(decode_rects(&bytes[..end]).is_err());
    }
    for count in [0_u32, 1, 3, u32::MAX] {
        bytes[3..7].copy_from_slice(&count.to_le_bytes());
        assert_eq!(decode_rects(&bytes), Err(Error::InvalidBoxes));
    }
    bytes[3..7].copy_from_slice(&2_u32.to_le_bytes());
    bytes.push(0);
    assert_eq!(decode_rects(&bytes), Err(Error::InvalidBoxes));
}

#[test]
fn client_rects_check_geometry_and_bound_allocations() {
    let id = ID;
    let limit = MAX_BOX_COORDINATE;
    let rect = Rect { x: -limit, y: limit, width: limit, height: limit };
    let mut all = vec![rect; MAX_RECTS];
    let mut bytes = encode_rects(&all).unwrap();
    assert_eq!(bytes.len(), MAX_RECT_BYTES);
    assert_eq!(decode_rects(&bytes).unwrap(), all);
    bytes.push(0);
    assert_eq!(decode_rects(&bytes), Err(Error::AttachmentTooLarge));
    all.push(rect);
    assert_eq!(encode_rects(&all), Err(Error::AttachmentTooLarge));
    let max = MAX_RECT_BYTES as u32;
    let reply = |bytes| FromPage::ClientRects { id, bytes };
    assert_eq!(reply(max).attachment_len(), Ok(Some(MAX_RECT_BYTES)));
    for (len, error) in [(6, Error::Truncated), (8, Error::InvalidBoxes), (max - 1, Error::InvalidBoxes),
                         (max + 1, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge)] {
        let mut packet = reply(7).encode().unwrap();
        packet[13..].copy_from_slice(&len.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(error));
        assert_eq!(reply(len).encode(), Err(error));
    }
    for index in 0..4 {
        let lower = if index < 2 { -limit } else { 0.0 };
        for value in [lower - 0.5, limit + 0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = rect;
            *[&mut bad.x, &mut bad.y, &mut bad.width, &mut bad.height][index] = value;
            assert_eq!(encode_rects(&[rect, bad]), Err(Error::InvalidBoxes));
            let mut packet = encode_rects(&[rect, rect]).unwrap();
            let start = 39 + index * 8;
            packet[start..start + 8].copy_from_slice(&value.to_le_bytes());
            assert_eq!(decode_rects(&packet), Err(Error::InvalidBoxes));
        }
    }
}

#[test]
fn checking_a_request_requires_its_own_serial_and_never_completes_it() {
    let id = ID;
    let serial = NonZeroU64::MAX;
    let check = ToPage::CheckRequest { id, serial };
    let pending = FromPage::Request { kind: RequestKind::Fetch, id, serial, reference: "/data".into() };
    assert_eq!(check.validate_completion(&pending), Err(Error::UnexpectedReply));
    let mut packet = check.encode().unwrap();
    packet[13..21].fill(0);
    assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
    for state in [RequestState::Live, RequestState::Aborted] {
        let reply = FromPage::RequestState { id, serial, state };
        assert_eq!(reply.validate_reply(&check), Ok(()));
        let other = ToPage::CheckRequest { id, serial: ID };
        assert_eq!(reply.validate_reply(&other), Err(Error::UnexpectedReply));
        assert_eq!(reply.validate_reply(&ToPage::NetworkError { id, serial }), Err(Error::UnexpectedReply));
    }
    let mut packet = FromPage::RequestState { id, serial, state: RequestState::Live }.encode().unwrap();
    for code in 0..=u8::MAX {
        if !matches!(code, 1 | 2) {
            packet[21] = code;
            assert_eq!(FromPage::decode(&packet), Err(Error::UnknownRequestState(code)));
        }
    }
    packet[21] = 2;
    packet[13..21].fill(0);
    assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
}

fn metrics([client_width, client_height, content_width, content_height, x, y]: [u32; 6]) -> ViewportMetrics {
    ViewportMetrics { client_width, client_height, content_width, content_height, x, y }
}

#[test]
fn viewport_accepts_classic_scrollbars_including_retained_and_empty_clients() {
    let id = ID;
    let max = MAX_SCROLL_EXTENT;
    for (width, height, values) in [
        (100, 80, [100, 80, 100, 80, 0, 0]),
        (100, 80, [85, 80, 85, 80, 0, 0]),
        (100, 80, [85, 80, 85, 120, 0, 40]),
        (100, 80, [100, 65, 120, 65, 20, 0]),
        (100, 80, [85, 65, 100, 120, 9, 55]),
        (10, 4, [0, 0, 100, 100, 100, 100]),
        (10, 10, [0, 0, 0, 0, 0, 0]),
        (10, 50, [0, 35, 0, 35, 0, 0]),
        (15, 15, [0, 0, 100, 100, 0, 0]),
        (15, 15, [0, 15, 0, 15, 0, 0]),
        (16, 16, [1, 1, max, max, max - 1, max - 1]),
        (1024, 2048, [1024, 2048, 1024, 2048, 0, 0]),
    ] {
        let metrics = metrics(values);
        let reply = FromPage::Viewport { id, metrics };
        for request in [
            ToPage::Viewport { id, width, height },
            ToPage::Reveal { id, width, height, node: MAX_NODES as u32 - 1 },
            ToPage::Scroll { id, width, height, x: metrics.x, y: metrics.y },
        ] {
            assert_eq!(reply.validate_reply(&request), Ok(()), "{request:?} {metrics:?}");
        }
    }
}

#[test]
fn absolute_scroll_correlates_clamped_offsets_to_the_request() {
    let id = ID;
    let request = ToPage::Scroll { id, width: 100, height: 80, x: 12, y: MAX_SCROLL_EXTENT };
    for (x, y, expected) in [(12, 55, Ok(())), (11, 55, Err(Error::UnexpectedReply)),
                              (12, 54, Err(Error::UnexpectedReply))] {
        let reply = FromPage::Viewport { id, metrics: metrics([85, 65, 100, 120, x, y]) };
        assert_eq!(reply.validate_reply(&request), expected, "{request:?} {reply:?}");
    }
    let reply = FromPage::Viewport { id, metrics: metrics([85, 65, 100, 120, 15, 7]) };
    let request = ToPage::Scroll { id, width: 100, height: 80, x: MAX_SCROLL_EXTENT, y: 7 };
    assert_eq!(reply.validate_reply(&request), Ok(()));
}

#[test]
fn viewport_rejects_inconsistent_bars_and_unreserved_overflow() {
    let id = ID;
    for (width, height, values) in [
        (100, 80, [101, 80, 101, 80, 0, 0]),
        (100, 80, [100, 81, 100, 81, 0, 0]),
        (100, 80, [84, 80, 84, 80, 0, 0]),
        (100, 80, [100, 66, 100, 66, 0, 0]),
        (100, 80, [100, 80, 100, 81, 0, 0]),
        (100, 80, [100, 80, 101, 80, 0, 0]),
        (100, 80, [85, 80, 86, 120, 0, 0]),
        (100, 80, [100, 65, 120, 66, 0, 0]),
        (10, 50, [0, 50, 0, 50, 0, 0]),
        (50, 10, [50, 0, 50, 0, 0, 0]),
    ] {
        let request = ToPage::Viewport { id, width, height };
        let reply = FromPage::Viewport { id, metrics: metrics(values) };
        assert_eq!(reply.validate_reply(&request), Err(Error::UnexpectedReply), "{request:?} {reply:?}");
    }
}

#[test]
fn viewport_fields_are_checked_on_the_wire_and_locally() {
    let id = ID;
    let reply = |values| FromPage::Viewport { id, metrics: metrics(values) };
    let good = [85, 65, 100, 120, 15, 55];
    for (index, value) in [(0, 101), (1, 121), (2, MAX_SCROLL_EXTENT + 1), (3, u32::MAX),
                           (4, 16), (5, 56), (4, u32::MAX), (5, u32::MAX)] {
        let mut packet = reply(good).encode().unwrap();
        let start = 13 + index * 4;
        packet[start..start + 4].copy_from_slice(&value.to_le_bytes());
        let mut bad = good;
        bad[index] = value;
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidViewport), "{bad:?}");
        assert_eq!(reply(bad).encode(), Err(Error::InvalidViewport), "{bad:?}");
    }
    for request in [
        ToPage::Viewport { id, width: 100, height: 80 },
        ToPage::Scroll { id, width: 100, height: 80, x: 0, y: 0 },
        ToPage::Reveal { id, width: 100, height: 80, node: 1 },
    ] {
        for size in [0_u32, u32::MAX] {
            let mut packet = request.encode().unwrap();
            packet[13..17].copy_from_slice(&size.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions), "{request:?} width {size}");
        }
    }
    for node in [0, MAX_NODES as u32, u32::MAX] {
        let reveal = |node| ToPage::Reveal { id, width: 100, height: 80, node };
        let mut packet = reveal(1).encode().unwrap();
        packet[21..].copy_from_slice(&node.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidNode), "node {node}");
        assert_eq!(reveal(node).encode(), Err(Error::InvalidNode), "node {node}");
    }
    let scroll = |x, y| ToPage::Scroll { id, width: 100, height: 80, x, y };
    for (x, y) in [(MAX_SCROLL_EXTENT + 1, 0), (0, u32::MAX)] {
        let mut packet = scroll(0, 0).encode().unwrap();
        packet[21..25].copy_from_slice(&x.to_le_bytes());
        packet[25..].copy_from_slice(&y.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidViewport), "{x},{y}");
        assert_eq!(scroll(x, y).encode(), Err(Error::InvalidViewport), "{x},{y}");
    }
}

#[test]
fn heap_usage_preserves_valid_counts_and_rejects_invalid_reports() {
    let id = ID;
    let request = ToPage::HeapUsage { id };
    let report = |used, allocated| FromPage::HeapUsage { id, used, allocated };
    let max = 512 << 20;
    for (used, allocated) in [(0, 0), (0, 1), (1, 1), (32 << 20, max), (max, max)] {
        let reply = report(used, allocated);
        let packet = reply.encode().unwrap();
        assert_eq!(FromPage::decode(&packet), Ok(reply.clone()), "{reply:?}");
        assert_eq!(reply.validate_reply(&request), Ok(()), "{reply:?}");
    }
    for (used, allocated) in [(1, 0), (max, max - 1), (0, max + 1), (u32::MAX, 1), (u32::MAX, u32::MAX)] {
        let reply = report(used, allocated);
        let mut packet = report(0, 0).encode().unwrap();
        packet[13..17].copy_from_slice(&used.to_le_bytes());
        packet[17..21].copy_from_slice(&allocated.to_le_bytes());
        assert_eq!(reply.encode(), Err(Error::InvalidHeapUsage), "{reply:?}");
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidHeapUsage), "{reply:?}");
        assert_eq!(reply.validate_reply(&request), Err(Error::InvalidHeapUsage), "{reply:?}");
    }
}

#[test]
fn capture_matches_the_document_frame_at_the_original_viewport() {
    let id = ID;
    let capture = ToPage::Capture { id, width: 800, height: 600, content_width: 785, content_height: 1200 };
    let frame = FromPage::Frame { id, width: 785, height: 1200 };
    assert_eq!(frame.validate_reply(&capture), Ok(()));
    assert_eq!(frame.attachment_len(), Ok(Some(3_768_000)));
    let render = ToPage::Render { id, width: 800, height: 600 };
    assert_eq!(frame.validate_reply(&render), Err(Error::UnexpectedReply));
    for bad in [
        FromPage::Frame { id, width: 800, height: 600 },
        FromPage::Frame { id, width: 1200, height: 785 },
        FromPage::Frame { id, width: 786, height: 1200 },
        FromPage::Frame { id, width: 785, height: 1199 },
        FromPage::Frame { id: NonZeroU64::MAX, width: 785, height: 1200 },
    ] {
        assert_eq!(bad.validate_reply(&capture), Err(Error::UnexpectedReply), "{bad:?}");
    }
}

#[test]
fn capture_bounds_both_dimension_pairs_independently() {
    let id = ID;
    let max = MAX_PIXELS as u32;
    let capture = |[width, height, content_width, content_height]: [u32; 4]| {
        ToPage::Capture { id, width, height, content_width, content_height }
    };
    for good in [[1, 1, 1, 1], [1, 1, max, 1], [1024, 2048, 1024, 2048], [800, 600, 1000, 585]] {
        let request = capture(good);
        let packet = request.encode().unwrap();
        assert_eq!(ToPage::decode(&packet), Ok(request.clone()), "{good:?}");
        let reply = FromPage::Frame { id, width: good[2], height: good[3] };
        assert_eq!(reply.validate_reply(&request), Ok(()), "{good:?}");
        assert_eq!(reply.attachment_len(), Ok(Some((good[2] * good[3] * 4) as usize)), "{good:?}");
    }
    for (w, h) in [(0, 1), (1, 0), (max + 1, 1), (1, max + 1), (65536, 65536), (u32::MAX, u32::MAX)] {
        for fields in [[w, h, 1, 1], [1, 1, w, h]] {
            let request = capture(fields);
            let mut packet = capture([1; 4]).encode().unwrap();
            for (field, value) in packet[13..].chunks_exact_mut(4).zip(fields) {
                field.copy_from_slice(&value.to_le_bytes());
            }
            let reply = FromPage::Frame { id, width: 1, height: 1 };
            assert_eq!(request.encode(), Err(Error::InvalidDimensions), "{fields:?}");
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions), "{fields:?}");
            assert_eq!(reply.validate_reply(&request), Err(Error::InvalidDimensions), "{fields:?}");
        }
    }
}

#[test]
fn identity_limits_are_utf8_bytes_and_order_is_preserved() {
    let agent = "é".repeat(2048);
    let platform = "é".repeat(128);
    let languages = vec!["é".repeat(64); 32];
    let max = Identity::new(agent.clone(), platform.clone(), languages.clone()).unwrap();
    assert_eq!(max.user_agent(), agent);
    assert_eq!(max.platform(), platform);
    assert_eq!(max.languages(), languages);
    let request = ToPage::SetIdentity { id: ID, identity: max };
    let mut bytes = request.encode().unwrap();
    assert_eq!(bytes.len(), MAX_PACKET);
    assert_eq!(MAX_PACKET, 8530);
    assert_eq!(MAX_RESOURCE_PACKET, 4119);
    assert_eq!(ToPage::decode(&bytes), Ok(request));
    bytes.push(0);
    assert_eq!(ToPage::decode(&bytes), Err(Error::PacketTooLarge));

    let limit = Err(IdentityError::Limit);
    assert_eq!(Identity::new(agent + "x", "B".into(), vec!["en".into()]), limit);
    assert_eq!(Identity::new("A".into(), platform + "x", vec!["en".into()]), limit);
    assert_eq!(Identity::new("A".into(), "B".into(), vec!["é".repeat(64) + "x"]), limit);
    assert_eq!(Identity::new("A".into(), "B".into(), vec!["en".into(); 33]), limit);
    assert_eq!(Identity::new("A".into(), "B".into(), vec![]), Err(IdentityError::MissingLanguage));
    for value in ["", "\0", "a\r\n", "\u{0085}"] {
        let invalid = Err(IdentityError::InvalidValue);
        assert_eq!(Identity::new(value.into(), "B".into(), vec!["en".into()]), invalid, "agent {value:?}");
        assert_eq!(Identity::new("A".into(), value.into(), vec!["en".into()]), invalid, "platform {value:?}");
        assert_eq!(Identity::new("A".into(), "B".into(), vec!["en".into(), value.into()]), invalid, "language {value:?}");
    }
}

#[test]
fn identity_decoder_rejects_invalid_fields_before_use() {
    let request = ToPage::SetIdentity { id: ID, identity: identity() };
    let bytes = request.encode().unwrap();
    for (offset, size, limit) in [(13, 1, 4096u16), (16, 1, 256), (20, 2, 128), (24, 2, 128)] {
        let mut packet = bytes.clone();
        let start = offset + 2;
        packet[start] = 255;
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidUtf8), "field {offset}");
        packet[start..start + size].fill(0);
        let invalid = Err(Error::InvalidIdentity(IdentityError::InvalidValue));
        assert_eq!(ToPage::decode(&packet), invalid, "control at {offset}");
        packet.drain(start..start + size);
        packet[offset..start].fill(0);
        assert_eq!(ToPage::decode(&packet), invalid, "empty field {offset}");
        packet[offset..start].copy_from_slice(&(limit + 1).to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidIdentity(IdentityError::Limit)), "length {offset}");
    }
    for (count, reason) in [(0, IdentityError::MissingLanguage), (33, IdentityError::Limit), (255, IdentityError::Limit)] {
        let mut packet = bytes[..20].to_vec();
        packet[19] = count;
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidIdentity(reason)), "count {count}");
    }
}

#[test]
fn cookie_exchanges_match_one_parent_serial_and_operation() {
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = serial.checked_add(1).unwrap();
    let parent = commit("/", 1);
    let read = FromPage::ReadCookie { id, serial };
    let write = FromPage::WriteCookie { id, serial, bytes: 0 };
    let value = ToPage::CookieValue { id, serial, bytes: 0 };
    let ack = ToPage::CookieWritten { id, serial };
    let parser = fetch(serial, "/main.js");
    let fetched = ToPage::Fetched { id, serial, path: "/main.js".into(), bytes: 0 };
    let wrong = Err(Error::UnexpectedReply);
    assert_eq!(value.validate_cookie_reply(&read), Ok(()));
    assert_eq!(ack.validate_cookie_reply(&write), Ok(()));
    assert_eq!(value.validate_cookie_reply(&write), wrong);
    assert_eq!(ack.validate_cookie_reply(&read), wrong);
    assert_eq!(read.cookie_text(b""), Err(Error::UnexpectedReply));
    assert_eq!(parser.validate_fetch(&parent, serial), Ok(()));
    assert_eq!(parser.validate_cookie(&parent, serial), wrong);
    assert_eq!(fetched.validate_cookie_reply(&read), wrong);
    let stale = ToPage::Commit { id: NonZeroU64::MAX, path: "/".into(), bytes: 1 };
    for callback in [&read, &write] {
        assert_eq!(callback.validate_cookie(&parent, serial), Ok(()), "{callback:?}");
        assert_eq!(callback.validate_cookie(&parent, next), wrong, "repeated {callback:?}");
        assert_eq!(callback.validate_cookie(&stale, serial), wrong, "wrong parent {callback:?}");
        assert_eq!(callback.validate_fetch(&parent, serial), wrong, "{callback:?}");
        assert_eq!(callback.validate_cookie(&fetched, serial), wrong, "{callback:?}");
    }
    let denied = ToPage::CookieFailed { id, serial, reason: CookieFailure::Denied };
    let limit = ToPage::CookieFailed { id, serial, reason: CookieFailure::Limit };
    for failure in [&denied, &limit] {
        assert_eq!(failure.validate_cookie_reply(&read), Ok(()), "{failure:?}");
        assert_eq!(failure.validate_cookie_reply(&write), Ok(()), "{failure:?}");
        assert_eq!(failure.cookie_text(b""), Err(Error::UnexpectedReply), "{failure:?}");
    }
    assert_eq!(ack.cookie_text(b""), Err(Error::UnexpectedReply));
    for response in [&value, &ack, &denied, &limit] {
        assert_eq!(response.validate_cookie_reply(&parser), wrong, "{response:?}");
        assert_eq!(response.validate_fetch_reply(&parser), wrong, "{response:?}");
        for repeated in [
            FromPage::ReadCookie { id, serial: next },
            FromPage::WriteCookie { id, serial: next, bytes: 0 },
            FromPage::ReadCookie { id: NonZeroU64::MAX, serial },
            FromPage::WriteCookie { id: NonZeroU64::MAX, serial, bytes: 0 },
        ] {
            assert_eq!(response.validate_cookie_reply(&repeated), wrong, "{response:?} {repeated:?}");
        }
        assert_eq!(read.validate_cookie(response, serial), wrong, "{response:?}");
        let mut packet = response.encode().unwrap();
        packet[13..17].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial), "{response:?}");
    }
    for callback in [read, write] {
        let mut packet = callback.encode().unwrap();
        packet[13..17].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial), "{callback:?}");
    }
    let mut packet = denied.encode().unwrap();
    for code in [0, 3, 4, 5, 6, 255] {
        packet[17] = code;
        assert_eq!(ToPage::decode(&packet), Err(Error::UnknownFailure(code)), "{code}");
    }
}

#[test]
fn cookie_attachments_are_exact_sealed_utf8_in_both_directions() {
    let id = ID;
    let serial = NonZeroU32::MAX;
    let write = |bytes| FromPage::WriteCookie { id, serial, bytes };
    let value = |bytes| ToPage::CookieValue { id, serial, bytes };
    assert_eq!(MAX_COOKIE, 65536);
    for text in [String::new(), "é".repeat(MAX_COOKIE / 2)] {
        let len = text.len();
        let callback = write(len as u32);
        let response = value(len as u32);
        assert_eq!(callback.attachment_len(), Ok(Some(len)), "{len}");
        assert_eq!(response.attachment_len(), Ok(Some(len)), "{len}");
        assert_eq!(callback.cookie_text(text.as_bytes()), Ok(text.as_str()), "{len}");
        assert_eq!(response.cookie_text(text.as_bytes()), Ok(text.as_str()), "{len}");
        assert_eq!(FromPage::decode(&callback.encode().unwrap()), Ok(callback), "{len}");
        assert_eq!(ToPage::decode(&response.encode().unwrap()), Ok(response), "{len}");
    }
    for (body, error) in [(&b""[..], Error::Truncated), (b"ab", Error::TrailingData), (b"\xff", Error::InvalidUtf8)] {
        assert_eq!(write(1).cookie_text(body), Err(error), "{body:?}");
        assert_eq!(value(1).cookie_text(body), Err(error), "{body:?}");
    }
    for bytes in [MAX_COOKIE as u32 + 1, u32::MAX] {
        let mut request = write(0).encode().unwrap();
        let mut reply = value(0).encode().unwrap();
        request[17..].copy_from_slice(&bytes.to_le_bytes());
        reply[17..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&request), Err(Error::AttachmentTooLarge), "{bytes}");
        assert_eq!(ToPage::decode(&reply), Err(Error::AttachmentTooLarge), "{bytes}");
        assert_eq!(write(bytes).encode(), Err(Error::AttachmentTooLarge), "{bytes}");
        assert_eq!(value(bytes).encode(), Err(Error::AttachmentTooLarge), "{bytes}");
        assert_eq!(write(bytes).cookie_text(b""), Err(Error::AttachmentTooLarge), "{bytes}");
        assert_eq!(value(bytes).cookie_text(b""), Err(Error::AttachmentTooLarge), "{bytes}");
    }
}

#[test]
fn wheel_packet_has_four_signed_binary64_fields_and_no_attachment() {
    let id = NonZeroU64::new(0x0807_0605_0403_0201).unwrap();
    let input = WheelInput::new(1.25, -0.5, -3.75, 20.5).unwrap();
    let request = ToPage::Wheel { id, width: 800, height: 600, input };
    let mut packet = b"VP\x01\x01\x21\x01\x02\x03\x04\x05\x06\x07\x08".to_vec();
    packet.extend([32, 3, 0, 0, 88, 2, 0, 0]);
    packet.extend([0, 0, 0, 0, 0, 0, 244, 63, 0, 0, 0, 0, 0, 0, 224, 191]);
    packet.extend([0, 0, 0, 0, 0, 0, 14, 192, 0, 0, 0, 0, 0, 128, 52, 64]);
    assert_eq!(request.id(), id);
    assert_eq!(request.attachment_len(), Ok(None));
    assert_eq!(request.encode().unwrap(), packet);
    assert_eq!(ToPage::decode(&packet), Ok(request));
    assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
    corruptions(&packet, ToPage::decode);
}

#[test]
fn wheel_input_preserves_fractional_deltas_and_checks_every_component() {
    let limit = MAX_BOX_COORDINATE;
    let request = |input| ToPage::Wheel { id: ID, width: 1, height: 1, input };
    let new = |[x, y, dx, dy]: [f64; 4]| WheelInput::new(x, y, dx, dy);
    for values in [[-limit, limit, limit, -limit], [limit, -limit, -limit, limit],
        [-0., 0., 0., -0.], [f64::MIN_POSITIVE, -0.5, f64::from_bits(1), -0.125]] {
        let packet = request(new(values).unwrap()).encode().unwrap();
        let ToPage::Wheel { input, .. } = ToPage::decode(&packet).unwrap() else { panic!() };
        let actual = [input.x(), input.y(), input.delta_x(), input.delta_y()];
        assert_eq!(actual.map(f64::to_bits), values.map(f64::to_bits));
    }
    let good = request(new([0.; 4]).unwrap()).encode().unwrap();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, f64::MIN,
        limit.next_up(), (-limit).next_down()] {
        for index in 0..4 {
            let mut values = [0.; 4];
            values[index] = bad;
            assert_eq!(new(values), Err(Error::InvalidWheelInput));
            let mut packet = good.clone();
            let start = 21 + index * 8;
            packet[start..start + 8].copy_from_slice(&bad.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWheelInput));
        }
    }
}

#[test]
fn wheel_turn_checks_the_viewport_and_nested_cookie_correlation() {
    let id = ID;
    let input = WheelInput::new(-0.5, 3., 0., 1.5).unwrap();
    let request = |width, height| ToPage::Wheel { id, width, height, input };
    let ack = FromPage::WheelProcessed { id };
    let max = MAX_PIXELS as u32;
    let parent = request(max, 1);
    assert_eq!(ack.validate_reply(&parent), Ok(()));
    let serial = NonZeroU32::MIN;
    let read = FromPage::ReadCookie { id, serial };
    let write = FromPage::WriteCookie { id, serial, bytes: 2 };
    for callback in [&read, &write] {
        assert_eq!(callback.validate_cookie(&parent, serial), Ok(()));
        assert_eq!(callback.validate_cookie(&parent, NonZeroU32::MAX), Err(Error::UnexpectedReply));
        assert_eq!(callback.validate_reply(&parent), Err(Error::UnexpectedReply));
    }
    let wrong = FromPage::ReadCookie { id: NonZeroU64::MAX, serial };
    assert_eq!(wrong.validate_cookie(&parent, serial), Err(Error::UnexpectedReply));
    assert_eq!(ToPage::CookieValue { id, serial, bytes: 0 }.validate_cookie_reply(&read), Ok(()));
    assert_eq!(ToPage::CookieWritten { id, serial }.validate_cookie_reply(&write), Ok(()));
    for (width, height) in [(0,1), (1,0), (max + 1,1), (1,max + 1), (65536,65536), (u32::MAX,u32::MAX)] {
        let invalid = request(width, height);
        assert_eq!(invalid.encode(), Err(Error::InvalidDimensions));
        assert_eq!(ack.validate_reply(&invalid), Err(Error::InvalidDimensions));
        assert_eq!(read.validate_cookie(&invalid, serial), Err(Error::InvalidDimensions));
        let mut packet = parent.encode().unwrap();
        packet[13..17].copy_from_slice(&width.to_le_bytes());
        packet[17..21].copy_from_slice(&height.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidDimensions));
    }
}

#[test]
fn address_preserves_browser_serialization_independently_of_commit_path() {
    for url in [
        "about:blank", "https://example.org/?q=a%23b", "https://example.org/path?#",
        "https://example.org:8443/a%2Fb?q=%09#é#two", "data:text/html,%3Cp%3Ehi%3C/p%3E#top",
    ] {
        let request = ToPage::SetAddress { id: ID, bytes: url.len() as u32 };
        let decoded = ToPage::decode(&request.encode().unwrap()).unwrap();
        assert_eq!(decoded.address_text(url.as_bytes()), Ok(url));
        assert_eq!(commit(url, 0).encode(), Err(Error::InvalidPath));
    }
    assert_eq!(MAX_ADDRESS, 4 << 20);
    let mut url = String::from("data:text/html,");
    url.push_str(&"%FF".repeat(MAX_HTML));
    url.push('#');
    url.push_str(&"é".repeat((MAX_ADDRESS - url.len()) / 2));
    assert_eq!(url.len(), MAX_ADDRESS);
    let request = ToPage::SetAddress { id: ID, bytes: url.len() as u32 };
    assert_eq!(request.attachment_len(), Ok(Some(MAX_ADDRESS)));
    let packet = request.encode().unwrap();
    assert_eq!(packet.len(), 17);
    assert_eq!(ToPage::decode(&packet).unwrap().address_text(url.as_bytes()), Ok(url.as_str()));
}

#[test]
fn address_requires_exact_nonempty_utf8_without_controls() {
    let address = |bytes| ToPage::SetAddress { id: ID, bytes };
    for (bytes, error) in [
        (0, Error::InvalidAddress), (MAX_ADDRESS as u32 + 1, Error::AttachmentTooLarge),
        (u32::MAX, Error::AttachmentTooLarge),
    ] {
        let mut packet = address(1).encode().unwrap();
        packet[13..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(error));
        assert_eq!(address(bytes).encode(), Err(error));
        assert_eq!(address(bytes).address_text(b""), Err(error));
        assert_eq!(FromPage::AddressSet { id: ID }.validate_reply(&address(bytes)), Err(error));
    }
    assert_eq!(address(2).address_text(b"x"), Err(Error::Truncated));
    assert_eq!(address(1).address_text("é".as_bytes()), Err(Error::TrailingData));
    assert_eq!(address(2).address_text(b"\xc0\x80"), Err(Error::InvalidUtf8));
    for control in ['\0', '\r', '\n', '\t', '\x1f', '\x7f', '\u{85}', '\u{9f}'] {
        let url = format!("https://example.org/?q=hi#x{control}");
        assert_eq!(address(url.len() as u32).address_text(url.as_bytes()), Err(Error::InvalidAddress));
    }
}

#[test]
fn fragment_navigation_requires_a_base_and_permits_an_empty_fragment() {
    let request = |bytes| ToPage::NavigateFragment { id: ID, bytes };
    for text in ["about:blank#", "http://127.0.0.1:8000/#a#b"] {
        let command = request(text.len() as u32);
        assert_eq!(command.address_text(text.as_bytes()), Ok(text));
        assert_eq!(FromPage::FragmentNavigated { id: ID }.validate_reply(&command), Ok(()));
    }
    for text in ["#x", "about:blank", "about:blank#\n"] {
        assert_eq!(request(text.len() as u32).address_text(text.as_bytes()), Err(Error::InvalidAddress));
    }
    assert_eq!(request(0).encode(), Err(Error::InvalidAddress));
    assert_eq!(request(MAX_ADDRESS as u32 + 1).encode(), Err(Error::AttachmentTooLarge));
    assert_eq!(request(3).address_text(b"a#"), Err(Error::Truncated));
    assert_eq!(request(2).address_text(b"a#b"), Err(Error::TrailingData));
    assert_eq!(request(3).address_text(b"a#\xff"), Err(Error::InvalidUtf8));
}

#[test]
fn other_attachment_roles_cannot_supply_the_document_address() {
    let id = ID;
    let serial = NonZeroU32::MIN;
    let body = b"about:blank#";
    let bytes = body.len() as u32;
    for request in [
        commit("/", bytes),
        ToPage::Fetched { id, serial, path: "/main.js".into(), bytes },
        ToPage::Preload { id, bytes },
        ToPage::Execute { id, bytes },
        ToPage::Evaluate { id, bytes },
        ToPage::Query { id, scope: 0, bytes },
        ToPage::CookieValue { id, serial, bytes },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Text, bytes },
        ToPage::Response { id, serial: ID, status: 200, format: ResponseFormat::Wasm, bytes },
        ToPage::SetIdentity { id, identity: identity() },
    ] {
        assert_eq!(request.address_text(body), Err(Error::UnexpectedReply), "{request:?}");
    }
    assert_eq!(ToPage::SetAddress { id, bytes }.cookie_text(body), Err(Error::UnexpectedReply));
}

fn storage_request(request: StorageRequest) -> FromPage {
    FromPage::LocalStorage { id: ID, serial: NonZeroU32::MIN, request }
}

fn storage_result(result: StorageResult) -> ToPage {
    ToPage::StorageResult { id: ID, serial: NonZeroU32::MIN, result }
}

#[test]
fn version_one_storage_packets_require_serial_direction_and_exact_fields() {
    use StorageRequest::{Clear, Get, Key, Remove, Set};
    use StorageResult::{Denied, Done, Internal, Limit, Missing, Quota, Text};
    let id = NonZeroU64::MAX;
    let serial = NonZeroU32::new(0x0403_0201).unwrap();
    for (request, payload, size) in [
        (StorageRequest::Length, &[1][..], None),
        (Key { index: 0x0807_0605 }, &[2, 5, 6, 7, 8], None),
        (Get { key_bytes: 258 }, &[3, 2, 1, 0, 0], Some(258)),
        (Set { key_bytes: 258, value_bytes: 516 }, &[4, 2, 1, 0, 0, 4, 2, 0, 0], Some(774)),
        (Remove { key_bytes: 0 }, &[5, 0, 0, 0, 0], Some(0)),
        (Clear, &[6], None),
    ] {
        let message = FromPage::LocalStorage { id, serial, request };
        let mut packet = b"VP\x01\x02\x1f\xff\xff\xff\xff\xff\xff\xff\xff\x01\x02\x03\x04".to_vec();
        packet.extend_from_slice(payload);
        for (tag, query) in [(31, message), (126, FromPage::SessionStorage { id, serial, request })] {
            let mut expected = packet.clone();
            expected[4] = tag;
            assert_eq!(query.id(), id);
            assert_eq!(query.attachment_len(), Ok(size));
            assert_eq!(query.encode().unwrap(), expected);
            assert_eq!(FromPage::decode(&expected), Ok(query));
            assert_eq!(ToPage::decode(&expected), Err(Error::WrongDirection));
            corruptions(&expected, FromPage::decode);
            expected[13..17].fill(0);
            assert_eq!(FromPage::decode(&expected), Err(Error::ZeroSerial));
        }
    }
    for (result, payload, size) in [
        (StorageResult::Length(257), &[1, 1, 1, 0, 0][..], None),
        (Text { bytes: 258 }, &[2, 2, 1, 0, 0], Some(258)),
        (Missing, &[3], None), (Done, &[4], None), (Denied, &[5], None),
        (Quota, &[6], None), (Limit, &[7], None), (Internal, &[8], None),
    ] {
        let message = ToPage::StorageResult { id, serial, result };
        let mut packet = b"VP\x01\x01\x23\xff\xff\xff\xff\xff\xff\xff\xff\x01\x02\x03\x04".to_vec();
        packet.extend_from_slice(payload);
        assert_eq!(message.id(), id);
        assert_eq!(message.attachment_len(), Ok(size));
        assert_eq!(message.encode().unwrap(), packet);
        assert_eq!(ToPage::decode(&packet), Ok(message));
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, ToPage::decode);
        packet[13..17].fill(0);
        assert_eq!(ToPage::decode(&packet), Err(Error::ZeroSerial));
    }
    let mut request = storage_request(Clear).encode().unwrap();
    let mut reply = storage_result(Done).encode().unwrap();
    for tag in 0..=u8::MAX {
        if !(1..=6).contains(&tag) {
            request[17] = tag;
            assert_eq!(FromPage::decode(&request), Err(Error::UnknownStorageRequest(tag)));
        }
        if !(1..=8).contains(&tag) {
            reply[17] = tag;
            assert_eq!(ToPage::decode(&reply), Err(Error::UnknownStorageResult(tag)));
        }
    }
}

#[test]
fn storage_results_match_only_the_pending_operation() {
    use StorageRequest::{Clear, Get, Key, Remove, Set};
    use StorageResult::{Denied, Done, Internal, Limit, Missing, Quota, Text};
    let length = StorageResult::Length(MAX_STORAGE_KEYS);
    let text = Text { bytes: 0 };
    for (operation, allowed) in [
        (StorageRequest::Length, &[length][..]),
        (Key { index: MAX_STORAGE_KEYS - 1 }, &[text, Missing]),
        (Key { index: MAX_STORAGE_KEYS }, &[Missing]),
        (Key { index: u32::MAX }, &[Missing]),
        (Get { key_bytes: 0 }, &[text, Missing]),
        (Set { key_bytes: 0, value_bytes: 0 }, &[Done, Quota]),
        (Remove { key_bytes: 0 }, &[Done]),
        (Clear, &[Done]),
    ] {
        let pending = storage_request(operation);
        for result in [length, text, Missing, Done, Denied, Quota, Limit, Internal] {
            let success = allowed.contains(&result) || matches!(result, Denied | Limit | Internal);
            let expected = if success { Ok(()) } else { Err(Error::UnexpectedReply) };
            assert_eq!(storage_result(result).validate_storage_reply(&pending), expected, "{operation:?} {result:?}");
        }
    }
}

#[test]
fn lock_exchange_checks_modes_identifiers_lengths_and_operation_specific_results() {
    use LockCommand::{Abort, Acquire, Query, Release, Retire};
    use LockMode::{Exclusive, Shared, Steal, TryExclusive, TryShared};
    use StorageResult::{Denied, Done, Internal, Length, Limit, Missing, Quota, Text};
    let serial = NonZeroU32::MIN;
    let number = NonZeroU32::MAX;
    let exchange = |command| FromPage::WebLock { id: ID, serial, command };
    let parent = ToPage::Evaluate { id: ID, bytes: 0 };
    let text = Text { bytes: 8 };
    let acquire = |mode| Acquire { number, mode, name_bytes: 12, client_bytes: 4 };
    for (code, command, size, answers) in [
        (1, acquire(Exclusive), Some(16), &[Done][..]),
        (2, acquire(Shared), Some(16), &[Done]),
        (3, acquire(TryExclusive), Some(16), &[Missing, Done]),
        (4, acquire(TryShared), Some(16), &[Missing, Done]),
        (5, acquire(Steal), Some(16), &[Done]),
        (6, Abort(number), None, &[Missing, Done]),
        (7, Release(number), None, &[Done]),
        (8, Retire { client_bytes: 4 }, Some(4), &[Done]),
        (9, Query, None, &[text]),
    ] {
        let request = exchange(command);
        let mut bytes = request.encode().unwrap();
        assert_eq!((bytes[4], bytes[17]), (119, code));
        assert_eq!(request.attachment_len(), Ok(size));
        assert_eq!(request.validate_storage(&parent, serial), Ok(()));
        assert_eq!(request.validate_storage(&parent, number), Err(Error::UnexpectedReply));
        assert_eq!(request.validate_storage(&ToPage::Stop { id: ID }, serial), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::decode(&bytes), Ok(request.clone()));
        assert_eq!(ToPage::decode(&bytes), Err(Error::WrongDirection));
        corruptions(&bytes, FromPage::decode);
        for result in [Done, Missing, text, Length(1), Denied, Quota, Internal, Limit] {
            let permitted = answers.contains(&result) || matches!(result, Denied | Internal | Limit);
            assert_eq!(storage_result(result).validate_storage_reply(&request).is_ok(), permitted);
        }
        bytes[17] = 0;
        assert_eq!(FromPage::decode(&bytes), Err(Error::UnknownStorageRequest(0)));
        if code <= 7 {
            bytes[17] = code;
            bytes[18..22].fill(0);
            assert_eq!(FromPage::decode(&bytes), Err(Error::ZeroSerial));
        }
    }
    for (name_bytes, client_bytes) in [(1, 3), (4098, 0), (0, 258), (u32::MAX, 2)] {
        assert!(exchange(Acquire { number, mode: Shared, name_bytes, client_bytes }).encode().is_err());
    }
    for (tag, notice) in [(120, LockNotice::Grant(number)), (121, LockNotice::Stolen(number))] {
        let event = ToPage::WebLock { id: ID, notice };
        let mut bytes = event.encode().unwrap();
        assert_eq!(bytes[4], tag);
        assert_eq!(ToPage::decode(&bytes), Ok(event.clone()));
        corruptions(&bytes, ToPage::decode);
        assert_eq!(FromPage::decode(&bytes), Err(Error::WrongDirection));
        assert_eq!(exchange(Query).validate_storage(&event, serial), Ok(()));
        bytes[13..].fill(0);
        assert_eq!(ToPage::decode(&bytes), Err(Error::ZeroSerial));
    }
}

#[test]
fn extension_storage_limits_messages_and_replies_to_settings_operations() {
    use StorageResult::{Denied, Done, Internal, Length, Limit, Missing, Quota, Text};
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = NonZeroU32::MAX;
    let parent = ToPage::Evaluate { id, bytes: 0 };
    for (tag, message, replies) in [
        (82, FromPage::ReadExtensionSetting { id, serial, bytes: 258 }, [Text { bytes: 4 }, Missing]),
        (83, FromPage::WriteExtensionSettings { id, serial, bytes: 258 }, [Done, Quota]),
    ] {
        let mut packet = b"VP\x01\x02".to_vec();
        packet.push(tag);
        packet.extend_from_slice(&id.get().to_le_bytes());
        packet.extend_from_slice(&[1, 0, 0, 0, 2, 1, 0, 0]);
        assert_eq!(message.id(), id);
        assert_eq!(message.attachment_len(), Ok(Some(258)));
        assert_eq!(message.encode().unwrap(), packet);
        assert_eq!(FromPage::decode(&packet), Ok(message.clone()));
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        corruptions(&packet, FromPage::decode);
        assert_eq!(message.validate_storage(&parent, serial), Ok(()));
        assert_eq!(message.validate_storage(&parent, next), Err(Error::UnexpectedReply));
        assert_eq!(message.validate_storage(&ToPage::Stop { id }, serial), Err(Error::UnexpectedReply));
        for result in [Length(0), Text { bytes: 4 }, Missing, Done, Denied, Quota, Limit, Internal] {
            let success = replies.contains(&result) || matches!(result, Denied | Limit | Internal);
            let expected = if success { Ok(()) } else { Err(Error::UnexpectedReply) };
            assert_eq!(storage_result(result).validate_storage_reply(&message), expected, "{tag} {result:?}");
        }
        packet[17..].copy_from_slice(&(MAX_STORAGE_BYTES as u32 + 2).to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::AttachmentTooLarge));
        packet[17..].fill(0);
        packet[13..17].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
    }
}

#[test]
fn extension_actions_take_no_arguments_and_reject_settings_replies() {
    use StorageResult::{Denied, Done, Internal, Length, Limit, Missing, Quota, Text};
    let id = ID;
    let serial = NonZeroU32::MIN;
    let parent = ToPage::Execute { id, bytes: 0 };
    for (tag, message, answer) in [
        (84, FromPage::QueryActiveTab { id, serial }, Text { bytes: 4 }),
        (85, FromPage::OpenExtensionOptions { id, serial }, Done),
    ] {
        let mut packet = b"VP\x01\x02".to_vec();
        packet.push(tag);
        packet.extend_from_slice(&id.get().to_le_bytes());
        packet.extend_from_slice(&serial.get().to_le_bytes());
        assert_eq!(message.attachment_len(), Ok(None));
        assert_eq!(message.encode().unwrap(), packet);
        assert_eq!(FromPage::decode(&packet), Ok(message.clone()));
        corruptions(&packet, FromPage::decode);
        assert_eq!(message.validate_storage(&parent, serial), Ok(()));
        assert_eq!(message.validate_storage(&parent, NonZeroU32::MAX), Err(Error::UnexpectedReply));
        assert_eq!(message.validate_storage(&ToPage::Stop { id }, serial), Err(Error::UnexpectedReply));
        for result in [Length(0), Text { bytes: 4 }, Missing, Done, Denied, Quota, Limit, Internal] {
            let success = result == answer || matches!(result, Denied | Limit | Internal);
            let expected = if success { Ok(()) } else { Err(Error::UnexpectedReply) };
            assert_eq!(storage_result(result).validate_storage_reply(&message), expected, "{tag} {result:?}");
        }
        packet[13..].fill(0);
        assert_eq!(FromPage::decode(&packet), Err(Error::ZeroSerial));
    }
}

#[test]
fn storage_and_cookie_serials_do_not_authorize_other_operations() {
    let id = ID;
    let serial = NonZeroU32::MIN;
    let next = NonZeroU32::MAX;
    let request = StorageRequest::Length;
    let pending = storage_request(request);
    let reply = storage_result(StorageResult::Length(0));
    let parent = ToPage::Evaluate { id, bytes: 0 };
    let cookie = FromPage::ReadCookie { id, serial };
    let value = ToPage::CookieValue { id, serial, bytes: 0 };
    let fetch = FromPage::Fetch { id, serial, destination: Destination::Style, reference: "x".into() };
    let fetched = ToPage::Fetched { id, serial, path: "/x".into(), bytes: 0 };
    let wrong = Err(Error::UnexpectedReply);
    assert_eq!(pending.validate_storage(&parent, serial), Ok(()));
    assert_eq!(pending.validate_storage(&parent, next), wrong);
    assert_eq!(pending.validate_storage(&ToPage::Execute { id: NonZeroU64::MAX, bytes: 0 }, serial), wrong);
    assert_eq!(pending.validate_cookie(&parent, serial), wrong);
    assert_eq!(pending.validate_fetch(&commit("/", 0), serial), wrong);
    assert_eq!(cookie.validate_storage(&parent, serial), wrong);
    assert_eq!(reply.validate_cookie_reply(&cookie), wrong);
    assert_eq!(reply.validate_fetch_reply(&fetch), wrong);
    assert_eq!(reply.validate_storage_reply(&pending), Ok(()));
    let session = FromPage::SessionStorage { id, serial, request };
    assert_eq!(session.validate_storage(&parent, serial), Ok(()));
    assert_eq!(session.validate_storage(&parent, next), wrong);
    assert_eq!(reply.validate_storage_reply(&session), Ok(()));
    assert_eq!(reply.cookie_text(b""), Err(Error::UnexpectedReply));
    for other in [
        FromPage::SessionStorage { id, serial: next, request },
        FromPage::LocalStorage { id, serial: next, request },
        FromPage::LocalStorage { id: NonZeroU64::MAX, serial, request },
        cookie, fetch, FromPage::Stopped { id },
    ] {
        assert_eq!(reply.validate_storage_reply(&other), wrong, "{other:?}");
    }
    for other in [reply, value, fetched] {
        assert_eq!(pending.validate_storage(&other, serial), wrong);
        if !matches!(other, ToPage::StorageResult { .. }) {
            assert_eq!(other.validate_storage_reply(&pending), wrong);
        }
        assert_eq!(FromPage::Failed { id, reason: Failure::Internal }.validate_reply(&other), wrong);
    }
}

#[test]
fn storage_attachments_preserve_empty_strings_split_surrogates_and_exact_limits() {
    use StorageRequest::{Get, Remove, Set};
    assert_eq!(MAX_STORAGE_KEYS, 16_384);
    assert_eq!(MAX_STORAGE_BYTES, 10 << 20);
    for bytes in [0, MAX_STORAGE_BYTES as u32] {
        for request in [
            Get { key_bytes: bytes }, Remove { key_bytes: bytes },
            Set { key_bytes: bytes, value_bytes: 0 }, Set { key_bytes: 0, value_bytes: bytes },
        ] {
            let message = storage_request(request);
            assert_eq!(message.attachment_len(), Ok(Some(bytes as usize)));
            assert_eq!(FromPage::decode(&message.encode().unwrap()), Ok(message));
        }
        let result = storage_result(StorageResult::Text { bytes });
        assert_eq!(result.attachment_len(), Ok(Some(bytes as usize)));
        assert_eq!(ToPage::decode(&result.encode().unwrap()), Ok(result));
    }
    let mut units = vec![0; MAX_STORAGE_BYTES / 2];
    units[..2].copy_from_slice(&[0xd800, 0xdc00]);
    let body = Utf16::Storage.encode(&units).unwrap();
    let request = storage_request(Set { key_bytes: 2, value_bytes: MAX_STORAGE_BYTES as u32 - 2 });
    assert_eq!(request.attachment_len(), Ok(Some(body.len())));
    let (key, value) = body.split_at(2);
    assert_eq!(Utf16::Storage.decode(key).unwrap(), [0xd800]);
    assert_eq!(Utf16::Storage.decode(value).unwrap(), units[1..]);
}

#[test]
fn storage_rejects_invalid_lengths_before_accepting_an_exchange() {
    use StorageRequest::{Get, Remove, Set};
    let maximum = MAX_STORAGE_BYTES as u32;
    let large = Error::AttachmentTooLarge;
    let odd = Error::OddUtf16Length;
    let parent = commit("/", 0);
    let serial = NonZeroU32::MIN;
    let key = storage_request(StorageRequest::Key { index: 0 });
    for (bytes, error) in [(1, odd), (maximum - 1, odd), (maximum + 2, large), (u32::MAX, large)] {
        for operation in [Get { key_bytes: 0 }, Remove { key_bytes: 0 }] {
            let mut packet = storage_request(operation).encode().unwrap();
            packet[18..].copy_from_slice(&bytes.to_le_bytes());
            assert_eq!(FromPage::decode(&packet), Err(error));
        }
        assert_eq!(storage_request(Get { key_bytes: bytes }).encode(), Err(error));
        assert_eq!(storage_request(Remove { key_bytes: bytes }).encode(), Err(error));
        let text = |bytes| storage_result(StorageResult::Text { bytes });
        let mut packet = text(0).encode().unwrap();
        packet[18..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(error));
        assert_eq!(text(bytes).encode(), Err(error));
        assert_eq!(text(bytes).validate_storage_reply(&key), Err(error));
    }
    for (key_bytes, value_bytes, error) in [
        (1, 1, odd), (0, 1, odd), (1, 0, odd), (maximum, 2, large), (2, maximum, large),
        (maximum + 2, 0, large), (0, maximum + 2, large), (u32::MAX - 1, 2, large),
    ] {
        let message = storage_request(Set { key_bytes, value_bytes });
        assert_eq!(message.encode(), Err(error));
        assert_eq!(message.validate_storage(&parent, serial), Err(error));
        assert_eq!(storage_result(StorageResult::Done).validate_storage_reply(&message), Err(error));
        let mut packet = storage_request(Set { key_bytes: 0, value_bytes: 0 }).encode().unwrap();
        packet[18..22].copy_from_slice(&key_bytes.to_le_bytes());
        packet[22..].copy_from_slice(&value_bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(error));
    }
    let length = |count| storage_result(StorageResult::Length(count));
    for count in [MAX_STORAGE_KEYS + 1, u32::MAX] {
        let mut packet = length(0).encode().unwrap();
        packet[18..].copy_from_slice(&count.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Err(Error::InvalidStorageLength));
        assert_eq!(length(count).encode(), Err(Error::InvalidStorageLength));
    }
}

#[test]
fn by_value_packets_check_script_and_tree_lengths_in_both_directions() {
    let request = |bytes| ToPage::EvaluateByValue { id: ID, bytes };
    let reply = |bytes| FromPage::ByValue { id: ID, bytes };
    for size in [0, MAX_SCRIPT] {
        let message = request(size as u32);
        assert_eq!(message.attachment_len(), Ok(Some(size)));
        assert_eq!(ToPage::decode(&message.encode().unwrap()), Ok(message));
    }
    for (size, error) in [(1, Error::OddUtf16Length), (MAX_SCRIPT as u32 + 2, Error::AttachmentTooLarge)] {
        let mut packet = request(0).encode().unwrap();
        packet[13..].copy_from_slice(&size.to_le_bytes());
        assert_eq!(request(size).encode(), Err(error));
        assert_eq!(ToPage::decode(&packet), Err(error));
        assert_eq!(reply(8).validate_reply(&request(size)), Err(error));
    }
    for size in [8, MAX_VALUE_BYTES] {
        let message = reply(size as u32);
        assert_eq!(message.attachment_len(), Ok(Some(size)));
        assert_eq!(FromPage::decode(&message.encode().unwrap()), Ok(message));
    }
    for (size, error) in [
        (0, Error::InvalidValue), (7, Error::InvalidValue),
        (MAX_VALUE_BYTES as u32 + 1, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge),
    ] {
        let mut packet = reply(8).encode().unwrap();
        packet[13..].copy_from_slice(&size.to_le_bytes());
        assert_eq!(reply(size).encode(), Err(error));
        assert_eq!(FromPage::decode(&packet), Err(error));
        assert_eq!(reply(size).validate_reply(&request(0)), Err(error));
    }
}

#[test]
fn structured_values_preserve_order_raw_code_units_and_finite_numbers() {
    use InspectorValue::*;
    let tree = Object(vec![
        (vec![0xd800], String(vec![0xfeff, 0, 0xdc00])),
        (vec![], Array(vec![Null, Boolean(false), Boolean(true), Number(-1.5)])),
        (vec![0xdc00], Object(vec![])),
    ]);
    let bytes = [
        b'V', b'V', 1, 7, 3, 0, 0, 0,
        2, 0, 0, 0, 0, 0xd8, 5, 6, 0, 0, 0, 0xff, 0xfe, 0, 0, 0, 0xdc,
        0, 0, 0, 0, 6, 4, 0, 0, 0, 1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0xf8, 0xbf,
        2, 0, 0, 0, 0, 0xdc, 7, 0, 0, 0, 0,
    ];
    assert_eq!(encode_value(&tree).unwrap(), bytes);
    assert_eq!(decode_value(&bytes), Ok(tree));
    for end in 0..bytes.len() {
        assert!(decode_value(&bytes[..end]).is_err(), "prefix {end}");
    }
    let mut trailing = bytes.to_vec();
    trailing.push(0);
    assert_eq!(decode_value(&trailing), Err(Error::TrailingData));
    let mut unknown = bytes;
    unknown[2] = 2;
    assert_eq!(decode_value(&unknown), Err(Error::InvalidHeader));
    for tag in 0..=u8::MAX {
        if (1..=7).contains(&tag) { continue; }
        let mut packet = *b"VV\x01\x06\x01\0\0\0\x01";
        packet[8] = tag;
        assert_eq!(decode_value(&packet), Err(Error::InvalidValue));
    }
}

#[test]
fn structured_values_require_containers_unique_names_and_finite_numbers() {
    use InspectorValue::*;
    for scalar in [Null, Boolean(false), Boolean(true), Number(3.), String(vec![])] {
        assert_eq!(encode_value(&scalar), Err(Error::InvalidValue));
        let array = encode_value(&Array(vec![scalar])).unwrap();
        let mut scalar = array[..3].to_vec();
        scalar.extend_from_slice(&array[8..]);
        assert_eq!(decode_value(&scalar), Err(Error::InvalidValue));
    }
    for number in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        assert_eq!(encode_value(&Array(vec![Number(number)])), Err(Error::InvalidValue));
        let mut raw = b"VV\x01\x06\x01\0\0\0\x04".to_vec();
        raw.extend_from_slice(&number.to_le_bytes());
        assert_eq!(decode_value(&raw), Err(Error::InvalidValue));
    }
    let repeated = Object(vec![(vec![], Null), (vec![1], Null), (vec![], Boolean(true))]);
    assert_eq!(encode_value(&repeated), Err(Error::InvalidValue));
    let raw = b"VV\x01\x07\x02\0\0\0\0\0\0\0\x01\0\0\0\0\x03";
    assert_eq!(decode_value(raw), Err(Error::InvalidValue));
    let name: Vec<_> = "__proto__".encode_utf16().collect();
    let nested = Object(vec![(name.clone(), Object(vec![(name, String(vec![]))]))]);
    assert_eq!(decode_value(&encode_value(&nested).unwrap()), Ok(nested));
}

#[test]
fn structured_values_bound_depth_and_reserve_nodes_for_all_siblings() {
    use InspectorValue::*;
    assert_eq!(MAX_VALUE_DEPTH, 64);
    assert_eq!(MAX_VALUE_NODES, 16_384);
    let mut deep = Array(vec![]);
    for _ in 1..MAX_VALUE_DEPTH { deep = Array(vec![deep]); }
    let bytes = encode_value(&deep).unwrap();
    assert_eq!(decode_value(&bytes).unwrap(), deep);
    assert_eq!(encode_value(&Array(vec![deep])), Err(Error::InvalidValue));
    let mut extra = b"VV\x01\x06\x01\0\0\0".to_vec();
    extra.extend_from_slice(&bytes[3..]);
    assert_eq!(decode_value(&extra), Err(Error::InvalidValue));

    let many = |n| Array(vec![Array(vec![Null; n]), Null]);
    let tree = many(MAX_VALUE_NODES - 3);
    let mut bytes = encode_value(&tree).unwrap();
    assert_eq!(decode_value(&bytes), Ok(tree));
    assert_eq!(encode_value(&many(MAX_VALUE_NODES - 2)), Err(Error::InvalidValue));
    bytes[9..13].copy_from_slice(&(MAX_VALUE_NODES as u32 - 2).to_le_bytes());
    bytes.push(1);
    assert_eq!(decode_value(&bytes), Err(Error::InvalidValue));
    for tag in [6, 7] {
        let mut raw = *b"VV\x01\x06\xff\xff\xff\xff";
        raw[3] = tag;
        assert_eq!(decode_value(&raw), Err(Error::InvalidValue));
        raw[4..].copy_from_slice(&(MAX_VALUE_NODES as u32 - 1).to_le_bytes());
        assert_eq!(decode_value(&raw), Err(Error::Truncated));
    }
}

#[test]
fn structured_values_charge_names_strings_and_framing_before_copying() {
    use InspectorValue::*;
    assert_eq!(MAX_VALUE_BYTES, 1 << 20);
    for make in [
        (|n| Array(vec![String(vec![0xd800; n]), Null])) as fn(usize) -> InspectorValue,
        |n| Object(vec![(vec![0xd800; n], Array(vec![Null]))]),
    ] {
        let overhead = encode_value(&make(0)).unwrap().len();
        let count = (MAX_VALUE_BYTES - overhead) / 2;
        let tree = make(count);
        let mut bytes = encode_value(&tree).unwrap();
        assert_eq!(bytes.len(), MAX_VALUE_BYTES);
        assert_eq!(decode_value(&bytes), Ok(tree));
        assert_eq!(encode_value(&make(count + 1)), Err(Error::AttachmentTooLarge));
        bytes.push(0);
        assert_eq!(decode_value(&bytes), Err(Error::AttachmentTooLarge));
    }
    for malformed in [
        &b"VV\x01\x06\x01\0\0\0\x05\x01\0\0\0X"[..],
        b"VV\x01\x07\x01\0\0\0\x01\0\0\0X\x01",
    ] {
        assert_eq!(decode_value(malformed), Err(Error::OddUtf16Length));
    }
    assert_eq!(decode_value(b"VV\x01\x06\x01\0\0\0\x05\xff\xff\xff\xff"), Err(Error::Truncated));
    assert_eq!(decode_value(b"VV\x01\x07\x01\0\0\0\xff\xff\xff\xff\x01"), Err(Error::Truncated));
}

#[test]
fn bigint_results_round_trip_without_floating_point_conversion() {
    let id = ID;
    let huge = "9".repeat(400);
    for text in ["0", "1", "-1", "9007199254740993", "-9007199254740993", &huge] {
        let value = Primitive::BigInt { bytes: text.len() as u32 };
        assert_eq!(value.bigint_text(text.as_bytes()), Ok(text), "{text}");
        for reply in [FromPage::Evaluated { id, value }, FromPage::Thrown { id, value }] {
            assert_eq!(reply.attachment_len(), Ok(Some(text.len())), "{reply:?}");
            assert_eq!(FromPage::decode(&reply.encode().unwrap()).unwrap(), reply);
            for parent in [ToPage::Evaluate { id, bytes: 2 }, ToPage::EvaluateByValue { id, bytes: 2 }] {
                assert_eq!(reply.validate_reply(&parent), Ok(()), "{parent:?} {reply:?}");
            }
            for parent in [
                ToPage::Evaluate { id: NonZeroU64::MAX, bytes: 2 },
                ToPage::EvaluateByValue { id: NonZeroU64::MAX, bytes: 2 },
                ToPage::Execute { id, bytes: 2 }, ToPage::Title { id },
            ] {
                assert_eq!(reply.validate_reply(&parent), Err(Error::UnexpectedReply), "{parent:?} {reply:?}");
            }
        }
    }
    // An array containing the next unassigned tree tag and a decimal payload
    // is still invalid. Primitive wire tags do not extend the value tree.
    assert_eq!(decode_value(b"VV\x01\x06\x01\0\0\0\x08\x01\0\0\0\x31"), Err(Error::InvalidValue));
}

#[test]
fn bigint_spelling_and_lengths_are_canonical() {
    for bytes in [
        &b""[..], b"-", b"+1", b"-0", b"00", b"01", b"-01", b"--1", b"1-", b" 1", b"1\n", b"1\0",
        b"1.0", b"1e3", b"0x10", b"1_000", b"12n", b"\xff", "١".as_bytes(), "−1".as_bytes(),
    ] {
        let value = Primitive::BigInt { bytes: bytes.len() as u32 };
        assert_eq!(value.bigint_text(bytes), Err(Error::InvalidBigInt), "{bytes:?}");
    }
    let value = Primitive::BigInt { bytes: 2 };
    assert_eq!(value.bigint_text(b"1"), Err(Error::Truncated));
    assert_eq!(value.bigint_text(b"123"), Err(Error::TrailingData));
    for other in [Primitive::Number(1), Primitive::String { bytes: 2 }, Primitive::Undefined] {
        assert_eq!(other.bigint_text(b"12"), Err(Error::UnexpectedReply), "{other:?}");
    }
}

#[test]
fn bigint_attachment_bound_includes_the_sign_and_is_checked_before_reading() {
    let id = ID;
    assert_eq!(MAX_BIGINT_BYTES, 1 << 20);
    let full = String::from("-") + &"9".repeat(MAX_BIGINT_BYTES - 1);
    let value = Primitive::BigInt { bytes: MAX_BIGINT_BYTES as u32 };
    assert!(value.bigint_text(full.as_bytes()).is_ok());
    for reply in [FromPage::Evaluated { id, value }, FromPage::Thrown { id, value }] {
        assert_eq!(reply.attachment_len(), Ok(Some(MAX_BIGINT_BYTES)), "{reply:?}");
        assert_eq!(FromPage::decode(&reply.encode().unwrap()).unwrap(), reply);
    }
    for (bytes, error) in [
        (0, Error::InvalidBigInt),
        (MAX_BIGINT_BYTES as u32 + 1, Error::AttachmentTooLarge),
        (u32::MAX, Error::AttachmentTooLarge),
    ] {
        let value = Primitive::BigInt { bytes };
        assert_eq!(value.bigint_text(b""), Err(error), "{bytes}");
        for reply in [FromPage::Evaluated { id, value }, FromPage::Thrown { id, value }] {
            assert_eq!(reply.encode(), Err(error), "{reply:?}");
            assert_eq!(reply.validate_reply(&ToPage::Evaluate { id, bytes: 0 }), Err(error), "{reply:?}");
        }
        let value = Primitive::BigInt { bytes: 1 };
        for reply in [FromPage::Evaluated { id, value }, FromPage::Thrown { id, value }] {
            let mut packet = reply.encode().unwrap();
            packet[14..].copy_from_slice(&bytes.to_le_bytes());
            assert_eq!(FromPage::decode(&packet), Err(error), "{reply:?} length {bytes}");
        }
    }
}

#[test]
fn inspector_queries_validate_the_viewport_node_and_reply_cardinality() {
    let last = MAX_NODES as u32 - 1;
    let max = MAX_RECT_BYTES as u32;
    for (request, reply) in [
        (ToPage::ContentQuads { id: ID, width: 2, height: 2, node: last },
         FromPage::ContentQuads { id: ID, bytes: 39 }),
        (ToPage::InspectorBounds { id: ID, width: 2, height: 2, node: last },
         FromPage::InspectorBounds { id: ID, bytes: 39 }),
    ] {
        assert_eq!(reply.validate_reply(&request), Ok(()), "{request:?}");
        for (offset, value, error) in [
            (13, 0, Error::InvalidDimensions), (17, u32::MAX, Error::InvalidDimensions),
            (21, 0, Error::InvalidNode), (21, last + 1, Error::InvalidNode),
        ] {
            let mut packet = request.encode().unwrap();
            packet[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(ToPage::decode(&packet), Err(error), "{request:?} at {offset}: {value}");
        }
        for (len, error) in [(6, Error::Truncated), (8, Error::InvalidBoxes), (max + 1, Error::AttachmentTooLarge)] {
            let mut packet = reply.encode().unwrap();
            packet[13..].copy_from_slice(&len.to_le_bytes());
            assert_eq!(FromPage::decode(&packet), Err(error), "{reply:?} length {len}");
        }
    }
    for bytes in [71, max] {
        let mut packet = FromPage::InspectorBounds { id: ID, bytes: 7 }.encode().unwrap();
        packet[13..].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Err(Error::InvalidBoxes), "length {bytes}");
        let bounds = FromPage::InspectorBounds { id: ID, bytes };
        assert_eq!(bounds.encode(), Err(Error::InvalidBoxes), "length {bytes}");
        let query = ToPage::InspectorBounds { id: ID, width: 1, height: 1, node: 1 };
        assert_eq!(bounds.validate_reply(&query), Err(Error::InvalidBoxes), "length {bytes}");
        let quads = FromPage::ContentQuads { id: ID, bytes };
        assert_eq!(quads.attachment_len(), Ok(Some(bytes as usize)), "length {bytes}");
    }
}

#[test]
fn isolated_slot_range_and_exact_creation_echo_apply_in_both_directions() {
    assert_eq!(MAX_WORLDS, 32);
    let id = ID;
    let first = WorldSlot::new(1).unwrap();
    let created = FromPage::WorldCreated { id, slot: first };
    let create = ToPage::CreateWorld { id, slot: first };
    let mut reply = created.encode().unwrap();
    for number in 0..=u8::MAX {
        reply[13] = number;
        if (1..=32).contains(&number) {
            let slot = WorldSlot::new(number).unwrap();
            assert_eq!(slot.get(), number);
            let ack = FromPage::WorldCreated { id, slot };
            assert_eq!(FromPage::decode(&reply).as_ref(), Ok(&ack), "slot {number}");
            let request = ToPage::CreateWorld { id, slot };
            assert_eq!(ack.validate_reply(&request), Ok(()), "slot {number}");
            let expected = if slot == first { Ok(()) } else { Err(Error::UnexpectedReply) };
            assert_eq!(ack.validate_reply(&create), expected, "slot {number}");
            assert_eq!(created.validate_reply(&request), expected, "slot {number}");
        } else {
            assert_eq!(WorldSlot::new(number), Err(Error::InvalidWorldSlot), "slot {number}");
            assert_eq!(FromPage::decode(&reply), Err(Error::InvalidWorldSlot), "slot {number}");
            for request in [
                ToPage::CreateWorld { id, slot: first },
                ToPage::PreloadWorld { id, slot: first, bytes: 0 },
                ToPage::EvaluateWorld { id, slot: first, bytes: 0 },
                ToPage::EvaluateWorldByValue { id, slot: first, bytes: 0 },
            ] {
                let mut packet = request.encode().unwrap();
                packet[13] = number;
                assert_eq!(ToPage::decode(&packet), Err(Error::InvalidWorldSlot), "{request:?} slot {number}");
            }
        }
    }
}

#[test]
fn isolated_evaluations_require_exact_script_lengths_and_correlated_callbacks() {
    let id = ID;
    let slot = WorldSlot::new(MAX_WORLDS).unwrap();
    let evaluations = |bytes| [
        ToPage::EvaluateWorld { id, slot, bytes },
        ToPage::EvaluateWorldByValue { id, slot, bytes },
    ];
    for len in [0, MAX_SCRIPT] {
        for request in evaluations(len as u32) {
            assert_eq!(request.attachment_len(), Ok(Some(len)), "{request:?}");
            assert_eq!(ToPage::decode(&request.encode().unwrap()).as_ref(), Ok(&request), "{request:?}");
        }
    }
    for (len, error) in [(1, Error::OddUtf16Length), (MAX_SCRIPT as u32 + 2, Error::AttachmentTooLarge)] {
        for (request, invalid) in evaluations(0).into_iter().zip(evaluations(len)) {
            let mut packet = request.encode().unwrap();
            packet[14..].copy_from_slice(&len.to_le_bytes());
            assert_eq!(invalid.encode(), Err(error), "{invalid:?}");
            assert_eq!(ToPage::decode(&packet), Err(error), "{invalid:?}");
            let reply = FromPage::Evaluated { id, value: Primitive::Undefined };
            assert_eq!(reply.validate_reply(&invalid), Err(error), "{invalid:?}");
        }
    }
    let pending = FromPage::Request { kind: RequestKind::Fetch, id, serial: ID, reference: "/resource".into() };
    for parent in evaluations(0) {
        let wrong = Err(Error::UnexpectedReply);
        assert_eq!(parent.validate_completion(&pending), wrong, "{parent:?}");
        for (owner, serial) in [(NonZeroU64::MAX, NonZeroU32::MIN), (id, NonZeroU32::MAX)] {
            let cookie = FromPage::ReadCookie { id: owner, serial };
            let storage = FromPage::LocalStorage { id: owner, serial, request: StorageRequest::Length };
            assert_eq!(cookie.validate_cookie(&parent, NonZeroU32::MIN), wrong, "{parent:?} {cookie:?}");
            assert_eq!(storage.validate_storage(&parent, NonZeroU32::MIN), wrong, "{parent:?} {storage:?}");
        }
    }
}

#[test]
fn sealed_change_states_and_records_have_distinct_canonical_forms() {
    let node = NonZeroU32::new(2).unwrap();
    let parent = NonZeroU32::MIN;
    let before = NonZeroU32::new(8192).unwrap();
    let batch = Changes::Batch(vec![
        Change::Attribute { node, name: "x".into(), value: Some("".into()) },
        Change::Attribute { node, name: "x".into(), value: None },
        Change::CharacterData { node: before, data: "é".into() },
        Change::Move { node, parent, before: Some(before) },
        Change::Move { node, parent, before: None },
    ]);
    for (changes, bytes) in [
        (Changes::Disabled, &b"VC\x01\x00"[..]),
        (Changes::Overflow, &b"VC\x01\x01"[..]),
        (Changes::Batch(vec![]), &b"VC\x01\x02"[..]),
        (batch, &b"VC\x01\x03\x05\0\0\0\
            \x01\x02\0\0\0\x01\0\0\0x\0\0\0\0\
            \x02\x02\0\0\0\x01\0\0\0x\
            \x03\0\x20\0\0\x02\0\0\0\xc3\xa9\
            \x04\x02\0\0\0\x01\0\0\0\0\x20\0\0\
            \x04\x02\0\0\0\x01\0\0\0\0\0\0\0"[..]),
    ] {
        assert_eq!(encode_changes(&changes).unwrap(), bytes);
        assert_eq!(decode_changes(bytes).unwrap(), changes);
        let response = FromPage::Changes { id: ID, bytes: bytes.len() as u32 };
        response.validate_reply(&ToPage::DrainChanges { id: ID }).unwrap();
        assert_eq!(response.attachment_len(), Ok(Some(bytes.len())));
        for end in 0..bytes.len() { assert!(decode_changes(&bytes[..end]).is_err(), "prefix {end}"); }
        let mut trailing = bytes.to_vec();
        trailing.push(0);
        assert!(decode_changes(&trailing).is_err());
    }
    let snapshot = encode_snapshot(&[
        Node { key: parent, parent: 0, kind: NodeKind::Document },
        Node { key: node, parent: 0, kind: NodeKind::Element { tag: "html".into(), attributes: vec![] } },
    ]).unwrap();
    assert_eq!(decode_changes(&snapshot), Err(Error::InvalidHeader));
    assert!(decode_snapshot(b"VC\x01\x02").is_err());
}

#[test]
fn change_keys_relationships_and_attribute_spelling_are_checked_in_both_directions() {
    let key = |n| NonZeroU32::new(n).unwrap();
    let node = key(2);
    let one = |edit| Changes::Batch(vec![edit]);
    let move_to = |parent, before| one(Change::Move { node, parent, before });
    let valid = move_to(key(1), Some(key(3)));
    let encoded = encode_changes(&valid).unwrap();
    for invalid in [
        move_to(node, None), move_to(key(8193), None), move_to(key(1), Some(key(1))),
        move_to(key(3), Some(key(3))), move_to(key(1), Some(node)), move_to(key(1), Some(key(8193))),
        one(Change::CharacterData { node: key(1), data: "x".into() }),
        one(Change::Attribute { node: key(8193), name: "x".into(), value: None }),
    ] {
        assert_eq!(encode_changes(&invalid), Err(Error::InvalidChanges));
    }
    for (field, value) in [(9, 0u32), (9, 1), (9, 8193), (13, 0), (13, 2), (13, 8193),
                           (17, 1), (17, 2), (17, 8193), (4, 0), (4, 4097), (4, u32::MAX)] {
        let mut invalid = encoded.clone();
        invalid[field..field + 4].copy_from_slice(&value.to_le_bytes());
        assert_eq!(decode_changes(&invalid), Err(Error::InvalidChanges));
    }
    let attribute = |name: &str, value| one(Change::Attribute { node, name: name.into(), value });
    for name in ["", "x y", "X", "/x", "x>", "x\0", "x=y", "=x=", &"a".repeat(129)] {
        assert_eq!(encode_changes(&attribute(name, None)), Err(Error::InvalidChanges));
    }
    let remove = attribute("=x", None);
    assert_eq!(decode_changes(&encode_changes(&remove).unwrap()).unwrap(), remove);
    assert_eq!(encode_changes(&attribute("=x", Some(String::new()))), Err(Error::InvalidChanges));
    let mut bad = encode_changes(&attribute("x", Some("y".into()))).unwrap();
    bad[17] = b'X';
    assert_eq!(decode_changes(&bad), Err(Error::InvalidChanges));
    bad[17] = 0xff;
    assert_eq!(decode_changes(&bad), Err(Error::InvalidUtf8));
    bad[17] = b'x';
    bad[22] = 0xff;
    assert_eq!(decode_changes(&bad), Err(Error::InvalidUtf8));
    bad[18..22].fill(255);
    assert_eq!(decode_changes(&bad), Err(Error::AttachmentTooLarge));
}

#[test]
fn change_discriminants_reject_unknown_versions_aliases_and_missing_payloads() {
    let mut bytes = b"VC\x01\x03\x01\0\0\0\x03\x02\0\0\0\0\0\0\0".to_vec();
    assert!(decode_changes(&bytes).is_ok());
    for tag in 0..=255 {
        if tag != 1 {
            bytes[2] = tag;
            assert_eq!(decode_changes(&bytes), Err(Error::InvalidHeader));
            bytes[2] = 1;
        }
        if tag != 3 {
            bytes[3] = tag;
            assert!(decode_changes(&bytes).is_err());
            bytes[3] = 3;
        }
        if !(1..=4).contains(&tag) {
            bytes[8] = tag;
            assert_eq!(decode_changes(&bytes), Err(Error::InvalidChanges));
            bytes[8] = 3;
        }
    }
    for len in (0..4).chain(5..17).chain([MAX_CHANGE_ATTACHMENT as u32 + 1, u32::MAX]) {
        let message = FromPage::Changes { id: ID, bytes: len };
        assert!(message.encode().is_err());
        let mut packet = FromPage::Changes { id: ID, bytes: 4 }.encode().unwrap();
        packet[13..].copy_from_slice(&len.to_le_bytes());
        assert!(FromPage::decode(&packet).is_err());
    }
}

#[test]
fn maximum_change_attachment_and_aggregate_utf8_budget_are_independent() {
    let node = NonZeroU32::new(2).unwrap();
    let record = Change::Attribute { node, name: "x".into(), value: Some("y".repeat(255)) };
    let changes = Changes::Batch(vec![record.clone(); MAX_CHANGES]);
    let bytes = encode_changes(&changes).unwrap();
    assert_eq!(bytes.len(), MAX_CHANGE_ATTACHMENT);
    assert_eq!(decode_changes(&bytes).unwrap(), changes);
    let message = FromPage::Changes { id: ID, bytes: MAX_CHANGE_ATTACHMENT as u32 };
    assert_eq!(message.attachment_len(), Ok(Some(bytes.len())));
    assert_eq!(FromPage::decode(&message.encode().unwrap()).unwrap(), message);
    assert_eq!(decode_changes(&vec![0; bytes.len() + 1]), Err(Error::AttachmentTooLarge));
    assert_eq!(encode_changes(&Changes::Batch(vec![record; MAX_CHANGES + 1])), Err(Error::InvalidChanges));

    let data = "é".repeat(MAX_CHANGE_BYTES / 4);
    let pair = Changes::Batch(vec![Change::CharacterData { node, data }; 2]);
    let mut encoded = encode_changes(&pair).unwrap();
    assert_eq!(decode_changes(&encoded).unwrap(), pair);
    let mut oversized = pair;
    let Changes::Batch(edits) = &mut oversized else { unreachable!() };
    edits.push(Change::CharacterData { node, data: "x".into() });
    assert_eq!(encode_changes(&oversized), Err(Error::AttachmentTooLarge));
    encoded[4] = 3;
    encoded.extend_from_slice(b"\x03\x02\0\0\0\x01\0\0\0x");
    assert!(encoded.len() < MAX_CHANGE_ATTACHMENT);
    assert_eq!(decode_changes(&encoded), Err(Error::AttachmentTooLarge));
}

#[test]
fn optional_hosts_are_browser_requests_from_the_package_channel() {
    use ExtensionHostAction::{Contains, Remove, Request};
    let serial = NonZeroU32::MIN;
    let send = |action, pattern: &str| FromPage::ExtensionMessage {
        id: ID,
        message: ExtensionMessage { slot: None, serial, payload: ExtensionPayload::HostPermission { action, pattern: pattern.into() } },
    };
    for (tag, action) in [(159, Contains), (160, Request), (161, Remove)] {
        let label = "x".repeat(63);
        let max = format!("https://{label}.{label}.{label}.{}/*", "y".repeat(61));
        for pattern in ["https://*/*", "https://notes.example/*", &max] {
            let request = send(action, pattern);
            let mut packet = request.encode().unwrap();
            assert_eq!(packet[4], tag);
            assert_eq!(packet[13], 0);
            assert_eq!(FromPage::decode(&packet), Ok(request.clone()));
            assert_eq!(request.attachment_len(), Ok(None));
            assert_eq!(request.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
            corruptions(&packet, FromPage::decode);
            let FromPage::ExtensionMessage { message, .. } = request else { unreachable!() };
            assert_eq!(ToPage::ExtensionMessage { id: ID, message: message.clone() }.encode(), Err(Error::InvalidWorker));
            assert_eq!(ToPage::DispatchExtension { id: ID, serial, tab: None, payload: message.payload }.encode(), Err(Error::InvalidWorker));
            packet[13] = 1;
            assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
            packet[13] = 0;
            packet[20] = b' ';
            assert_eq!(FromPage::decode(&packet), Err(Error::InvalidWorker));
        }
        for invalid in ["", "http://a.test/*", "https:///*", "https://*.test/*", "https://a:b@b.test/*",
                        "https://a.test:443/*", "https://a.test/x", "https://a.test/*\n",
                        "https://-a.example/*", "https://a-.example/*", "https://a..example/*"] {
            assert_eq!(send(action, invalid).encode(), Err(Error::InvalidWorker));
        }
        assert_eq!(send(action, &max.replace("/*", "z/*")).encode(), Err(Error::InvalidWorker));
        assert_eq!(send(action, &format!("https://{label}a/*")).encode(), Err(Error::InvalidWorker));
        assert_eq!(send(action, &"x".repeat(MAX_WORKER_MESSAGE + 1)).encode(), Err(Error::PacketTooLarge));
    }
}

#[test]
fn alarm_operations_are_bounded_worker_only_requests() {
    use ExtensionPayload::{AlarmCreate, AlarmGet};
    let serial = NonZeroU32::MAX;
    let send = |slot, payload| FromPage::ExtensionMessage { id: ID, message: ExtensionMessage { slot, serial, payload } };
    let world = Some(WorldSlot::new(2).unwrap());
    let operations = [
        (147, AlarmGet("tea".into())),
        (148, AlarmCreate { name: "茶".into(), delay_ms: 30_000, period_ms: 0 }),
        (148, AlarmCreate { name: "repeat".into(), delay_ms: u32::MAX, period_ms: 30_000 }),
    ];
    for (tag, payload) in operations {
        let request = send(None, payload.clone());
        let packet = request.encode().unwrap();
        assert_eq!(packet[4], tag);
        assert_eq!(packet[13], 0);
        assert_eq!(FromPage::decode(&packet), Ok(request.clone()));
        assert_eq!(request.attachment_len(), Ok(None));
        assert_eq!(request.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
        corruptions(&packet, FromPage::decode);
        assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
        let mut wrong = packet.clone();
        wrong[3] = 1;
        assert_eq!(ToPage::decode(&wrong), Err(Error::UnknownTag(tag)));
        let mut bad = packet.clone();
        bad[13] = world.unwrap().get();
        assert_eq!(FromPage::decode(&bad), Err(Error::InvalidWorker));
        bad[13] = 0;
        bad[14..18].fill(0);
        assert_eq!(FromPage::decode(&bad), Err(Error::ZeroSerial));
        assert_eq!(send(world, payload.clone()).encode(), Err(Error::InvalidWorker));
        let message = ExtensionMessage { slot: None, serial, payload: payload.clone() };
        assert_eq!(ToPage::ExtensionMessage { id: ID, message }.encode(), Err(Error::InvalidWorker));
        assert_eq!(ToPage::DispatchExtension { id: ID, serial, tab: None, payload }.encode(), Err(Error::InvalidWorker));
    }
    let get = |name: String| send(None, AlarmGet(name));
    for name in ["a".into(), "π".repeat(MAX_ALARM_NAME / 2)] {
        let request = get(name);
        let packet = request.encode().unwrap();
        assert_eq!(packet.len(), wire::HEADER + 1 + 4 + 2 + request_name_len(&request));
        assert_eq!(FromPage::decode(&packet), Ok(request));
    }
    assert_eq!(get(String::new()).encode(), Err(Error::InvalidWorker));
    assert_eq!(get("x".repeat(MAX_ALARM_NAME + 1)).encode(), Err(Error::PacketTooLarge));
    let mut oversized = get("x".repeat(MAX_ALARM_NAME)).encode().unwrap();
    oversized[18..20].copy_from_slice(&((MAX_ALARM_NAME + 1) as u16).to_le_bytes());
    oversized.push(b'x');
    assert_eq!(FromPage::decode(&oversized), Err(Error::PacketTooLarge));
    let mut invalid_utf8 = get("x".into()).encode().unwrap();
    invalid_utf8[20] = 255;
    assert_eq!(FromPage::decode(&invalid_utf8), Err(Error::InvalidUtf8));
    let response = ToPage::ExtensionResult { id: ID, serial, json: "{}".into() };
    assert_eq!(ToPage::decode(&response.encode().unwrap()), Ok(response.clone()));
    assert_eq!(FromPage::Completed { id: ID }.validate_reply(&response), Ok(()));
}

fn request_name_len(request: &FromPage) -> usize {
    match request {
        FromPage::ExtensionMessage { message: ExtensionMessage { payload: ExtensionPayload::AlarmGet(name), .. }, .. } => name.len(),
        _ => unreachable!(),
    }
}

#[test]
fn alarm_timing_and_browser_delivery_are_checked() {
    let create = |name: &str, delay_ms, period_ms| FromPage::ExtensionMessage {
        id: ID, message: ExtensionMessage { slot: None, serial: NonZeroU32::MIN,
            payload: ExtensionPayload::AlarmCreate { name: name.into(), delay_ms, period_ms } },
    };
    for delay in [0, 1, 29_999] {
        assert_eq!(create("a", delay, 0).encode(), Err(Error::InvalidWorker));
    }
    for period in [1, 29_999] {
        assert_eq!(create("a", 30_000, period).encode(), Err(Error::InvalidWorker));
    }
    for (delay, period) in [(30_000, 0), (30_000, 30_000), (u32::MAX, u32::MAX)] {
        let request = create("a", delay, period);
        let packet = request.encode().unwrap();
        assert_eq!(packet.len(), wire::HEADER + 1 + 4 + 2 + 1 + 8);
        assert_eq!(&packet[21..25], &delay.to_le_bytes());
        assert_eq!(&packet[25..29], &period.to_le_bytes());
        assert_eq!(FromPage::decode(&packet), Ok(request));
        let mut bad = packet.clone();
        bad[21..25].copy_from_slice(&29_999_u32.to_le_bytes());
        assert_eq!(FromPage::decode(&bad), Err(Error::InvalidWorker));
        bad[21..25].copy_from_slice(&30_000_u32.to_le_bytes());
        bad[25..29].copy_from_slice(&1_u32.to_le_bytes());
        assert_eq!(FromPage::decode(&bad), Err(Error::InvalidWorker));
    }
    assert_eq!(create("", 30_000, 0).encode(), Err(Error::InvalidWorker));
    assert_eq!(create(&"a".repeat(MAX_ALARM_NAME + 1), 30_000, 0).encode(), Err(Error::PacketTooLarge));
    let fired = |name: String, scheduled_ms, period_ms| ToPage::AlarmFired { id: ID, name, scheduled_ms, period_ms };
    for (name, scheduled, period) in [("a".into(), 0, 0), ("茶".into(), u64::MAX, 30_000),
        ("a".repeat(MAX_ALARM_NAME), 123, u32::MAX)] {
        let event = fired(name.clone(), scheduled, period);
        let packet = event.encode().unwrap();
        assert_eq!(packet[4], 149);
        assert_eq!(packet.len(), wire::HEADER + 2 + name.len() + 8 + 4);
        assert_eq!(&packet[15 + name.len()..23 + name.len()], &scheduled.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Ok(event.clone()));
        assert_eq!(event.attachment_len(), Ok(None));
        assert_eq!(event.id(), ID);
        assert_eq!(FromPage::Completed { id: ID }.validate_reply(&event), Ok(()));
        assert_eq!(FromPage::Completed { id: NonZeroU64::MAX }.validate_reply(&event), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::Prepared { id: ID }.validate_reply(&event), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::ReadCookie { id: ID, serial: NonZeroU32::MIN }.validate_cookie(&event, NonZeroU32::MIN), Ok(()));
        corruptions(&packet, ToPage::decode);
        assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
        let mut wrong = packet.clone();
        wrong[3] = 2;
        assert_eq!(FromPage::decode(&wrong), Err(Error::UnknownTag(149)));
        let mut bad = packet;
        let offset = 23 + name.len();
        bad[offset..offset + 4].copy_from_slice(&29_999_u32.to_le_bytes());
        assert_eq!(ToPage::decode(&bad), Err(Error::InvalidWorker));
    }
    assert_eq!(fired(String::new(), 0, 0).encode(), Err(Error::InvalidWorker));
    assert_eq!(fired("a".repeat(MAX_ALARM_NAME + 1), 0, 0).encode(), Err(Error::PacketTooLarge));
    assert_eq!(fired("a".into(), 0, 1).encode(), Err(Error::InvalidWorker));
    let mut oversized = fired("a".repeat(MAX_ALARM_NAME), 0, 0).encode().unwrap();
    oversized[13..15].copy_from_slice(&((MAX_ALARM_NAME + 1) as u16).to_le_bytes());
    oversized.insert(15, b'x');
    assert_eq!(ToPage::decode(&oversized), Err(Error::PacketTooLarge));
}

#[test]
fn fragment_traversal_validates_delta_address_and_turn_services() {
    let command = |bytes, delta| ToPage::TraverseFragment { id: ID, bytes, delta };
    let address = "https://example.test/page?q=1";
    for delta in -49i32..=49 {
        if delta == 0 { continue; }
        let request = command(address.len() as u32, delta);
        let packet = request.encode().unwrap();
        assert_eq!(packet[4], 153);
        assert_eq!(&packet[13..17], &(address.len() as u32).to_le_bytes());
        assert_eq!(&packet[17..21], &delta.to_le_bytes());
        assert_eq!(ToPage::decode(&packet), Ok(request.clone()));
        assert_eq!(request.id(), ID);
        assert_eq!(request.attachment_len(), Ok(Some(address.len())));
        assert_eq!(request.address_text(address.as_bytes()), Ok(address));
        assert_eq!(FromPage::FragmentNavigated { id: ID }.validate_reply(&request), Ok(()));
        assert_eq!(FromPage::Failed { id: ID, reason: Failure::Resource }.validate_reply(&request), Ok(()));
        assert_eq!(FromPage::FragmentNavigated { id: NonZeroU64::MAX }.validate_reply(&request), Err(Error::UnexpectedReply));
        assert_eq!(FromPage::AddressSet { id: ID }.validate_reply(&request), Err(Error::UnexpectedReply));
        let serial = NonZeroU32::MIN;
        assert_eq!(FromPage::ReadCookie { id: ID, serial }.validate_cookie(&request, serial), Ok(()));
        assert_eq!(FromPage::LocalStorage { id: ID, serial, request: StorageRequest::Length }.validate_storage(&request, serial), Ok(()));
    }
    let packet = command(address.len() as u32, -1).encode().unwrap();
    corruptions(&packet, ToPage::decode);
    assert_eq!(FromPage::decode(&packet), Err(Error::WrongDirection));
    let mut wrong = packet.clone();
    wrong[3] = 2;
    assert_eq!(FromPage::decode(&wrong), Err(Error::UnknownTag(153)));
    for delta in [i32::MIN, -50, 0, 50, i32::MAX] {
        let mut bad = packet.clone();
        bad[17..21].copy_from_slice(&delta.to_le_bytes());
        assert_eq!(command(1, delta).encode(), Err(Error::InvalidHistoryDelta));
        assert_eq!(ToPage::decode(&bad), Err(Error::InvalidHistoryDelta));
        assert_eq!(command(1, delta).address_text(b"a"), Err(Error::InvalidHistoryDelta));
    }
    for (bytes, error) in [(0, Error::InvalidAddress), (MAX_ADDRESS as u32 + 1, Error::AttachmentTooLarge), (u32::MAX, Error::AttachmentTooLarge)] {
        let mut bad = packet.clone();
        bad[13..17].copy_from_slice(&bytes.to_le_bytes());
        assert_eq!(command(bytes, 1).encode(), Err(error));
        assert_eq!(ToPage::decode(&bad), Err(error));
    }
    let max = command(MAX_ADDRESS as u32, 1);
    assert_eq!(max.attachment_len(), Ok(Some(MAX_ADDRESS)));
    assert_eq!(ToPage::decode(&max.encode().unwrap()), Ok(max));
    for text in ["about:blank", "about:blank#", "http://a/#one#two", "é"] {
        assert_eq!(command(text.len() as u32, 1).address_text(text.as_bytes()), Ok(text));
    }
    for text in ["#", "#x", "about:blank\n", "about:blank#\u{85}"] {
        assert_eq!(command(text.len() as u32, 1).address_text(text.as_bytes()), Err(Error::InvalidAddress));
    }
    assert_eq!(command(3, 1).address_text(b"a#"), Err(Error::Truncated));
    assert_eq!(command(2, 1).address_text(b"a#b"), Err(Error::TrailingData));
    assert_eq!(command(3, 1).address_text(b"a#\xff"), Err(Error::InvalidUtf8));
}

#[test]
fn fragment_commit_notices_are_bounded_non_network_take_request_replies() {
    let full = format!("https://a/#{}", "x".repeat(MAX_REFERENCE - "https://a/#".len()));
    for (mode, tag) in [(NavigationMode::Push, 154), (NavigationMode::Replace, 155)] {
        let notice = |address: &str| FromPage::FragmentChanged { id: ID, mode, address: address.into() };
        for address in ["about:blank#", "about:blank#a#b", "http://a/#", "https://a:443/p?q=1#f", "http://[::1]/#x", &full] {
            let message = notice(address);
            let packet = message.encode().unwrap();
            assert_eq!(packet[4], tag);
            assert_eq!(&packet[13..15], &(address.len() as u16).to_le_bytes());
            assert_eq!(&packet[15..], address.as_bytes());
            assert_eq!(FromPage::decode(&packet), Ok(message.clone()));
            assert_eq!(message.id(), ID);
            assert_eq!(message.attachment_len(), Ok(None));
            assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: ID }), Ok(()));
            assert_eq!(message.validate_reply(&ToPage::TakeRequest { id: NonZeroU64::MAX }), Err(Error::UnexpectedReply));
            assert_eq!(message.validate_reply(&ToPage::NavigateFragment { id: ID, bytes: 1 }), Err(Error::UnexpectedReply));
            assert_eq!(message.validate_reply(&ToPage::TraverseFragment { id: ID, bytes: 1, delta: -1 }), Err(Error::UnexpectedReply));
            assert_eq!(message.validate_reply(&ToPage::Title { id: ID }), Err(Error::UnexpectedReply));
            assert_eq!(ToPage::NetworkError { id: ID, serial: ID }.validate_completion(&message), Err(Error::UnexpectedReply));
            assert_eq!(ToPage::decode(&packet), Err(Error::WrongDirection));
            let mut wrong = packet.clone();
            wrong[3] = 1;
            assert_eq!(ToPage::decode(&wrong), Err(Error::UnknownTag(tag)));
            if address.len() < 100 { corruptions(&packet, FromPage::decode); }
        }
        for bad in ["", "#x", "about:blank", "about:blankish#x", "about:blank?#x", "about:blank/#x",
            "file:///x#y", "http:///x#y", "http://a#y", "http://u@a/#x", "https://u:p@a/#x",
            "http://a?x/#y", "http://a\\b/#x", "http://a//x#y", "http://a/\\x#y",
            "http://a/#x y", "http://a/#x\n", "http://a/#é", &(full.clone() + "x")]
        {
            assert_eq!(notice(bad).encode(), Err(Error::InvalidReference), "{bad:?}");
            let mut raw = notice("http://a/#x").encode().unwrap();
            raw.truncate(13);
            raw.extend_from_slice(&(bad.len() as u16).to_le_bytes());
            raw.extend_from_slice(bad.as_bytes());
            assert_eq!(FromPage::decode(&raw), Err(Error::InvalidReference), "{bad:?}");
        }
        for byte in 0u8..=127 {
            let address = format!("http://a/#{0}", char::from(byte));
            let mut raw = notice("http://a/#x").encode().unwrap();
            *raw.last_mut().unwrap() = byte;
            if byte.is_ascii_graphic() {
                assert_eq!(notice(&address).encode(), Ok(raw.clone()), "byte {byte}");
                assert_eq!(FromPage::decode(&raw), Ok(notice(&address)), "byte {byte}");
            } else {
                assert_eq!(notice(&address).encode(), Err(Error::InvalidReference), "byte {byte}");
                assert_eq!(FromPage::decode(&raw), Err(Error::InvalidReference), "byte {byte}");
            }
        }
        let mut invalid_utf8 = notice("http://a/#x").encode().unwrap();
        *invalid_utf8.last_mut().unwrap() = 0xff;
        assert_eq!(FromPage::decode(&invalid_utf8), Err(Error::InvalidUtf8));
    }
}
