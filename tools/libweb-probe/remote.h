/*
 * Adapted from Ladybird Services/WebContent/PageHost.cpp and
 * Libraries/LibWebView/CanonicalNavigable.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include <LibGC/Function.h>
#include <LibWeb/HTML/NavigableContainer.h>
#include <LibWeb/HTML/RemoteNavigable.h>
#include <LibWeb/HTML/Window.h>
#include <LibWebCommon/HTML/ApplyHistoryStep.h>
#include <LibWebCommon/HTML/PostedMessageDescriptor.h>
#include <LibWebCommon/HTML/NavigationPopulationRequest.h>
#include <LibWebCommon/HTML/ReplicatedNavigableState.h>
#include <LibWebCommon/HTML/SessionHistoryEntryDescriptor.h>

namespace {

using namespace Web::HTML;

// These two identifiers name stand-ins inside a single child process.
// The browser associates that process with the actual parent and slot.
constexpr CrossProcessId remote_parent_id { CrossProcessId::hub_namespace_id, 1 };
constexpr CrossProcessId frame_root_id { CrossProcessId::hub_namespace_id, 2 };

ReplicatedNavigableState remote_state(URL::URL const& url, URL::Origin const& origin, URL::URL const& top, URL::Origin const& top_origin)
{
    return {
        .target_name = {},
        .active_document_url = url,
        .active_document_origin = origin,
        .active_document_is_fully_active = true,
        .top_level_creation_url = top,
        .top_level_origin = top_origin,
        .has_cross_site_ancestor = !origin.is_same_origin(top_origin),
        .browsing_context_group_id = {},
        .opener_policy = {},
        .active_document_is_completely_loaded = true,
        .container = {},
        .compositor_context_id = {},
    };
}

GC::Ref<LocalNavigable> begin_frame(Web::Page& page)
{
    auto blank = URL::Parser::basic_parse("about:blank"sv).release_value();
    auto creator = URL::Origin::create_opaque();
    auto child = URL::Origin::create_opaque();
    Vector<RemoteNavigableDescriptor> graph;
    graph.append(RemoteNavigableDescriptor { remote_parent_id, {}, remote_state(blank, creator, blank, creator) });
    graph.append(RemoteNavigableDescriptor { frame_root_id, remote_parent_id, remote_state(blank, child, blank, creator) });
    page.create_remote_navigable_graph(move(graph));
    SessionHistoryEntryDescriptor initial {};
    initial.url = blank;
    initial.document_state.origin = child;
    auto root = page.begin_hosting(frame_root_id, initial);
    auto entry = root->active_session_history_entry().release_nonnull();
    root->activate_history_entry(move(entry), *root->active_document());
    return root;
}

}

int lb_frame_address(lb_span frame, lb_span parent)
{
    if (!active.root_navigable || active.root_navigable->is_top_level_traversable() || !parent.data || !parent.length || parent.length > 4096)
        return 1;
    StringView source { parent.data, parent.length };
    auto url = URL::Parser::basic_parse(source);
    if (!url.has_value() || url->scheme() != "http"sv || url->includes_credentials() || url->serialize() != source
        || url->query().has_value() || url->fragment().has_value() || url->serialize_path() != "/"sv
        || (url->serialized_host() != "127.0.0.1"sv && url->serialized_host() != "localhost"sv))
        return 1;
    if (lb_address_with_referrer(frame.data, frame.length, parent) || active.document->url().scheme() != "http"sv
        || active.document->url().serialized_host() == url->serialized_host())
        return 1;
    auto origin = url->origin();
    active.root_navigable->page().update_remote_navigable(remote_parent_id, remote_state(*url, origin, *url, origin));
    auto& settings = active.document->relevant_settings_object();
    settings.set_top_level_creation_url(*url);
    settings.set_top_level_origin(origin);
    return 0;
}

namespace {

lb_frame_sink frame_sink;
Optional<CrossProcessId> remote_child;

void complete_frame(LocalNavigable& former, URL::URL const& url)
{
    if (!active.document || !active.root_navigable || !remote_child.has_value() || former.id() != *remote_child)
        return;
    auto& page = former.page();
    auto* replacement = as_if<RemoteNavigable>(page.navigable_with_id(former.id()).ptr());
    if (!replacement || replacement->has_been_destroyed() || replacement->parent().ptr() != active.root_navigable.ptr()) {
        remote_child.clear();
        return;
    }
    auto state = remote_state(url, url.origin(), active.document->url(), active.document->origin());
    state.active_document_is_completely_loaded = false;
    state.compositor_context_id = Web::CompositorContextId { former.id().local_id };
    page.update_remote_navigable(former.id(), move(state));
    Web::Layout::ForcedReadScope read { *active.document };
    active.document->update_layout(Web::DOM::UpdateLayoutReason::RasterizeElement);
    auto container = replacement->container();
    auto* layout = container ? container->layout_node(read) : nullptr;
    if (!layout || !Web::Painting::is_navigable_container_viewport_paintable(*layout)) {
        static_cast<TestPageClient&>(page.client()).navigation_rejected = true;
        return;
    }
    auto bounds = page.css_to_device_rect({ {}, Web::Painting::content_size(*layout) });
    auto width = bounds.width().value();
    auto height = bounds.height().value();
    auto address = url.serialize();
    if (!frame_sink || width <= 0 || height <= 0
        || !frame_sink(LB_FRAME_OPEN, { address.bytes().data(), address.bytes().size() }, width, height))
        static_cast<TestPageClient&>(page.client()).navigation_rejected = true;
}

bool start_remote_frame(LocalNavigable& target, URL::URL const& url, Utf16String const& id, NavigationStartRequest const& start)
{
    using Policy = Web::ReferrerPolicy::ReferrerPolicy;
    if (!frame_sink || remote_child.has_value() || !start.document_resource.has<Empty>()
        || start.source_snapshot_params.source_policy_container.referrer_policy != Policy::StrictOriginWhenCrossOrigin
        || (start.request_referrer_policy != Policy::EmptyString && start.request_referrer_policy != Policy::StrictOriginWhenCrossOrigin)
        || url.scheme() != "http"sv || url.includes_credentials() || url.fragment().has_value()
        || url.serialize_path().contains("//"sv) || !target.target_name().is_empty())
        return false;
    auto host = url.serialized_host();
    if ((host != "127.0.0.1"sv && host != "localhost"sv) || host == active.document->url().serialized_host())
        return false;
    if (url.serialize().bytes().size() > 4096)
        return false;
    remote_child = target.id();
    target.navigation_params_creation_started(id);
    target.run_ui_descendant_unload_task(ChildNavigableDestruction::No, StopHostingAfterUnload::Yes,
        GC::create_function(target.heap(), GC::captures(GC::Ref { target }, url), [](auto& former, auto& destination) {
            complete_frame(*former, destination);
        }));
    return true;
}

GC::Ptr<RemoteNavigable> remote_peer()
{
    if (!active.document || !active.root_navigable)
        return nullptr;
    auto& local = *active.root_navigable;
    if (local.has_been_destroyed() || local.active_document().ptr() != active.document.ptr())
        return nullptr;
    if (!local.is_top_level_traversable())
        return as_if<RemoteNavigable>(local.parent().ptr());
    if (!remote_child.has_value())
        return nullptr;
    auto* child = as_if<RemoteNavigable>(local.page().navigable_with_id(*remote_child).ptr());
    if (!child || child->parent().ptr() != &local)
        return nullptr;
    return child;
}

}

void lb_install_frame_sink(lb_frame_sink sink)
{
    frame_sink = sink;
}

void TestPageClient::request_post_message_to_remote_navigable(RemoteNavigable& remote, PostedMessageDescriptor message)
{
    if (!frame_sink || remote_peer().ptr() != &remote || remote.has_been_destroyed()
        || message.incumbent_settings_id != active.document->relevant_settings_object().id()
        || !message.source_navigable_id.has_value() || *message.source_navigable_id != active.root_navigable->id())
        return;
    auto outside = remote.active_document_origin();
    if (!outside.has_value() || outside->is_same_origin(active.document->origin()))
        return;
    if (auto* requested = message.target_origin.get_pointer<URL::Origin>()) {
        if (!outside->is_same_origin(*requested))
            return;
    } else if (message.target_origin.get<Utf16String>() != u"*"_utf16) {
        return;
    }
    auto& transfer = message.serialize_with_transfer_result;
    auto& bytes = transfer.serialized.data;
    if (transfer.serialized.same_agent_side_table || !transfer.transfer_data_holders.is_empty()
        || !transfer.shared_buffers.is_empty() || !transfer.shared_blob_bytes.is_empty()
        || transfer.shared_store_lifeline.handle.is_valid() || bytes.is_empty() || bytes.size() > 4096
        || !frame_sink(LB_FRAME_POST, { bytes.data(), bytes.size() }, 0, 0))
        navigation_rejected = true;
}

bool lb_has_remote_frame()
{
    auto child = remote_peer();
    return remote_child.has_value() && child && !child->has_been_destroyed() && child->container();
}

namespace {

// LibWeb defers activated documents and remote descendants to the browser.
// A renderer can fire its local event only if the document cannot prompt.
bool beforeunload_in_frame_tree(LocalNavigable& local)
{
    auto document = local.active_document();
    if (local.is_provisional() || !document || document.ptr() != active.document.ptr()
        || !document->is_fully_active() || document->unload_counter() || !document->window())
        return false;
    auto descendants = local.active_document_inclusive_descendant_navigables();
    if (document->window()->has_sticky_activation()) {
        if (!local.is_top_level_traversable() || descendants.size() != 1 || lb_has_remote_frame()
            || document->window()->has_event_listener(Web::HTML::EventNames::beforeunload))
            return false;
    } else if (local.is_top_level_traversable()) {
        if (descendants.size() != 2 || !lb_has_remote_frame())
            return false;
    } else if (descendants.size() != 1 || !remote_peer()) {
        return false;
    }
    (void)document->steps_to_fire_beforeunload(true, {});
    return !local.has_been_destroyed() && local.active_document() == document && document->is_fully_active();
}

}

bool lb_frame_beforeunload()
{
    return active.root_navigable && !active.root_navigable->is_top_level_traversable()
        && beforeunload_in_frame_tree(*active.root_navigable);
}

bool lb_frame_loaded()
{
    if (!lb_has_remote_frame())
        return false;
    auto child = remote_peer();
    auto address = child->active_document_url();
    if (!address.has_value())
        return false;
    auto& page = child->page();
    auto state = remote_state(*address, address->origin(), active.document->url(), active.document->origin());
    state.compositor_context_id = Web::CompositorContextId { child->id().local_id };
    page.update_remote_navigable(child->id(), move(state));
    page.content_navigable_completely_finished_loading(child->id());
    pump_requests();
    return true;
}

bool lb_deliver_frame(lb_span bytes)
{
    auto remote = remote_peer();
    if (!remote || remote->has_been_destroyed() || !bytes.data || !bytes.length || bytes.length > 4096)
        return false;
    auto source = remote->active_document_origin();
    if (!source.has_value() || source->is_same_origin(active.document->origin()))
        return false;
    SerializedTransferRecord payload;
    payload.serialized.data.append(bytes.data, bytes.length);
    active.root_navigable->deliver_posted_message_from_another_process({
        .serialize_with_transfer_result = move(payload),
        .target_origin = active.document->origin(),
        .source_origin = source.release_value(),
        .source_navigable_id = remote->id(),
    });
    pump_requests();
    return true;
}
