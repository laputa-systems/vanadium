/*
 * Local navigation adapted from Ladybird LibWebView/CanonicalNavigable.cpp
 * and NavigationParamsCreation.cpp and LibWeb/HTML/HistoryExecutor.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include <AK/HashMap.h>
#include <LibWeb/DOM/ShadowRoot.h>
#include <LibWeb/HTML/ApplyHistoryStep.h>
#include <LibWebCommon/HTML/BrowsingContext.h>
#include <LibWebCommon/HTML/ReplicatedNavigableState.h>

namespace {

using namespace Web::HTML;

// continue_navigation_at_population calls back synchronously before queuing the history step.
struct ChildPopulation {
    NavigationPopulationRequest request;
    CrossProcessId document;
    uint32_t serial;
};
Optional<ChildPopulation> child_request;
// Navigables outlive a document. Only a committed document can identify its own fetch.
HashMap<CrossProcessId, uint32_t> child_fetches;

bool start_child(TestPageClient& client, LocalNavigable& target, URL::URL const& url, Utf16String const& id, NavigationStartRequest start)
{
    auto document = target.active_document();
    if (child_request.has_value() || !active.document || !active.root_navigable
        || !active.root_navigable->is_top_level_traversable()
        || target.parent().ptr() != active.root_navigable.ptr() || target.has_been_destroyed()
        || !document || !document->is_initial_about_blank()
        || !document->origin().is_same_origin(active.document->origin())
        || !start.initiator_origin.is_same_origin(active.document->origin())
        || active.document->url().scheme() != "http"sv
        || start.history_handling != HistoryHandlingBehavior::Replace
        || start.source_snapshot_params.sandboxing_flags != SandboxingFlagSet {}
        || start.target_snapshot_params.sandboxing_flags != SandboxingFlagSet {}
        || !start.source_snapshot_params.source_policy_container.csp_list.is_empty()
        || !target.has_navigation_parked_for_population(id))
        return false;

    ByteBuffer body;
    uint32_t serial = 0;
    auto srcdoc = url_matches_about_srcdoc(url);
    if (srcdoc) {
        auto* source = start.document_resource.get_pointer<Utf16String>();
        if (!source || source->length_in_code_units() > (1u << 20) || url.fragment().has_value())
            return false;
        auto bytes = source->utf16_view().to_utf8();
        if (bytes.is_error() || bytes.value().bytes().size() > (1u << 20))
            return false;
        auto copy = ByteBuffer::copy(bytes.value().bytes());
        if (copy.is_error())
            return false;
        body = copy.release_value();
    } else if (start.document_resource.has<Empty>() && !url.origin().is_same_origin(active.document->origin())) {
        return start_remote_frame(target, url, id, start);
    } else if (!start.document_resource.has<Empty>() || !fetch_child_html(url, body, serial)) {
        return false;
    }
    auto request = create_navigation_population_request(target.id(), url, id, move(start), client.allocate_cross_process_id(), target.target_name());
    auto& state = request.history_entry.document_state;
    if (!srcdoc)
        state.origin = url.origin();
    if (!state.origin.has_value() || !state.origin->is_same_origin(active.document->origin()))
        return false;
    state.ever_populated = true;
    NavigationResponseDescriptor response;
    response.url_list.append(url);
    response.headers.append(HTTP::Header::isomorphic_encode("Content-Type"sv, "text/html;charset=utf-8"sv));
    response.encoded_body_size = response.decoded_body_size = body.size();
    response.body = move(body);
    auto child_document = client.allocate_cross_process_id();
    NavigationPopulation population {
        .navigable_id = target.id(),
        .navigation_id = id,
        .navigation_timing_type = request.navigation_timing_type,
        .history_handling = request.history_handling,
        .user_involvement = request.user_involvement,
        .document = NavigationDocument {
            .navigation_id = id,
            .initialization = {
                .document_id = child_document,
                .creation_url = url,
                .origin = *state.origin,
                .opener_policy = {},
                .permissions_policy = {},
                .internal_ancestor_origin_objects_list = { active.document->origin() },
                .container_document_origins = Web::DOM::ContainerDocumentOrigins { active.document->origin(), {} },
                .window = ReusedWindow { document->id() },
                .environment_id = document->relevant_settings_object().id(),
                .active_service_worker = {},
                .new_browsing_context_group_id = {},
                .referrer = active.document->url(),
                .navigation_cache_mode = {},
            },
            .response = move(response),
            .fetch_timing_info = {},
            .policy_container = srcdoc ? request.source_snapshot_params.source_policy_container : SerializedPolicyContainer {},
            .about_base_url = state.about_base_url,
            .content = NavigationResponseLoadsADocument { DocumentLoadingAlgorithm::HTML, "text/html"_string },
        },
    };
    child_request = ChildPopulation { move(request), child_document, serial };
    target.navigation_params_creation_started(id);
    target.continue_navigation_at_population(move(population));
    if (!child_request.has_value())
        return true;
    child_request.clear();
    return false;
}

void finish_child(TestPageClient& client, CrossProcessId operation, Web::FinalizeCrossDocumentNavigationHistoryOperationParameters const& update)
{
    if (!child_request.has_value() || update.javascript_url_history_entry.has_value()
        || update.navigable_id != child_request->request.navigable_id || child_request->request.navigation_id != update.navigation_id
        || !active.document || active.document->history()->index() > INT32_MAX) {
        client.navigation_rejected = true;
        return;
    }
    auto child = child_request.release_value();
    auto& request = child.request;
    auto entry = create_session_history_entry_descriptor(move(request.history_entry), static_cast<int>(active.document->history()->index()));
    auto ready = GC::create_function(client.heap(), GC::captures(client, operation, update.navigable_id, entry.document_state.id, entry.navigation_api_id, child.document, child.serial),
        [](auto& client, auto& operation, auto& target, auto& document_state, auto& api_id, auto& document, auto& serial, Optional<ChangingNavigableHistoryStepJobDisposition> disposition, bool update_only, Optional<NavigationSourceSnapshot>) {
            auto& executor = client.page().history_executor();
            auto navigable = client.page().navigable_with_id(target);
            auto* local = as_if<LocalNavigable>(navigable.ptr());
            auto current = local ? local->current_session_history_entry() : nullptr;
            SessionHistoryEntryIdentity identity { document_state, api_id };
            if (disposition != ChangingNavigableHistoryStepJobDisposition::Ready || update_only || !active.document
                || !current || session_history_entry_identity(*current) != identity) {
                client.navigation_rejected = true;
                executor.complete_ui_history_operation(operation, Empty {}, {});
                return;
            }
            auto history = active.document->history();
            auto applied = GC::create_function(client.heap(), GC::captures(client, operation, document, serial),
                [](auto& client, auto& operation, auto& document, auto& serial, Optional<HostedNavigableState> state, Optional<SessionHistoryEntryPersistedState>) {
                    if (!state.has_value())
                        client.navigation_rejected = true;
                    else if (serial)
                        child_fetches.set(document, serial);
                    client.page().history_executor().complete_ui_history_operation(operation, Empty {}, {});
                });
            executor.unload_displayed_document_and_apply_ui_changing_navigable_continuation(operation, target,
                identity, { history->length(), history->index() }, { create_session_history_entry_descriptor(*current) }, {}, false, applied);
        });
    client.page().history_executor().run_ui_changing_navigable_history_job(operation, update.navigable_id, move(entry),
        request.user_involvement, Web::Bindings::NavigationType::Replace, update.navigation_id, false, HistoryStepPopulation::None, ready);
}

}

bool lb_local_frames(lb_page* page, void* context, lb_local_frame visit)
{
    if (page != &active || !active.document || !active.root_navigable || !visit)
        return false;
    using Step = Web::TraversalDecision;
    auto result = active.document->for_each_shadow_including_descendant([&](Web::DOM::Node& node) {
        auto* container = as_if<Web::HTML::NavigableContainer>(node);
        if (!container)
            return Step::Continue;
        auto content = Web::HTML::content_navigable(*container);
        auto* local = as_if<Web::HTML::LocalNavigable>(content.ptr());
        if (!local || local->has_been_destroyed())
            return Step::Continue;
        auto document = local->active_document();
        if (!document || local->parent().ptr() != active.root_navigable.ptr()
            || !active.document->origin().is_same_origin(document->origin()))
            return Step::Break;
        uint32_t serial = 0;
        auto source = LB_BLANK_DOCUMENT;
        if (Web::HTML::url_matches_about_srcdoc(document->url())) {
            source = LB_INLINE_DOCUMENT;
        } else if (!document->is_initial_about_blank()) {
            source = LB_FETCHED_DOCUMENT;
            auto fetched = child_fetches.get(document->id());
            if (!fetched.has_value())
                return Step::Break;
            serial = *fetched;
        }
        auto label = local->target_name().utf16_view();
        if (label.is_empty() && container->id().has_value())
            label = container->id()->view();
        auto name = label.to_utf8();
        if (name.is_error())
            return Step::Break;
        auto bytes = name.value().bytes();
        return visit(context, local->id().local_id, source, serial, { bytes.data(), bytes.size() }) ? Step::Continue : Step::Break;
    });
    return result != Step::Break;
}
