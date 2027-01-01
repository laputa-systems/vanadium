/*
 * Page creation adapted from Ladybird Tests/LibWeb/TestInlineStyle.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "probe.h"
#include <AK/Array.h>
#include <AK/ScopeGuard.h>
#ifdef LB_MANUAL_TICK
#    include <LibGC/BlockDescriptor.h>
#    include <LibTextCodec/Decoder.h>
#    include <LibUnicode/Locale.h>
#    include <LibUnicode/TimeZone.h>
#    include <LibURL/Parser.h>
#    include <LibWeb/HTML/EventNames.h>
#    include <LibWeb/HTML/History.h>
#    include <LibWeb/HTML/HistoryExecutor.h>
#    include <LibWeb/HTML/Parser/HTMLParser.h>
#    include <LibWeb/HTML/Navigation.h>
#    include <LibWeb/Loader/ResourceLoader.h>
#    include <LibWebCommon/HTML/NavigationPopulationRequest.h>
#    include <LibWebCommon/HTML/UserNavigationInvolvement.h>
#endif
#ifdef LB_REQUESTS
#    include "requests.h"
#    include <LibFetch/Loader/LoaderConfig.h>
#    include <LibWebCommon/Loader/UserAgent.h>
#    include <LibWeb/CSS/StyleScope.h>
#    include <LibWeb/HTML/Scripting/Agent.h>
#    include <LibWeb/Platform/EventLoopPlugin.h>
#endif
#ifdef LB_PIXELS
#    include "raster.h"
#endif
#include <AK/ByteBuffer.h>
#include <Tests/LibWeb/TestPageClient.h>
#include <LibWeb/Page/EventHandler.h>
#ifdef LB_MANUAL_TICK
#    include "service.h"
#    include <LibURL/RustIntegration.h>
#    include <LibWeb/Bindings/WrapperWorld.h>
#    include <LibWeb/FileAPI/Blob.h>
#    include <LibWeb/FileAPI/BlobURLStore.h>
#    include <LibWebCommon/HTML/Scripting/SerializedEnvironmentSettingsObject.h>
#    include <LibWeb/HTML/Window.h>
#endif
#include <LibCore/EventLoop.h>
#include <LibGC/HeapRegion.h>
#include <LibGC/Root.h>
#include <LibGfx/Font/FontDatabase.h>
#include <LibWeb/Bindings/MainThreadVM.h>
#include <LibWeb/CSS/StyleEngineInput.h>
#include <LibWeb/HTML/DocumentState.h>
#include <LibWeb/HTML/HTMLDocument.h>
#ifdef LB_MANUAL_TICK
#    include <LibWeb/HTML/HTMLInputElement.h>
#endif
#include <LibWeb/HTML/LocalTraversableNavigable.h>
#include <LibWeb/HTML/Scripting/ClassicScript.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/SessionHistoryEntry.h>
#include <LibWeb/HTML/XMLSerializer.h>
#include <LibWebCommon/Page/EventResult.h>
#include <LibWebCommon/UIEvents/MouseButton.h>
#include <stdlib.h>
#include <string.h>

#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
#    include <LibWeb/DOM/Element.h>
#    include <LibWeb/DOM/RustFFI.h>
#    include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#    include <LibWeb/Layout/Node.h>
#    include <LibWeb/Layout/NodeArena.h>
#    include <LibWeb/Layout/RenderDocument.h>
#    include <LibWeb/Painting/BoxViews.h>
#    include <LibWeb/Painting/BoxModelMetrics.h>
#    include <LibWebCommon/Page/InputEvent.h>
#    include <math.h>
extern "C" void lb_begin_loading(Web::DOM::Document&);
extern "C" int lb_bind_node(Web::DOM::Node const&, uint64_t);
extern "C" bool lb_set_document_referrer(Web::DOM::Document const&, uint8_t const*, size_t);
extern "C" bool lb_text_rects(Web::DOM::Node const&, uint32_t, void*, lb_rect_sink);
extern "C" bool lb_element_rects(Web::DOM::Node const&, void*, lb_rect_sink);
extern "C" bool lb_query_selector(Web::DOM::Node const&, uint16_t const*, size_t, Web::DOM::Node const**);
extern "C" int lb_read_script(Web::HTML::ClassicScript&, uint64_t, lb_invocation const*, void*, lb_emit);
extern "C" bool lb_drop_object(uint64_t);
extern "C" bool lb_extension_script(Web::HTML::ClassicScript&, uint8_t);
extern "C" bool lb_dispatch_lock_notice(uint32_t, bool);
extern "C" bool lb_dispatch_extension(uint8_t, uint32_t, uint32_t, uint8_t const*, size_t, bool, uint8_t);
extern "C" int lb_read_awaited(uint64_t, void*, lb_emit);
extern "C" bool lb_release_awaited(uint64_t);
#endif

enum class World : uint8_t { Empty, Extension, Inspector };

struct lb_page {
    Array<World, 32> worlds {};
    GC::Root<Web::HTML::LocalNavigable> root_navigable;
    GC::Root<Web::DOM::Document> document;
    bool close_reported { false };
    bool primary_down { false };
    unsigned width { LB_WIDTH };
    unsigned height { LB_HEIGHT };
};

static lb_page active;
static bool initialized;
static bool opened;
#ifdef LB_REQUESTS
static bool dedicated_agent;
static bool address_configured;
#endif

#ifdef LB_MANUAL_TICK
#    include "remote.h"
#    include "local-child.h"

namespace {

// LibWeb/HTML/EventLoop/EventLoop.cpp forwards the original event after
// the hit test translates its position into the remote viewport.
int forward_input(Web::RemoteInputEventTarget const& target, lb_frame_point* point)
{
    if (!point || !lb_has_remote_frame() || target.navigable_id != *remote_child)
        return 2;
    auto position = active.document->page().css_to_device_point(target.position);
    auto x = position.x().value();
    auto y = position.y().value();
    if (x < 0 || y < 0)
        return 2;
    *point = { static_cast<uint32_t>(x), static_cast<uint32_t>(y) };
    return 3;
}

struct PageNavigation {
    Utf16String id;
    String reference;
    lb_navigation_mode mode;
};

struct LocalDownload {
    String address;
    ByteString name;
    GC::Root<Web::FileAPI::Blob> blob;
};

Vector<LocalDownload> downloads;
Optional<PageNavigation> page_navigation;
struct FragmentChange {
    String address;
    lb_navigation_mode mode;
};
Vector<FragmentChange> fragment_changes;

bool queue_navigation(LocalNavigable& target, URL::URL const& url, Utf16String const& id, NavigationStartRequest const& start)
{
    using Policy = Web::ReferrerPolicy::ReferrerPolicy;
    using NavigationType = Web::ContentSecurityPolicy::Directives::NavigationType;
    if (!active.document || !active.root_navigable || !active.root_navigable->is_top_level_traversable()
        || &target != active.root_navigable.ptr()
        || target.has_been_destroyed() || target.active_document().ptr() != active.document.ptr()
        || !target.has_navigation_parked_for_population(id)
        || !start.document_resource.has<Empty>()
        || (start.user_involvement != UserNavigationInvolvement::None && start.user_involvement != UserNavigationInvolvement::Activation)
        || (start.csp_navigation_type != NavigationType::Other && start.csp_navigation_type != NavigationType::FormSubmission)
        || start.source_snapshot_params.sandboxing_flags != SandboxingFlagSet {}
        || start.target_snapshot_params.sandboxing_flags != SandboxingFlagSet {}
        || !start.source_snapshot_params.source_policy_container.csp_list.is_empty()
        || start.source_snapshot_params.source_policy_container.referrer_policy != Policy::StrictOriginWhenCrossOrigin
        || (start.request_referrer_policy != Policy::EmptyString && start.request_referrer_policy != Policy::StrictOriginWhenCrossOrigin)
        || url.scheme() != active.document->url().scheme()
        || (url.scheme() != "http"sv && url.scheme() != "https"sv)
        || !start.initiator_origin.is_same_origin(active.document->origin())
        || url.includes_credentials() || url.fragment().has_value())
        return false;
    auto same_origin = url.origin().is_same_origin(active.document->origin());
    if (!same_origin && (url.scheme() != "http"sv || start.user_involvement != UserNavigationInvolvement::None
        || start.csp_navigation_type != NavigationType::Other))
        return false;
    auto path = url.serialize_path();
    auto query = url.query();
    if (!path.starts_with('/') || path.contains("//"sv) || path.length() > 4096 || (query.has_value() && query->length() >= 4096 - path.length()))
        return false;
    if (!start.checked_if_unloading_is_canceled
        && (!beforeunload_in_frame_tree(target) || target.ongoing_navigation() != id || !target.has_navigation_parked_for_population(id)))
        return false;
    auto replace = start.history_handling == HistoryHandlingBehavior::Replace;
    if (!same_origin) {
        auto host = url.serialized_host();
        if ((host != "127.0.0.1"sv && host != "localhost"sv) || url.serialize().bytes().size() > 4096)
            return false;
        page_navigation = PageNavigation { id, url.serialize(), replace ? LB_NAVIGATION_URL_REPLACE : LB_NAVIGATION_URL_PUSH };
        return true;
    }
    auto reference = query.has_value() ? String::formatted("{}?{}", path, *query) : String::from_utf8(path);
    if (reference.is_error())
        return false;
    page_navigation = PageNavigation { id, reference.release_value(), replace ? LB_NAVIGATION_REPLACE : LB_NAVIGATION_PUSH };
    return true;
}

}

int lb_take_navigation(lb_page* page, uint32_t* mode, uint8_t* path, size_t capacity, size_t* written)
{
    if (!is_open_page(page) || !mode || !path || !written)
        return 1;
    *mode = LB_NAVIGATION_NONE;
    *written = 0;
    if (!fragment_changes.is_empty()) {
        auto const& change = fragment_changes.first();
        *written = change.address.bytes().size();
        if (*written > capacity)
            return 3;
        memcpy(path, change.address.bytes().data(), *written);
        *mode = change.mode;
        fragment_changes.remove(0);
        return 0;
    }
    if (!page_navigation.has_value())
        return 0;
    auto& target = *page->root_navigable;
    if (!target.has_navigation_parked_for_population(page_navigation->id) || target.ongoing_navigation() != page_navigation->id) {
        page_navigation.clear();
        return 0;
    }
    *written = page_navigation->reference.bytes().size();
    if (*written > capacity)
        return 3;
    auto request = page_navigation.release_value();
    memcpy(path, request.reference.bytes().data(), *written);
    *mode = request.mode;
    target.navigation_ended(request.id);
    return 0;
}

void TestPageClient::page_did_request_hyperlink_download(Web::HTML::SerializedEnvironmentSettingsObject const& settings,
    URL::URL const& url, Optional<ByteString> const& name, Web::ReferrerPolicy::ReferrerPolicy)
{
    if (!active.document || !name.has_value() || name->is_empty() || name->length() > 255 || downloads.size() >= 8
        || url.scheme() != "blob"sv
        || (active.document->url().scheme() != "http"sv && active.document->url().scheme() != "https"sv)
        || active.document->relevant_settings_object().id() != settings.id)
        return;
    auto entry = Web::FileAPI::local_blob_url_entry(url);
    if (!entry.has_value() || entry->environment->id() != settings.id || !entry->object.has<GC::Ref<Web::FileAPI::Blob>>())
        return;
    auto address = url.serialize();
    auto blob = entry->object.get<GC::Ref<Web::FileAPI::Blob>>();
    size_t remaining = 16 * 1024 * 1024;
    for (auto const& pending : downloads)
        remaining -= pending.blob->size();
    if (blob->size() > remaining || address.bytes().size() > 2048)
        return;
    downloads.append(LocalDownload { move(address), *name, blob });
}

bool lb_read_extension_blob(lb_page* page, lb_span address, void* context, lb_resource_sink copy)
{
    if (!is_open_page(page) || !address.data || !address.length || address.length > 2048 || !copy
        || page->document->url().scheme() != "chrome-extension"sv)
        return false;
    StringView input { address.data, address.length };
    auto url = URL::Parser::basic_parse(input);
    if (!url.has_value() || url->scheme() != "blob"sv || url->fragment().has_value() || url->serialize() != input)
        return false;
    auto entry = Web::FileAPI::local_blob_url_entry(*url);
    if (!entry.has_value() || entry->environment->id() != page->document->relevant_settings_object().id()
        || !entry->object.has<GC::Ref<Web::FileAPI::Blob>>())
        return false;
    auto blob = entry->object.get<GC::Ref<Web::FileAPI::Blob>>();
    if (blob->size() > 16 * 1024 * 1024)
        return false;
    auto bytes = blob->raw_bytes();
    return copy(context, bytes.data(), bytes.size());
}

bool lb_take_download(lb_page* page, void* context, lb_download_sink emit)
{
    if (!is_open_page(page) || downloads.is_empty() || !emit)
        return false;
    auto download = downloads.take_first();
    auto url = download.address.bytes();
    auto name = download.name.bytes();
    auto body = download.blob->raw_bytes();
    emit(context, { url.data(), url.size() }, { name.data(), name.size() }, { body.data(), body.size() });
    return true;
}

void TestPageClient::page_did_schedule_service_worker_job(Web::ServiceWorker::ServiceWorkerJobRequest const& request, JobReply reply)
{
    schedule_service(active.document.ptr(), request, move(reply));
}

void TestPageClient::page_did_request_service_worker_ready(Web::HTML::EnvironmentId const& client, URL::URL const& url, ReadyReply reply)
{
    if (active.document && active.document->relevant_settings_object().id() == client)
        await_service(client, url, move(reply));
}

void TestPageClient::page_did_request_service_worker_claim(Function<void(IPC::ReplyOr<bool>)> reply)
{
    reply(claim_service_client());
}

void TestPageClient::request_navigation_start(Web::HTML::LocalNavigable& target, URL::URL const& url, Utf16String id, Optional<Web::HTML::NavigationStartRequest> start)
{
    // LibWeb announces a javascript: URL without a start request and runs the script itself.
    // Any document it produces still has to pass through page_did_request_history_operation.
    if (!start.has_value() && url.scheme() == "javascript"sv)
        return;
    if (start.has_value() && queue_navigation(target, url, id, *start))
        return;
    if (start.has_value() && start_child(*this, target, url, id, start.release_value()))
        return;
    navigation_rejected = true;
    target.navigation_ended(id);
}

void TestPageClient::page_did_request_history_operation(Web::HTML::CrossProcessId id, Web::HistoryOperationParameters parameters)
{
    if (auto* reload = parameters.get_pointer<Web::ReloadHistoryOperationParameters>()) {
        if (!frame_sink || !active.root_navigable || active.root_navigable->is_top_level_traversable()
            || active.root_navigable->has_been_destroyed() || active.root_navigable->id() != reload->navigable_id
            || reload->navigation_api_state.has_value() || reload->user_involvement != Web::HTML::UserNavigationInvolvement::None
            || !frame_sink(LB_FRAME_RELOAD, {}, 0, 0))
            navigation_rejected = true;
        return;
    }
    if (auto* child = parameters.get_pointer<Web::FinalizeCrossDocumentNavigationHistoryOperationParameters>()) {
        finish_child(*this, id, *child);
        return;
    }
    auto* update = parameters.get_pointer<Web::FinalizeSameDocumentNavigationHistoryOperationParameters>();
    if (!update || !active.root_navigable || !active.document) {
        navigation_rejected = true;
        return;
    }

    auto navigable = page().navigable_with_id(update->navigable_id);
    auto* local = as_if<Web::HTML::LocalNavigable>(navigable.ptr());
    auto document = local ? local->active_document() : nullptr;
    bool const top = local && local->is_top_level_traversable() && local == active.root_navigable.ptr();
    if (!document || document->id() != update->document_id
        || (top && document.ptr() != active.document.ptr())
        || (!top && (update->history_handling != Web::HTML::HistoryHandlingBehavior::Replace
            || !document->origin().is_same_origin(active.document->origin())))) {
        navigation_rejected = true;
        return;
    }

    // The initial about:blank update replaces a child's entry without pushing a joint history step.
    auto entry = local->active_session_history_entry();
    auto history = active.document->history();
    if (!entry || entry != document->latest_entry() || history->index() > INT32_MAX) {
        navigation_rejected = true;
    } else {
        entry->set_step(static_cast<int>(history->index()));
        local->set_current_session_history_entry(entry);
        if (top)
            as<Web::HTML::LocalTraversableNavigable>(*active.root_navigable).set_session_history_entry_count(history->length());
        if (top && update->kind == Web::SameDocumentNavigationKind::Fragment
            && update->user_involvement != Web::HTML::UserNavigationInvolvement::BrowserUI) {
            auto address = entry->url().serialize();
            if (fragment_changes.size() >= 50 || address.bytes().size() > 4096 || !entry->url().fragment().has_value())
                navigation_rejected = true;
            else
                fragment_changes.append(FragmentChange { move(address), update->history_handling == Web::HTML::HistoryHandlingBehavior::Replace ? LB_FRAGMENT_REPLACE : LB_FRAGMENT_PUSH });
        }
    }
    page().history_executor().complete_ui_history_operation(id, Empty {}, {});
}
#endif

static int initialize_process()
{
#ifdef LB_MANUAL_TICK
    if (!GC::g_block_descriptors)
        return 1;
#endif
    if (initialized || !gc_card_table || setenv("LIBJS_JIT", "off", 1) || setenv("LIBWASM_JIT", "off", 1)
        || setenv("LIBGC_MARKER_THREADS", "1", 1) || setenv("LIBWEB_STYLE_THREADS", "1", 1))
        return 1;
    initialized = true;
    static Core::EventLoop loop;
    Gfx::FontDatabase::install_fonts_of_this_process(StringView(LB_FONT_URI, sizeof(LB_FONT_URI) - 1));
    install_font_plugin();
    return 0;
}

#ifdef LB_MANUAL_TICK
static int initialize_worker(Web::HTML::AgentType kind)
{
    if (initialize_process())
        return 1;
    Web::Platform::EventLoopPlugin::install(*new Web::Platform::EventLoopPlugin);
    Web::Bindings::initialize_agent(kind);
    Web::ResourceLoader::initialize(GC::Heap::the());
    auto client = GC::Heap::the().allocate<TestPageClient>();
    auto page = Web::Page::create(client);
    client->m_page = page.ptr();
    install_dedicated_page(*page);
    dedicated_agent = true;
    install_requests();
    return 0;
}

int lb_initialize_dedicated()
{
    return initialize_worker(Web::HTML::AgentType::DedicatedWorker);
}

int lb_initialize_service()
{
    return initialize_worker(Web::HTML::AgentType::ServiceWorker);
}
#endif

static int initialize_page(bool subframe)
{
    if (initialize_process())
        return 1;
#ifdef LB_REQUESTS
    // create_a_window_for_testing leaves a realm on the execution stack.
    // A real event loop needs an empty stack at its microtask checkpoints.
    Web::Platform::EventLoopPlugin::install(*new Web::Platform::EventLoopPlugin);
    Web::Bindings::initialize_agent(Web::HTML::AgentType::SimilarOriginWindow);
#else
    (void)Web::Bindings::create_a_window_for_testing();
#endif
#ifdef LB_MANUAL_TICK
    Web::ResourceLoader::initialize(GC::Heap::the());
    Web::CSS::StyleScope::prepare_user_agent_rules_before_any_document();
#endif
    auto client = GC::Heap::the().allocate<TestPageClient>();
    auto page = Web::Page::create(client);
    client->m_page = page.ptr();
#ifdef LB_MANUAL_TICK
    page->set_system_visibility_state(Web::HTML::VisibilityState::Visible);
    page->set_is_webdriver_active(true);
    if (subframe)
        active.root_navigable = begin_frame(page);
#endif
    if (!subframe) {
        auto traversable = Web::HTML::LocalTraversableNavigable::create_a_new_top_level_traversable(page, nullptr, {});
        page->set_top_level_traversable(traversable);
        active.root_navigable = *traversable;
    }
    active.root_navigable->set_viewport_size({ LB_WIDTH, LB_HEIGHT });
    auto document = active.root_navigable->active_document();
    if (!document)
        return 1;

#ifdef LB_REQUESTS
    install_requests();
    // Both namespace sheets require OS entropy on first publication.
    document->require_namespace_style_sheet(Web::CSS::NamespaceStyleSheets::SVG);
    document->require_namespace_style_sheet(Web::CSS::NamespaceStyleSheets::MathML);
#endif
    Web::CSS::prepare_non_author_stylesheets(*document);
    document->update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    // Resolve the document bindings and create the window's interaction
    // counter before input. Its initial interaction ID needs OS entropy.
    auto script = Web::HTML::ClassicScript::create("startup.js"sv,
        "void document; if (performance.interactionCount !== 0) throw Error('initial interaction count');"_utf16,
        document->relevant_settings_object(), document->url());
    if (!script->run())
        return 1;
#ifdef LB_LOCAL_PIXELS
    // The first recording starts the paint thread. Finish startup before
    // the host applies the page filter and supplies its document.
    auto pixels = ByteBuffer::create_uninitialized(LB_WIDTH * LB_HEIGHT * 4);
    if (pixels.is_error() || !rasterize(*document, pixels.value().data()))
        return 1;
#endif
    active.document = document;
    return 0;
}

int lb_initialize()
{
    return initialize_page(false);
}

#ifdef LB_MANUAL_TICK
int lb_initialize_frame()
{
    return initialize_page(true);
}
#endif

static constexpr size_t max_script_units = 1u << 19;
static constexpr size_t max_preloads = 128;

static Optional<Utf16String> script_source(lb_span source, size_t remaining)
{
    if (!source.data || source.length > remaining * 3)
        return {};
    auto input = Utf16String::from_well_formed_utf8(StringView(source.data, source.length));
    if (!input.has_value() || input->length_in_code_units() > remaining)
        return {};
    return input;
}

#ifdef LB_MANUAL_TICK
// LibWeb/WebExtensions/ContentScripts.cpp selects an extension's world
// through the Rust bindings. Content scripts use the page's origin here.
extern "C" GC::Cell* web_bindings_realm_of_wrapper_world_for_window(Web::Bindings::Wrappable*, GC::ForeignCell&);
extern "C" bool web_bindings_wrapper_world_origin_is_decided(GC::ForeignCell&);
extern "C" void web_bindings_decide_wrapper_world_origin(GC::ForeignCell&, URL::FFI::FfiOrigin const*);

static GC::Ptr<GC::Cell> isolated_realm(Web::DOM::Document& document, uint8_t slot)
{
    auto& world = Web::Bindings::extension_world(Utf16String::formatted("isolated/{}", slot));
    if (!web_bindings_wrapper_world_origin_is_decided(world))
        web_bindings_decide_wrapper_world_origin(world, nullptr);
    return web_bindings_realm_of_wrapper_world_for_window(document.window().ptr(), world);
}

bool lb_create_world(lb_page* page, uint8_t slot)
{
    if (!is_open_page(page) || !slot || slot > page->worlds.size() || page->worlds[slot - 1] != World::Empty)
        return false;
    if (!isolated_realm(*page->document, slot))
        return false;
    page->worlds[slot - 1] = World::Inspector;
    return true;
}
#endif

static bool execute_script(Web::DOM::Document& document, Utf16String source, uint8_t slot = 0, bool first_preload = false)
{
    GC::Ptr<GC::Cell> realm;
#ifdef LB_MANUAL_TICK
    if (slot && slot != LB_EXTERNAL_WORLD) {
        first_preload = active.worlds[slot - 1] == World::Empty;
        active.worlds[slot - 1] = World::Extension;
        realm = isolated_realm(document, slot);
        VERIFY(realm);
    }
#else
    VERIFY(!slot);
#endif
    auto script = Web::HTML::ClassicScript::create("injected.js"sv, move(source),
        document.relevant_settings_object(), document.url(), 1, Web::HTML::ClassicScript::MutedErrors::No,
        Web::HTML::ScriptRegistry::IsInlineSource::No, realm);
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    if (first_preload && (slot || document.url().scheme() == "chrome-extension"sv)) {
        Web::HTML::TemporaryExecutionContext execution { document.relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        return lb_extension_script(*script, slot);
    }
#else
    (void)first_preload;
#endif
    return script->run();
}

int lb_execute(lb_page* page, lb_span source)
{
    if (page != &active || !opened || !active.document)
        return 1;
    auto input = script_source(source, max_script_units);
    if (!input.has_value())
        return 1;
    return execute_script(*page->document, input.release_value()) ? 0 : 2;
}

lb_page* lb_open(uint8_t const* html, size_t length)
{
    return lb_open_with_scripts(html, length, nullptr, 0);
}

lb_page* lb_open_with_scripts(uint8_t const* html, size_t length, lb_preload const* scripts, size_t count)
{
    return lb_open_encoded(html, length, scripts, count, LB_UTF8);
}

lb_page* lb_open_encoded(uint8_t const* html, size_t length, lb_preload const* scripts, size_t count, uint8_t encoding)
{
    if (!active.document || opened || !html || length > (1u << 20) || count > max_preloads || (count && !scripts))
        return nullptr;
    Optional<Utf16String> input;
    Optional<Utf16String> label;
    if (encoding == LB_UTF8) {
        input = Utf16String::from_well_formed_utf8(StringView(html, length));
        if (!input.has_value())
            return nullptr;
#ifdef LB_MANUAL_TICK
    } else {
        switch (encoding) {
        case LB_WINDOWS_1250:
            label = "windows-1250"_utf16;
            break;
        case LB_ISO_8859_15:
            label = "ISO-8859-15"_utf16;
            break;
        case LB_WINDOWS_1252:
            label = "windows-1252"_utf16;
            break;
        default:
            return nullptr;
        }
        auto decoder = TextCodec::decoder_for(label.value());
        if (!decoder.has_value())
            return nullptr;
        auto decoded = decoder->to_utf16({ html, length });
        if (decoded.is_error())
            return nullptr;
        input = decoded.release_value();
#else
    } else {
        return nullptr;
#endif
    }
    Vector<Utf16String, max_preloads> preloads;
    auto remaining = max_script_units;
    for (size_t i = 0; i < count; ++i) {
#ifdef LB_MANUAL_TICK
        if (scripts[i].world == LB_EXTERNAL_WORLD) {
#    if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
            auto scheme = active.document->url().scheme();
            if (i || (scheme != "http"sv && scheme != "https"sv))
                return nullptr;
#    else
            return nullptr;
#    endif
        } else if (scripts[i].world > active.worlds.size())
#else
        if (scripts[i].world)
#endif
            return nullptr;
        auto source = script_source(scripts[i].source, remaining);
        if (!source.has_value())
            return nullptr;
        remaining -= source->length_in_code_units();
        preloads.append(source.release_value());
    }
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    auto entry = active.root_navigable->active_session_history_entry();
    if (address_configured && (!entry || !entry->document_state()))
        return nullptr;
#endif
    opened = true;
    if (label.has_value())
        active.document->set_encoding(label);
    active.document->remove_all_children();
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    if (address_configured) {
        entry->set_url(active.document->url());
        entry->document_state()->set_origin(active.document->origin());
        active.document->set_latest_entry(entry);
        active.document->set_is_initial_about_blank(false);
        if (active.root_navigable->is_top_level_traversable())
            as<Web::HTML::LocalTraversableNavigable>(*active.root_navigable).reset_session_history_for_testing();
        lb_begin_loading(*active.document);
    }
#endif
    for (size_t i = 0; i < count; ++i) {
        auto ok = execute_script(*active.document, move(preloads[i]), scripts[i].world, i == 0);
        if (!ok && scripts[i].world == LB_EXTERNAL_WORLD)
            return nullptr;
    }
#ifdef LB_MANUAL_TICK
    if (label.has_value()) {
        // parse_html_from_a_string always supplies UTF-8 to the parser.
        auto& document = *active.document;
        document.set_document_type(Web::DOM::Document::Type::HTML);
        auto mode = document.is_scripting_enabled() ? Web::HTML::ParserScriptingMode::Normal : Web::HTML::ParserScriptingMode::Disabled;
        auto parser = Web::HTML::HTMLParser::create_for_decoded_string(document, input.value(), mode, label.value());
        parser->set_allow_declarative_shadow_roots(document.allow_declarative_shadow_roots());
        parser->run_and_record_source();
    } else
#endif
        active.document->parse_html_from_a_string(input.value());
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    pump_requests(true);
#endif
    active.document->update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    // Layout can enqueue CSS image fetches. The browser accepts them only during Commit.
    pump_requests(true);
#endif
#ifdef LB_REQUESTS
    finish_parser_requests();
#endif
    return &active;
}

static int copy_result(Optional<Utf16String> const& result, uint8_t* output, size_t capacity, size_t* written)
{
    if (!result.has_value())
        return 2;
    auto text = result->to_well_formed_utf8();
    *written = text.bytes().size();
    if (*written > capacity)
        return 3;
    if (*written)
        memcpy(output, text.bytes().data(), *written);
    return 0;
}

int lb_eval(lb_page* page, uint8_t const* source, size_t length, uint8_t* output, size_t capacity, size_t* written)
{
    if (!written)
        return 1;
    *written = 0;
    if (page != &active || !opened || !active.document || !source || length > (1u << 20) || !output)
        return 1;
    auto input = Utf16String::from_well_formed_utf8(StringView(source, length));
    if (!input.has_value())
        return 1;
    auto& document = *page->document;
    auto script = Web::HTML::ClassicScript::create("probe.js"sv, input.release_value(),
        document.relevant_settings_object(), document.url());
    auto result = script->run_for_string_result();
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    return copy_result(result, output, capacity, written);
}

#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
static int inspect_script(lb_page* page, uint64_t id, uint8_t const* source, size_t length, void* context, lb_emit emit, lb_invocation const* invocation = nullptr, GC::Ptr<GC::Cell> realm = {})
{
    if (!is_open_page(page) || !source || length > (1u << 20) || !emit)
        return 1;
    auto input = Utf16String::from_well_formed_utf8(StringView(source, length));
    if (!input.has_value())
        return 1;
    auto& document = *page->document;
    auto code = input.release_value();
    if (invocation && invocation->operation != LB_RETAIN)
        code = Utf16String::formatted("({}\n)", code);
    auto script = Web::HTML::ClassicScript::create("evaluate.js"sv, move(code),
        document.relevant_settings_object(), document.url(), 1, Web::HTML::ClassicScript::MutedErrors::No,
        Web::HTML::ScriptRegistry::IsInlineSource::No, realm);
    int status;
    if (id) {
        // LibJS needs a current realm when the host handles an already rejected Promise.
        Web::HTML::TemporaryExecutionContext execution { document.relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        status = lb_read_script(*script, id, invocation, context, emit);
        if (status == 6)
            return status;
    } else {
        status = lb_read_script(*script, id, nullptr, context, emit);
    }
    pump_requests();
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    return status;
}

int lb_inspect(lb_page* page, uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    return inspect_script(page, 0, source, length, context, emit);
}

#ifdef LB_MANUAL_TICK
bool lb_install_extension(lb_page* page, uint8_t slot, lb_span source)
{
    if (!is_open_page(page) || !slot || slot > page->worlds.size() || page->worlds[slot - 1] != World::Empty)
        return false;
    auto input = script_source(source, max_script_units);
    return input.has_value() && execute_script(*page->document, input.release_value(), slot);
}

static int inspect_world(lb_page* page, uint8_t slot, World kind, uint64_t id, uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    if (!is_open_page(page) || !slot || slot > page->worlds.size() || page->worlds[slot - 1] != kind)
        return 1;
    auto realm = isolated_realm(*page->document, slot);
    if (!realm)
        return 1;
    return inspect_script(page, id, source, length, context, emit, nullptr, realm);
}

int lb_inspect_world(lb_page* page, uint8_t slot, uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    return inspect_world(page, slot, World::Inspector, 0, source, length, context, emit);
}

int lb_inspect_extension(lb_page* page, uint8_t slot, uint64_t id, uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    return id ? inspect_world(page, slot, World::Extension, id, source, length, context, emit) : 1;
}
#endif

int lb_inspect_object(lb_page* page, uint64_t id, uint8_t const* source, size_t length, lb_invocation const* invocation, void* context, lb_emit emit)
{
    if (!id || !invocation || invocation->count > 64 || (invocation->count && !invocation->arguments))
        return 1;
    return inspect_script(page, id, source, length, context, emit, invocation);
}

bool lb_release_object(lb_page* page, uint64_t id)
{
    return is_open_page(page) && id && lb_drop_object(id);
}

int lb_await(lb_page* page, uint64_t id, uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    return id ? inspect_script(page, id, source, length, context, emit) : 1;
}

int lb_poll_awaited(lb_page* page, uint64_t id, void* context, lb_emit emit)
{
    return is_open_page(page) && id && emit ? lb_read_awaited(id, context, emit) : 1;
}

bool lb_cancel_awaited(lb_page* page, uint64_t id)
{
    return is_open_page(page) && id && lb_release_awaited(id);
}

int lb_viewport(lb_page* page, uint32_t width, uint32_t height, lb_metrics* metrics)
{
    if (!is_open_page(page) || !metrics || !width || !height || static_cast<uint64_t>(width) * height > 2097152)
        return 1;
    auto& document = *page->document;
    auto& view = *page->root_navigable;
    auto previous_size = view.viewport_size();
    auto previous_offset = view.viewport_scroll_offset();
    ArmedScopeGuard restore = [&] {
        view.set_viewport_size(previous_size);
        document.update_layout(Web::DOM::UpdateLayoutReason::ProcessScreenshot);
        view.store_viewport_scroll_offset(document, previous_offset);
    };
    unsigned client_width = width;
    unsigned client_height = height;
    bool reuse_gutters = width == page->width && height == page->height;
    if (reuse_gutters) {
        client_width = previous_size.width().to_int();
        client_height = previous_size.height().to_int();
    }

    // web-protocol reserves classic gutters. Retry from the outer size
    // once if a previous gutter no longer has overflow to accommodate.
    for (;;) {
        if (!client_width || !client_height)
            return 2;
        view.set_viewport_size({ static_cast<int>(client_width), static_cast<int>(client_height) });
        Web::Layout::ForcedReadScope read { document };
        document.update_layout(Web::DOM::UpdateLayoutReason::ProcessScreenshot);
        auto const* root = document.layout_node(read);
        if (!root || !document.has_committed_viewport_box())
            return 2;
        auto overflow = Web::Painting::scrollable_overflow_rect(*root);
        if (!overflow.has_value())
            return 2;
        auto rect = document.page().enclosing_device_rect(*overflow);
        auto content_width = max(client_width, static_cast<unsigned>(rect.width().value()));
        auto content_height = max(client_height, static_cast<unsigned>(rect.height().value()));
        if (reuse_gutters && ((client_width < width && content_height == client_height)
            || (client_height < height && content_width == client_width))) {
            reuse_gutters = false;
            client_width = width;
            client_height = height;
            continue;
        }
        reuse_gutters = false;
        if (content_height > client_height && client_width == width) {
            client_width = width > 15 ? width - 15 : 0;
            continue;
        }
        if (content_width > client_width && client_height == height) {
            client_height = height > 15 ? height - 15 : 0;
            continue;
        }
        auto offset = view.viewport_scroll_offset();
        if (offset.x() < 0 || offset.y() < 0 || content_width > 16000000 || content_height > 16000000)
            return 2;
        *metrics = { client_width, client_height, content_width, content_height,
            static_cast<unsigned>(offset.x().to_int()), static_cast<unsigned>(offset.y().to_int()) };
        page->width = width;
        page->height = height;
        restore.disarm();
        return 0;
    }
}

static Web::DOM::Node* node_at(Web::DOM::Document& document, uint32_t index)
{
    Web::DOM::Node* node = &document;
    for (uint32_t i = 0; node && i < index; ++i)
        node = node->next_in_pre_order();
    return node;
}

#ifdef LB_MANUAL_TICK
int lb_resolve_node(lb_page* page, uint32_t index, uint64_t id)
{
    if (!is_open_page(page) || !id)
        return 1;
    auto& document = *page->document;
    auto* node = node_at(document, index);
    if (!node)
        return 2;
    Web::HTML::TemporaryExecutionContext execution { document.relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_bind_node(*node, id);
}

int lb_select_file(lb_page* page, int64_t node_id, lb_span name, lb_span body)
{
    if (!is_open_page(page) || !name.data || !name.length || name.length > 255
        || (body.length && !body.data) || body.length > (1u << 20))
        return 1;
    auto* node = Web::DOM::Node::from_unique_id(Web::UniqueNodeID { node_id });
    if (!node || &node->document() != &*page->document || !node->is_connected() || !node->is_html_input_element())
        return 2;
    auto& input = as<Web::HTML::HTMLInputElement>(*node);
    if (Web::HTML::input_type_state(input) != Web::HTML::InputTypeState::FileUpload)
        return 2;
    auto filename = Utf16String::from_well_formed_utf8(StringView(name.data, name.length));
    auto bytes = ByteBuffer::copy({ body.data, body.length });
    if (!filename.has_value() || bytes.is_error())
        return 1;
    Web::HTML::SelectedFile file { filename.release_value(), bytes.release_value() };
    Web::HTML::input_did_select_files(input, { &file, 1 });
    return 0;
}
#endif

int lb_query(lb_page* page, uint32_t scope, uint16_t const* selector, size_t length, uint32_t* index)
{
    if (!is_open_page(page) || !selector || !index || length > 65536)
        return 1;
    *index = 0;
    auto& document = *page->document;
    auto* start = node_at(document, scope);
    if (!start || (scope && !is<Web::DOM::Element>(*start)))
        return 2;
    Web::DOM::Node const* selected = nullptr;
    if (!lb_query_selector(*start, selector, length, &selected))
        return 2;
    if (!selected)
        return 0;
    uint32_t position = 0;
    for (Web::DOM::Node* node = &document; node; node = node->next_in_pre_order()) {
        if (node == selected) {
            *index = position;
            return 0;
        }
        if (position == UINT32_MAX)
            return 2;
        ++position;
    }
    return 2;
}

int lb_fragments(lb_page* page, uint32_t index, void* context, lb_rect_sink emit)
{
    if (!is_open_page(page) || !index || !emit)
        return 1;
    auto* node = node_at(*page->document, index);
    if (!node)
        return 2;
    if (is<Web::DOM::Element>(*node))
        return lb_element_rects(*node, context, emit) ? 0 : 3;
    if (!node->is_text() || node->length() > UINT32_MAX)
        return 2;
    return lb_text_rects(*node, node->length(), context, emit) ? 0 : 3;
}

int lb_boxes(lb_page* page, void* context, lb_box_sink emit)
{
    if (!is_open_page(page) || !emit)
        return 1;
    auto& document = *page->document;
    Web::Layout::ForcedReadScope read { document };
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    uint32_t index = 0;
    for (Web::DOM::Node* node = &document; node; node = node->next_in_pre_order(), ++index) {
        if (!is<Web::DOM::Element>(*node))
            continue;
        auto* layout = node->layout_node(read);
        if (!layout || !Web::Painting::has_committed_box(*layout))
            continue;
        auto viewport = [&](Web::CSSPixelRect const& box) -> lb_rect {
            auto rect = Web::Painting::rect_to_viewport(*layout, box, Web::Layout::RustFFI::ViewportSpace::VisualViewport);
            return { rect.x().to_double(), rect.y().to_double(), rect.width().to_double(), rect.height().to_double() };
        };
        auto expand = [](Web::CSSPixelRect const& rect, Web::Painting::PixelBox const& edges) -> Web::CSSPixelRect {
            return { rect.x() - edges.left, rect.y() - edges.top,
                max(Web::CSSPixels {}, rect.width() + edges.left + edges.right),
                max(Web::CSSPixels {}, rect.height() + edges.top + edges.bottom) };
        };
        auto metrics = Web::Painting::box_model(*layout);
        auto inner = Web::Painting::absolute_rect(*layout);
        auto outer = Web::Painting::absolute_border_box_rect(*layout);
        auto content = viewport(inner);
        auto padding = viewport(expand(inner, metrics.padding));
        auto border = viewport(outer);
        auto margin = viewport(expand(outer, metrics.margin));
        if (!emit(context, index, &content, &padding, &border, &margin))
            return 3;
    }
    return 0;
}

int lb_bounds(lb_page* page, uint32_t index, lb_rect* out)
{
    if (!is_open_page(page) || !index || !out)
        return 1;
    auto& document = *page->document;
    Web::Layout::ForcedReadScope read { document };
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    auto* node = node_at(document, index);
    if (!node || !is<Web::DOM::Element>(*node))
        return 2;
    auto* layout = node->layout_node(read);
    if (!layout || !Web::Painting::has_committed_box(*layout))
        return 2;
    auto rect = Web::Painting::bounding_client_rect(*layout, Web::Painting::viewport_mapping(document));
    *out = { rect.x().to_double(), rect.y().to_double(), rect.width().to_double(), rect.height().to_double() };
    return 0;
}

int lb_scroll(lb_page* page, uint32_t x, uint32_t y)
{
    if (!is_open_page(page))
        return 1;
    lb_metrics metrics;
    if (lb_viewport(page, page->width, page->height, &metrics))
        return 2;
    x = min(x, metrics.content_width - metrics.client_width);
    y = min(y, metrics.content_height - metrics.client_height);
    page->root_navigable->store_viewport_scroll_offset(*page->document, { static_cast<int>(x), static_cast<int>(y) });
    return 0;
}

int lb_wheel(lb_page* page, double x, double y, double delta_x, double delta_y, lb_frame_point* child)
{
    if (!is_open_page(page) || !isfinite(delta_x) || !isfinite(delta_y) || fabs(delta_x) > 16000000 || fabs(delta_y) > 16000000)
        return 1;
    auto size = page->root_navigable->viewport_size();
    if (!(x >= 0 && x < size.width().to_double() && y >= 0 && y < size.height().to_double()))
        return 1;
    Web::DevicePixelPoint point { static_cast<int>(x), static_cast<int>(y) };
    Web::MouseEvent event {
        .type = Web::MouseEvent::Type::MouseWheel,
        .position = point,
        .screen_position = point,
        .wheel_delta_x = delta_x,
        .wheel_delta_y = delta_y,
        .wheel_delta_precision = Web::WheelDeltaPrecision::Precise,
    };
    auto& view = *page->root_navigable;
    Optional<Web::RemoteInputEventTarget> remote;
    auto result = page->document->page().handle_mousewheel(view, event, nullptr, &remote);
#ifdef LB_MANUAL_TICK
    if (remote.has_value())
        return forward_input(*remote, child);
#else
    (void)child;
#endif
    // Bindings/Rust/src/page/pointers/wheel.rs leaves the default action
    // to the host when the document has no compositor. Listeners may have
    // canceled the event or changed the scroll range.
    if (result == Web::EventResult::Accepted && !view.has_compositor_context()) {
        lb_metrics metrics;
        if (lb_viewport(page, page->width, page->height, &metrics))
            return 2;
        auto offset = view.viewport_scroll_offset();
        auto new_x = clamp(offset.x().to_double() + delta_x, 0., static_cast<double>(metrics.content_width - metrics.client_width));
        auto new_y = clamp(offset.y().to_double() + delta_y, 0., static_cast<double>(metrics.content_height - metrics.client_height));
        view.store_viewport_scroll_offset(*page->document, { Web::CSSPixels::nearest_value_for(new_x), Web::CSSPixels::nearest_value_for(new_y) });
    }
    pump_requests();
    return result == Web::EventResult::Dropped ? 2 : 0;
}

enum class FramePurpose { Capture, Display };

static bool draw_frame(Web::DOM::Document& document, uint8_t* output, int width, int height, bool whole,
    lb_layer* layer = nullptr, [[maybe_unused]] FramePurpose purpose = FramePurpose::Capture)
{
#ifdef LB_MANUAL_TICK
    auto complete = [&] {
        return !static_cast<TestPageClient&>(document.page().client()).navigation_rejected
            && (purpose == FramePurpose::Display || !missing_image());
    };
    return complete() && rasterize_at(document, output, width, height, whole, layer) && complete();
#else
    return rasterize_at(document, output, width, height, whole, layer);
#endif
}

#ifdef LB_MANUAL_TICK
static int draw_layer(lb_page* page, uint32_t width, uint32_t height, bool whole, lb_layer* layer, uint8_t* output, size_t capacity, FramePurpose purpose)
{
    if (!is_open_page(page) || !output || !layer || !width || !height || !layer->width || !layer->height
        || layer->width > 8192 || layer->height > 8192 || static_cast<uint64_t>(layer->width) * layer->height > 2097152
        || static_cast<uint64_t>(width) * height > 2097152 || capacity != static_cast<size_t>(width) * height * 4)
        return 1;
    layer->visible = 0;
    if (!lb_has_remote_frame())
        return 2;
    lb_metrics metrics;
    if (lb_viewport(page, page->width, page->height, &metrics)
        || width != (whole ? metrics.content_width : page->width)
        || height != (whole ? metrics.content_height : page->height))
        return 2;
    return draw_frame(*page->document, output, width, height, whole, layer, purpose) ? 0 : 2;
}

int lb_render_layer(lb_page* page, uint32_t width, uint32_t height, bool whole, lb_layer* layer, uint8_t* output, size_t capacity)
{
    return draw_layer(page, width, height, whole, layer, output, capacity, FramePurpose::Capture);
}

int lb_present(lb_page* page, uint32_t width, uint32_t height, lb_layer* layer, uint8_t* output, size_t capacity)
{
    if (layer)
        return draw_layer(page, width, height, false, layer, output, capacity, FramePurpose::Display);
    if (!is_open_page(page) || !output || width != page->width || height != page->height
        || capacity != static_cast<uint64_t>(width) * height * 4)
        return 1;
    return draw_frame(*page->document, output, width, height, false, nullptr, FramePurpose::Display) ? 0 : 2;
}
#endif

int lb_capture(lb_page* page, uint32_t width, uint32_t height, uint8_t* output, size_t capacity, size_t* written)
{
    if (!is_open_page(page) || !output || !written || static_cast<uint64_t>(width) * height > 2097152)
        return 1;
    *written = 0;
    lb_metrics metrics;
    if (lb_viewport(page, page->width, page->height, &metrics) || width != metrics.content_width || height != metrics.content_height)
        return 2;
    auto bytes = static_cast<size_t>(width) * height * 4;
    if (capacity < bytes) {
        *written = bytes;
        return 3;
    }
    if (!draw_frame(*page->document, output, width, height, true))
        return 2;
    *written = bytes;
    return 0;
}
#endif

#ifdef LB_MANUAL_TICK
extern "C" int lb_handle_keyboard(Web::DOM::Document&, uint8_t, uint8_t, uint16_t const*, size_t);

static GC::Ptr<Web::HTML::LocalNavigable> input_target(lb_page* page)
{
    auto focused = page->document->page().hosted_focused_navigable();
    if (!focused)
        return nullptr;
    auto document = focused->active_document();
    if (!document || (document.ptr() != page->document.ptr() && !document->origin().is_same_origin(page->document->origin())))
        return nullptr;
    return focused;
}

int lb_selection(lb_page* page, uint8_t* output, size_t capacity, size_t* written)
{
    if (!is_open_page(page) || !output || !written)
        return 1;
    auto focused = input_target(page);
    if (!focused)
        return 2;
    return copy_result(focused->selected_text(), output, capacity, written);
}

int lb_keyboard(lb_page* page, uint8_t phase, uint8_t key, uint16_t const* units, size_t length)
{
    if (!is_open_page(page) || phase > LB_PASTE)
        return 1;
    bool select_all = phase == LB_SELECT_ALL_DOWN || phase == LB_SELECT_ALL_UP;
    bool shifted = key >= 'A' && key <= 'Z' && phase != LB_KEY_DOWN;
    bool backspace = key == '\b' && (phase == LB_KEY_DOWN || phase == LB_KEY_UP);
    if (select_all && key != 'a')
        return 1;
    if (phase == LB_INSERT || phase == LB_PASTE) {
        if (!units || key || length > 4096)
            return 1;
    } else if (units || length || !(shifted || backspace || (key >= 'a' && key <= 'z') || (key >= '0' && key <= '9') || key == ' ' || key == '\r')) {
        return 1;
    }
    auto& target = page->document->page();
    auto focused = input_target(page);
    if (!focused)
        return 2;
    GC::Root<Web::DOM::Document> document = focused->active_document();
    int result;
    if (phase == LB_PASTE) {
        focused->paste(Utf16View { reinterpret_cast<char16_t const*>(units), length });
        result = 0;
    } else if (phase == LB_KEY_DOWN || phase == LB_KEY_UP || select_all) {
        bool down = phase == LB_KEY_DOWN || phase == LB_SELECT_ALL_DOWN;
        auto code = static_cast<Web::UIEvents::KeyCode>(key >= 'a' && key <= 'z' ? key - 'a' + 'A' : key);
        Web::KeyEvent event {
            .type = down ? Web::KeyEvent::Type::KeyDown : Web::KeyEvent::Type::KeyUp,
            .key = code,
            .modifiers = select_all ? Web::UIEvents::KeyModifier::Mod_Ctrl
                : shifted ? Web::UIEvents::KeyModifier::Mod_Shift : Web::UIEvents::KeyModifier::Mod_None,
            .code_point = key,
            .should_insert_text = phase == LB_KEY_DOWN,
            .physical_key = code,
            .unmodified_key = code,
        };
        auto handled = down ? target.handle_keydown(event) : target.handle_keyup(event);
        result = handled == Web::EventResult::Dropped ? 2 : 0;
    } else {
        if (phase == LB_KEY_RAW_DOWN)
            Web::DOM::RustFFI::rust_html_note_keyboard_interaction(document.ptr());
        result = lb_handle_keyboard(*document, phase, key, units, length);
    }
    pump_requests();
    return result;
}
#endif

int lb_mouse(lb_page* page, double x, double y, unsigned action, unsigned click_count, lb_frame_point* child)
{
    if (page != &active || !opened || !active.document || click_count > 255)
        return 1;
    auto size = page->root_navigable->viewport_size();
    if (!(x >= 0 && x < size.width().to_double() && y >= 0 && y < size.height().to_double()))
        return 1;

    auto& target = page->document->page();
    Web::DevicePixelPoint point { static_cast<int>(x), static_cast<int>(y) };
    constexpr auto primary = Web::UIEvents::MouseButton::Primary;
    Web::EventResult result;
    Optional<Web::RemoteInputEventTarget> remote;
    auto& view = *page->root_navigable;
    switch (action) {
    case LB_MOUSE_MOVE:
        if (click_count)
            return 1;
        result = target.handle_mousemove(view, point, point, page->primary_down ? primary : Web::UIEvents::MouseButton::None, 0, &remote);
        break;
    case LB_MOUSE_PRESS:
        // A zero-count press makes Ladybird drop the following release.
        if (!click_count || page->primary_down)
            return 1;
        result = target.handle_mousedown(view, point, point, primary, primary, 0, static_cast<int>(click_count), {}, &remote);
        page->primary_down = remote.has_value() || result != Web::EventResult::Dropped;
        break;
    case LB_MOUSE_RELEASE:
        if (!page->primary_down)
            return 1;
        result = target.handle_mouseup(view, point, point, primary, 0, 0, &remote);
        page->primary_down = false;
        break;
    default:
        return 1;
    }
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    pump_requests();
#endif
#ifdef LB_MANUAL_TICK
    if (remote.has_value())
        return forward_input(*remote, child);
#else
    (void)child;
#endif
    return result == Web::EventResult::Dropped ? 2 : 0;
}

int lb_serialize(lb_page* page, uint8_t* output, size_t capacity, size_t* written)
{
    if (!written)
        return 1;
    *written = 0;
    if (page != &active || !opened || !active.document || !output)
        return 1;
#ifdef LB_MANUAL_TICK
    if (static_cast<TestPageClient&>(page->document->page().client()).navigation_rejected)
        return 2;
#endif
    auto html = page->document->serialize_fragment(Web::HTML::RequireWellFormed::No);
    return copy_result(html, output, capacity, written);
}

#ifdef LB_PIXELS
int lb_render(lb_page* page, uint8_t* output, size_t capacity, size_t* written)
{
    if (!written)
        return 1;
    *written = 0;
    if (page != &active || !opened || !active.document || !output)
        return 1;
    size_t size = static_cast<size_t>(page->width) * page->height * 4;
    if (capacity < size) {
        *written = size;
        return 3;
    }
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    if (!draw_frame(*page->document, output, page->width, page->height, false))
#else
    if (!rasterize(*page->document, output))
#endif
        return 2;
    *written = size;
    return 0;
}
#endif

#ifdef LB_REQUESTS
#ifdef LB_MANUAL_TICK
extern "C" void lb_navigator_platform(void*, void (*)(void*, ReadonlyBytes));

static String navigator_platform;
static String emulated_locale;

extern "C" void lb_navigator_platform(void* context, void (*receive)(void*, ReadonlyBytes))
{
    receive(context, navigator_platform.is_empty() ? Web::default_platform.bytes() : navigator_platform.bytes());
}

static void apply_locale()
{
    if (!emulated_locale.is_empty())
        Unicode::set_default_locale_from_preferred_languages({ &emulated_locale, 1 });
}

int lb_emulate(uint32_t width, uint32_t height, lb_span locale, lb_span time_zone)
{
    if (!active.document || !active.root_navigable || !width || !height || static_cast<uint64_t>(width) * height > 2097152
        || !locale.data || !locale.length || locale.length > 128 || !time_zone.data || !time_zone.length || time_zone.length > 128)
        return 1;
    auto name = StringView(locale.data, locale.length);
    auto zone = StringView(time_zone.data, time_zone.length);
    if (!name.is_ascii() || !zone.is_ascii() || !Unicode::is_locale_available(name))
        return 1;
    auto selected = String::from_utf8(name);
    if (selected.is_error() || Unicode::set_current_time_zone(Utf16View::from_ascii(zone)).is_error())
        return 1;
    Web::Bindings::clear_javascript_system_time_zone_cache();
    emulated_locale = selected.release_value();
    apply_locale();
    if (active.width != width || active.height != height) {
        active.root_navigable->set_viewport_size({ static_cast<int>(width), static_cast<int>(height) });
        active.width = width;
        active.height = height;
    }
    return 0;
}
#endif

int lb_identity(lb_span agent, lb_span platform, lb_span const* languages, size_t count)
{
    if ((!active.document && !dedicated_agent) || !agent.data || !agent.length || agent.length > 4096
        || !platform.data || !platform.length || platform.length > 256
        || !languages || count == 0 || count > 32)
        return 1;
#ifdef LB_MANUAL_TICK
    auto selected = String::from_utf8(StringView(platform.data, platform.length));
    if (selected.is_error())
        return 1;
#else
    if (opened || StringView(platform.data, platform.length) != Web::default_platform)
        return 1;
#endif
    auto user_agent = String::from_utf8(StringView(agent.data, agent.length));
    if (user_agent.is_error())
        return 1;
    Vector<String> preferences;
    for (size_t i = 0; i < count; ++i) {
        auto language = languages[i];
        if (!language.data || !language.length || language.length > 128)
            return 1;
        auto text = String::from_utf8(StringView(language.data, language.length));
        if (text.is_error())
            return 1;
        preferences.append(text.release_value());
    }
#ifdef LB_MANUAL_TICK
    navigator_platform = selected.release_value();
#endif
    Web::update_loader_config([&](Web::LoaderConfig& config) {
        config.user_agent = user_agent.release_value();
        config.preferred_languages = move(preferences);
    });
#ifdef LB_MANUAL_TICK
    // Updating the preferred languages also resets LibUnicode's default locale.
    apply_locale();
#endif
    return 0;
}

#ifdef LB_MANUAL_TICK
bool lb_take_popup_close(lb_page* page)
{
    if (!is_open_page(page) || page->close_reported || page->document->url().scheme() != "chrome-extension"sv
        || !page->root_navigable || !page->root_navigable->is_closing())
        return false;
    page->close_reported = true;
    return true;
}

bool lb_web_lock_notice(lb_page* page, uint32_t number, bool stolen)
{
    if (!is_open_page(page) || number == 0)
        return false;
    Web::HTML::TemporaryExecutionContext execution { page->document->relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_lock_notice(number, stolen);
}

bool lb_extension_reply(lb_page* page, uint8_t slot, uint32_t serial, lb_span text, lb_extension_kind kind)
{
    if (kind == LB_CONNECT || !is_open_page(page) || slot > page->worlds.size())
        return false;
    if (slot && page->worlds[slot - 1] != World::Extension)
        return false;
    // A website has no slot-zero receiver unless its external preload ran.
    if (!slot && page->document->url().scheme() != "chrome-extension"sv
        && kind != LB_MESSAGE && kind != LB_UNANSWERED)
        return false;
    Web::HTML::TemporaryExecutionContext execution { page->document->relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_extension(slot, serial, 0, text.data, text.length, false, static_cast<uint8_t>(kind));
}

int lb_address_with_referrer(uint8_t const* address, size_t length, lb_span referrer)
{
    if (!referrer.data || !referrer.length || referrer.length > 4096)
        return 1;
    StringView source { referrer.data, referrer.length };
    if (source.starts_with("https://"sv)) {
        auto url = URL::Parser::basic_parse(source);
        if (!url.has_value() || url->includes_credentials() || url->fragment().has_value() || url->serialize() != source
            || lb_https_address(address, length) || !url->origin().is_same_origin(active.document->origin()))
            return 1;
    } else if (lb_address(address, length)) {
        return 1;
    }
    return lb_set_document_referrer(*active.document, referrer.data, referrer.length) ? 0 : 1;
}

int lb_navigate_fragment(lb_page* page, uint8_t const* address, size_t length)
{
    if (!is_open_page(page) || !address || !length || length > (1u << 20))
        return 1;
    auto& document = *page->document;
    auto& navigable = *page->root_navigable;
    auto previous = navigable.active_session_history_entry();
    auto prior_url = document.url();
    StringView input { address, length };
    auto url = URL::Parser::basic_parse(input);
    if (!previous || !url.has_value() || url->includes_credentials() || url->serialize() != input
        || !url->fragment().has_value() || url->fragment()->contains(":~:"sv)
        || !url->equals(document.url(), URL::ExcludeFragment::Yes)
        || navigable.active_document().ptr() != &document || !document.latest_entry())
        return 1;

    {
        Web::HTML::TemporaryExecutionContext execution { document.relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        navigable.navigate_to_a_fragment(*url, Web::HTML::HistoryHandlingBehavior::Push,
            Web::HTML::UserNavigationInvolvement::BrowserUI, nullptr, {}, {}, nullptr, {});
    }
    pump_requests();
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    if (navigable.active_session_history_entry() == previous)
        return document.url().equals(prior_url) ? 2 : 3;
    return document.url().equals(*url) ? 0 : 3;
}

int lb_traverse_fragment(lb_page* page, uint8_t const* address, size_t length, int32_t delta)
{
    if (!is_open_page(page) || !address || !length || length > (1u << 20) || !delta || delta < -49 || delta > 49)
        return 1;
    auto& document = *page->document;
    auto& navigable = *page->root_navigable;
    auto previous = navigable.active_session_history_entry();
    auto history = document.history();
    if (!previous || previous != document.latest_entry() || navigable.active_document().ptr() != &document
        || !navigable.is_top_level_traversable() || !fragment_changes.is_empty())
        return 1;
    auto index = static_cast<int64_t>(history->index()) + delta;
    if (index < 0 || static_cast<size_t>(index) >= history->length())
        return 1;
    auto navigation = navigable.active_window()->navigation();
    RefPtr<Web::HTML::SessionHistoryEntry> target;
    size_t count = 0;
    bool current_matches = false;
    navigation->for_each_entry([&](auto& entry) {
        if (count == history->index())
            current_matches = &entry == previous.ptr();
        if (count == static_cast<size_t>(index))
            target = entry;
        ++count;
    });
    if (!current_matches || count != history->length() || !target
        || target->document_state()->document_id() != document.unique_id()
        || target->url().serialize() != StringView { address, length }
        || !target->url().equals(document.url(), URL::ExcludeFragment::Yes))
        return 1;
    {
        Web::HTML::TemporaryExecutionContext execution { document.relevant_settings_object(), Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        auto involvement = Web::HTML::UserNavigationInvolvement::BrowserUI;
        if (!navigation->fire_a_traverse_navigate_event(*target, involvement))
            return navigable.active_session_history_entry() == previous ? 2 : 3;
        if (navigable.active_session_history_entry() != previous || !fragment_changes.is_empty())
            return 3;
        navigable.save_persisted_state_to_active_session_history_entry();
        navigable.set_current_session_history_entry(target);
        navigable.set_active_session_history_entry(target);
        document.update_for_history_step_application(*target, true, count, static_cast<size_t>(index),
            Web::Bindings::NavigationType::Traverse, {}, {}, false, {}, involvement);
    }
    pump_requests();
    document.update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    return navigable.active_session_history_entry() == target && document.url().equals(target->url()) ? 0 : 3;
}
#endif

static int configure_address(uint8_t const* address, size_t length, AddressSource source)
{
    if (!active.document || opened || address_configured || !set_address(*active.document, address, length, source))
        return 1;
    address_configured = true;
    return 0;
}

int lb_address(uint8_t const* address, size_t length)
{
    return configure_address(address, length, AddressSource::Fixture);
}

#ifdef LB_MANUAL_TICK
int lb_https_address(uint8_t const* address, size_t length)
{
    return configure_address(address, length, AddressSource::Https);
}

int lb_relayed_address(uint8_t const* address, size_t length)
{
    return configure_address(address, length, AddressSource::RelayedHttp);
}
#endif

int lb_title(lb_page* page, uint8_t* output, size_t capacity, size_t* written)
{
    if (!written)
        return 1;
    *written = 0;
    if (!is_open_page(page) || !output)
        return 1;
    return copy_result(active.document->title(), output, capacity, written);
}

#ifdef LB_MANUAL_TICK
bool& frame_requested(Web::DOM::Document& document)
{
    return static_cast<TestPageClient&>(document.page().client()).frame_requested;
}
#endif

Web::DOM::Document* open_document(lb_page* page)
{
    return is_open_page(page) ? active.document.ptr() : nullptr;
}

bool is_open_page(lb_page* page)
{
    return page == &active && opened && active.document;
}
#endif

void lb_close(lb_page* page)
{
    if ((page && page != &active) || !active.root_navigable)
        return;
#if defined(LB_REQUESTS) && defined(LB_LOCAL_PIXELS)
    lb_release_awaited(0);
    lb_drop_object(0);
    lb_clear_extension();
#endif
#ifdef LB_REQUESTS
    clear_requests();
#endif
#ifdef LB_MANUAL_TICK
    page_navigation.clear();
    fragment_changes.clear();
    downloads.clear();
    remote_child.clear();
    child_fetches.clear();
    frame_sink = nullptr;
    clear_service();
#endif
    if (active.root_navigable->is_top_level_traversable())
        as<Web::HTML::LocalTraversableNavigable>(*active.root_navigable).destroy_top_level_traversable();
    else
        active.root_navigable->page().discard();
    active.document = nullptr;
    active.root_navigable = nullptr;
#ifdef LB_MANUAL_TICK
    Web::ResourceLoader::shut_down();
#endif
}
