/*
 * DOM inspection adapted from Ladybird Libraries/LibWeb/Dump.cpp.
 * Copyright (c) 2018-2023, Andreas Kling <andreas@ladybird.org>
 * Copyright (c) 2021, the SerenityOS developers.
 * Copyright (c) 2021-2025, Sam Atkins <sam@ladybird.org>
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "requests.h"
#include <LibGC/Heap.h>
#include <LibGC/HeapBlock.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/DOM/Element.h>
#include <LibWeb/HTML/Window.h>
#include <LibWebCommon/WebView/AccessibilityNodeData.h>

int lb_heap(lb_page* page, size_t* used, size_t* allocated)
{
    if (!is_open_page(page) || !used || !allocated)
        return 1;
    auto& heap = GC::Heap::the();
    size_t cells = 0;
    heap.for_each_block([&](GC::HeapBlock& block) {
        cells += block.cell_size() * block.allocated_cell_count();
        return IterationDecision::Continue;
    });
    *used = cells;
    *allocated = heap.block_bytes();
    return 0;
}

int lb_collect_garbage(lb_page* page)
{
    if (!is_open_page(page))
        return 1;
    GC::Heap::the().collect_garbage_and_return_memory_to_system();
    return 0;
}

int lb_versions(lb_page* page, uint64_t* tree, uint64_t* text)
{
    auto* document = open_document(page);
    if (!document || !tree || !text)
        return 1;
    *tree = document->dom_tree_version();
    *text = document->character_data_version();
    return 0;
}

#ifdef LB_RUST_DOM
struct DocumentCounts {
    size_t nodes;
    size_t listeners;
};

extern "C" DocumentCounts lb_document_counts(Web::DOM::Node const*);
extern "C" bool lb_document_snapshot(Web::DOM::Node const*, void*, lb_visit);
#endif
static lb_span span(String const& text)
{
    return { text.bytes().data(), text.bytes().size() };
}

int lb_accessibility(lb_page* page, void* context, lb_visit_accessible visit)
{
    auto* document = open_document(page);
    if (!document || !visit)
        return 1;
    document->update_layout(Web::DOM::UpdateLayoutReason::InspectAccessibilityTree);
    auto nodes = document->build_accessibility_node_data();
    for (auto const& node : nodes) {
        auto role = node.role.to_utf16_string().to_well_formed_utf8();
        lb_accessible record { node.id, node.parent_id, span(role), span(node.name),
            span(node.details->description) };
        if (!visit(context, &record))
            return 2;
    }
    return 0;
}

int lb_counters(lb_page* page, size_t* nodes, size_t* listeners)
{
    auto* document = open_document(page);
    if (!document || !nodes || !listeners)
        return 1;
#ifdef LB_RUST_DOM
    auto counts = lb_document_counts(document);
    *nodes = counts.nodes;
    *listeners = counts.listeners;
#else
    *nodes = 0;
    *listeners = document->window() ? document->window()->event_listener_count() : 0;
    for (Web::DOM::Node* node = document; node; node = node->next_in_pre_order()) {
        ++*nodes;
        *listeners += node->event_listener_count();
    }
#endif
    return 0;
}

int lb_snapshot(lb_page* page, void* context, lb_visit visit)
{
    auto* document = open_document(page);
    if (!document || !visit)
        return 1;
#ifdef LB_RUST_DOM
    return lb_document_snapshot(document, context, visit) ? 0 : 2;
#else
    for (Web::DOM::Node* node = document; node; node = node->next_in_pre_order()) {
        auto id = node->unique_id().value();
        auto parent = node == document ? id : node->parent_node()->unique_id().value();
        auto* element = as_if<Web::DOM::Element>(*node);
        String name;
        String value;
        if (element)
            name = element->local_name().to_utf16_string().to_well_formed_utf8();
        else if (auto data = node->node_value(); data.has_value())
            value = data->to_well_formed_utf8();
        lb_node record { id, parent, node->node_type(), span(name), span(value) };
        if (!visit(context, &record))
            return 2;
        if (!element)
            continue;
        bool accepted = true;
        element->for_each_attribute([&](Utf16FlyString const& key, Utf16String const& text) {
            if (!accepted)
                return;
            auto attribute_name = key.to_utf16_string().to_well_formed_utf8();
            auto attribute_value = text.to_well_formed_utf8();
            lb_node attribute { id, id, 2, span(attribute_name), span(attribute_value) };
            accepted = visit(context, &attribute);
        });
        if (!accepted)
            return 2;
    }
    return 0;
#endif
}
