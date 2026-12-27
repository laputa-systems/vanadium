/*
 * Adapted from the probe's inspect-page.cpp and Ladybird's DOM inspection.
 * Copyright (c) 2018-2023, Andreas Kling <andreas@ladybird.org>
 * Copyright (c) 2021, the SerenityOS developers.
 * Copyright (c) 2021-2025, Sam Atkins <sam@ladybird.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

use super::attributes::synchronize_attribute;
use super::cssom_view::next_in_pre_order;
use super::entry_node::EntryNode;
use super::event_listeners::event_listener_count;
use super::node_core::NodeType;
use super::node_directory::unique_id;
use super::node_interface::node_value;
use core::ffi::c_void;

#[repr(C)]
pub struct Counts {
    nodes: usize,
    listeners: usize,
}

// SAFETY: the static probe supplies the sole definition and declares the same record in inspect-page.cpp.
#[unsafe(no_mangle)]
pub extern "C" fn lb_document_counts(document: EntryNode<'_>) -> Counts {
    document_counts(document)
}

fn document_counts(document: EntryNode<'_>) -> Counts {
    let (_, root) = document.enter();
    let mut counts = Counts { nodes: 0, listeners: root.window().map_or(0, event_listener_count) };
    for node in core::iter::successors(Some(root), |&node| next_in_pre_order(node)) {
        counts.nodes += 1;
        counts.listeners += event_listener_count(node.into());
    }
    counts
}

#[repr(C)]
struct Span {
    data: *const u8,
    length: usize,
}

impl From<&str> for Span {
    fn from(text: &str) -> Self {
        Self { data: text.as_ptr(), length: text.len() }
    }
}

#[repr(C)]
pub struct Record {
    id: i64,
    parent: i64,
    kind: u16,
    name: Span,
    value: Span,
}

/// Visit the light tree and each element's qualified attributes in document order.
///
/// # Safety
/// The probe lends its live document on the main thread. For this call
/// `context` must satisfy `visit`. The callback must neither enter the
/// page nor keep any record or string beyond that callback.
// SAFETY: the static probe is the sole caller. Its declaration matches probe.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lb_document_snapshot(
    document: EntryNode<'_>,
    context: *mut c_void,
    visit: unsafe extern "C" fn(*mut c_void, &Record) -> bool,
) -> bool {
    walk_document(document, |record| {
        // SAFETY: the caller supplied a synchronous, nonreentrant visitor and its context.
        // The record and both strings remain live through this call.
        unsafe { visit(context, record) }
    })
}

fn walk_document(document: EntryNode<'_>, visit: impl Fn(&Record) -> bool) -> bool {
    let (mut thread, root) = document.enter();
    let emit = |id, parent, kind: NodeType, name: &str, value: &str| {
        visit(&Record { id, parent, kind: kind.value(), name: name.into(), value: value.into() })
    };
    for node in core::iter::successors(Some(root), |&node| next_in_pre_order(node)) {
        let id = unique_id(&mut thread, node);
        let parent = node.parent().map_or(id, |parent| unique_id(&mut thread, parent));
        let kind = node.node_type();
        let Some(element) = node.element_core() else {
            let text = node_value(&mut thread, node);
            let value = text.map(|value| String::from_utf16_lossy(&value.to_utf16())).unwrap_or_default();
            if !emit(id, parent, kind, "", &value) {
                return false;
            }
            continue;
        };
        let name = element.qualified_name().local_name().to_fly_string();
        if !emit(id, parent, kind, &String::from_utf16_lossy(&name.to_utf16()), "") {
            return false;
        }
        synchronize_attribute(&mut thread, node, || true);
        // NodeRef::element_core forbids calls into C++ while a core is borrowed.
        for index in 0.. {
            let Some((name, value)) = node.element_core().and_then(|core| {
                let attribute = core.attributes().get(index)?;
                Some((attribute.name().as_string().to_fly_string(), attribute.value().to_utf16_string()))
            }) else {
                break;
            };
            if !emit(id, id, NodeType::ATTRIBUTE_NODE,
                &String::from_utf16_lossy(&name.to_utf16()), &String::from_utf16_lossy(&value.to_utf16()))
            {
                return false;
            }
        }
    }
    true
}
