/*
 * Executor setup adapted from Ladybird Tests/LibWeb/FetchTestFixtures.h
 * and TestFetchAlgorithms.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "requests.h"
#include "loopback_hsts.h"
#ifdef LB_MANUAL_TICK
#    include <AK/ScopeGuard.h>
#    include <LibCore/AnonymousBuffer.h>
#    include <LibGfx/DecodedImageFrame.h>
#    include <LibWebCommon/ContentSecurityPolicy/PolicyList.h>
#    include <LibWebCommon/HTML/PolicyContainers.h>
#    include <LibWebCommon/HighResolutionTime/Clocks.h>
#    include <math.h>
extern "C" uint32_t lb_next_timer_delay();
static constexpr double frame_interval = 1000.0 / 60;
#endif
#include <AK/Array.h>
#include <AK/ByteBuffer.h>
#include <AK/Utf8View.h>
#include <LibCore/EventLoop.h>
#include <LibCore/ThreadEventQueue.h>
#include <LibFetch/Fetch/Engine/EngineCommand.h>
#include <LibFetch/Fetch/Engine/InlineFetchExecutor.h>
#include <LibFetch/Fetch/Fetching/FetchEngine.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Requests.h>
#include <LibHTTP/HeaderList.h>
#include <LibRequests/Request.h>
#include <LibURL/Parser.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/Fetch/Fetching/Fetching.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventLoop/TaskQueue.h>
#include <LibWeb/HTML/Scripting/Agent.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <string_view>

namespace {
namespace Engine = Web::Fetch::Engine;

struct Pending {
    Engine::FetchId id;
    uint64_t serial;
    String path;
    lb_request_kind kind;
    Engine::NetworkLoader::OnHeadersReceived headers;
    Engine::NetworkLoader::OnDataReceived data;
    Engine::NetworkLoader::OnComplete complete;
    bool taken { false };
    bool aborted { false };
    lb_post_type content { LB_UNTYPED };
    ByteBuffer upload {};
};

constexpr size_t max_in_flight = 4;
Array<Optional<Pending>, 2 * max_in_flight> pending;
Optional<URL::Origin> allowed_origin;
constexpr auto loopback_name = "localhost"sv;
lb_fetch fetch_resource;
lb_fetch fetch_recorded_asset;
bool fetched_resource;
bool parser_finished;
bool worker_requests;
#ifdef LB_MANUAL_TICK
struct ModuleWorker {
    URL::URL address;
    Optional<String> source;
};
Optional<ModuleWorker> module_worker;
bool image_unavailable;
lb_decode_image decode_image;
CanvasCallbacks canvas;
#endif

constexpr bool has_svg_signature(std::string_view contents)
{
    constexpr std::string_view whitespace = " \t\r\n";
    if (contents.starts_with("\xef\xbb\xbf"))
        contents.remove_prefix(3);
    auto start = contents.find_first_not_of(whitespace);
    if (start == contents.npos)
        return false;
    contents.remove_prefix(start);
    if (contents.starts_with("<?xml") && contents.find_first_of(whitespace, 5) == 5) {
        auto end = contents.find("?>");
        if (end == contents.npos)
            return false;
        start = contents.find_first_not_of(whitespace, end + 2);
        if (start == contents.npos)
            return false;
        contents.remove_prefix(start);
    }
    while (contents.starts_with("<!--")) {
        auto end = contents.find("--", 4);
        if (end == contents.npos || !contents.substr(end).starts_with("-->"))
            return false;
        start = contents.find_first_not_of(whitespace, end + 3);
        if (start == contents.npos)
            return false;
        contents.remove_prefix(start);
    }
    return contents.starts_with("<svg") && contents.find_first_of(" \t\r\n/>", 4) == 4;
}

static_assert(has_svg_signature("<svg/>"));
static_assert(has_svg_signature("\xef\xbb\xbf<?xml\nversion='1.0'?>\r\n<svg width='2'/>"));
static_assert(!has_svg_signature("<?xml version='1.0'?>"));
static_assert(!has_svg_signature("<?xml version='1.0'?><root/>"));
static_assert(!has_svg_signature("<svg-data/>"));
static_assert(has_svg_signature("<?xml version='1.0'?><!--a-->\n<!----><svg/>"));
static_assert(!has_svg_signature("<!--<svg/>-->"));
static_assert(!has_svg_signature("<!--a--b--><svg/>"));
static_assert(!has_svg_signature("<!--a--><root/>"));

extern "C" {
static bool copy_binary(void* context, uint8_t const* bytes, size_t size)
{
    auto& body = *static_cast<Optional<ByteBuffer>*>(context);
    if (body.has_value() || !bytes || size > (16u << 20))
        return false;
    auto result = ByteBuffer::copy(bytes, size);
    if (result.is_error())
        return false;
    body = result.release_value();
    return true;
}

static bool copy_resource(void* context, uint8_t const* bytes, size_t size)
{
    return bytes && size <= (16u << 20)
        && Utf8View(StringView(bytes, size)).validate(AllowLonelySurrogates::No)
        && copy_binary(context, bytes, size);
}
}
// A Fetch retry can start a new load with the same fetch id.
uint64_t last_serial;

Optional<lb_post_type> post_type(HTTP::HeaderList const& headers)
{
    auto header = headers.get("Content-Type"sv);
    if (!header.has_value())
        return LB_UNTYPED;
    auto value = header->view();
    if (value.equals_ignoring_ascii_case("text/plain;charset=UTF-8"sv))
        return LB_TEXT_UTF8;
    if (value.equals_ignoring_ascii_case("application/octet-stream"sv))
        return LB_OCTETS;
    if (value.equals_ignoring_ascii_case("application/json"sv))
        return LB_JSON;
    if (value.equals_ignoring_ascii_case("application/x-www-form-urlencoded;charset=UTF-8"sv))
        return LB_FORM_UTF8;
    return {};
}

class HostLoader final : public Engine::NetworkLoader {
public:
    explicit HostLoader(Engine::FetchId id)
        : m_id(id)
    {
    }

    bool can_load() const override { return true; }

    RefPtr<Engine::NetworkTransportHandle> load(Engine::NetworkLoadRequest& request,
        OnHeadersReceived headers, OnDataReceived data, OnCachedBodyAvailable,
        OnComplete complete, Requests::RequestClient::TransferLease) override
    {
        using Destination = Web::Fetch::Infrastructure::Request::Destination;
        auto destination = request.destination();
#ifdef LB_MANUAL_TICK
        bool const image = destination == Destination::Image;
        bool const font = destination == Destination::Font && !worker_requests;
        auto guard = ArmedScopeGuard([&] {
            if (image)
                image_unavailable = true;
        });
#else
        constexpr bool image = false;
        constexpr bool font = false;
#endif
        auto post = request.method() == "POST"sv && fetch_resource && !worker_requests && !destination.has_value();
#ifndef LB_MANUAL_TICK
        post = false;
#endif
        if (request.is_navigation_request() || (!post && !request.body().is_empty()) || !request.url().has_value()
            || !allowed_origin.has_value() || request.url()->includes_credentials()) {
            complete(false, {}, "unsupported request"sv, {});
            return nullptr;
        }
        auto const& url = *request.url();
        bool external_asset = false;
#ifdef LB_MANUAL_TICK
        bool const extension_read = worker_requests && !destination.has_value()
            && allowed_origin->scheme() == "chrome-extension"sv && url.scheme() == "https"sv;
        if (extension_read && request.method() == "OPTIONS"sv) {
            auto method = request.headers().get("Access-Control-Request-Method"sv);
            auto names = request.headers().get("Access-Control-Request-Headers"sv);
            if (method.has_value() && method->view() == "GET"sv && names.has_value()
                && names->view().equals_ignoring_ascii_case("authorization"sv)) {
                // Preflight for the local interception channel. The GET below
                // cannot go to the network or carry the header to the browser.
                auto fields = HTTP::HeaderList::create();
                auto recipient = allowed_origin->serialize();
                fields->append({ "Access-Control-Allow-Origin", ByteString(recipient.bytes()) });
                fields->append({ "Access-Control-Allow-Headers", "Authorization" });
                fields->append({ "Access-Control-Allow-Methods", "GET" });
                fields->append({ "Access-Control-Max-Age", "0" });
                headers(nullptr, *fields, 200, {}, Requests::CacheState::NotCached);
                data(nullptr, Requests::ResponseData::from_bytes({}));
                complete(true, {}, {}, {});
                return nullptr;
            }
        }
#endif
        if (!post && request.method() != "GET"sv) {
            complete(false, {}, "unsupported method"sv, {});
            return nullptr;
        }
#ifdef LB_MANUAL_TICK
        if (allowed_origin->scheme() == "chrome-extension"sv) {
            bool const entry = module_worker.has_value() && module_worker->source.has_value()
                && destination == Destination::ServiceWorker && url == module_worker->address;
            bool const asset = fetch_resource && !parser_finished && !worker_requests
                && (destination == Destination::Style || destination == Destination::Script);
            bool const read = worker_requests && !destination.has_value() && !post;
            external_asset = read && (url.scheme() == "http"sv || url.scheme() == "https"sv);
            if (!external_asset && ((!entry && !asset && !read) || !url.origin().is_same_origin(*allowed_origin) || url.query().has_value())) {
                complete(false, {}, "unsupported extension request"sv, {});
                return nullptr;
            }
        } else if (fetch_recorded_asset && !parser_finished && !worker_requests
            && (destination == Destination::Style || destination == Destination::Script)
            && allowed_origin->scheme() == "https"sv && url.scheme() == "https"sv && !url.port().has_value()
            && !url.origin().is_same_origin(*allowed_origin)
            && request.request_mode() == Web::Fetch::Infrastructure::Request::Mode::CORS
            && request.include_credentials() == HTTP::Cookie::IncludeCredentials::No
            && !request.headers().contains("Authorization"sv) && !request.headers().contains("Cookie"sv)) {
            external_asset = true;
        } else
#endif
        if ((url.scheme() != "http"sv && url.scheme() != "https"sv) || !url.origin().is_same_origin(*allowed_origin)) {
            if (image && fetch_resource && !parser_finished && (url.scheme() == "http"sv || url.scheme() == "https"sv)) {
                auto address = url.serialize(URL::ExcludeFragment::Yes);
                auto bytes = address.bytes();
                if (bytes.size() <= 4096)
                    fetch_resource(LB_IMAGE, bytes.data(), bytes.size(), nullptr, [](void*, uint8_t const*, size_t) { return false; });
            }
            complete(false, {}, "unsupported request"sv, {});
            return nullptr;
        }
        auto path = url.serialize_path();
        auto query = request.url()->query();
        auto live = post ? LB_REQUEST_POST : LB_REQUEST_FETCH;
        if (fetch_resource && parser_finished) {
            if (destination == Destination::Style)
                live = LB_REQUEST_STYLE;
            else if (destination == Destination::Script)
                live = LB_REQUEST_SCRIPT;
        }
#ifdef LB_MANUAL_TICK
        if (extension_read && request.headers().contains("Authorization"sv))
            live = LB_INTERCEPT_EXTENSION_READ;
        bool const worker_script = destination == Destination::Worker || destination == Destination::ServiceWorker;
        if (module_worker.has_value() && (worker_script || destination == Destination::Script)) {
            // The browser fetched and checked the entry before spawning us.
            // Feed it through the module map once, including for cyclic graphs.
            if (module_worker->source.has_value()) {
                if (!worker_script || url != module_worker->address) {
                    complete(false, {}, "unexpected module entry"sv, {});
                    return nullptr;
                }
                auto entry = module_worker->source.release_value();
                auto fields = HTTP::HeaderList::create();
                fields->append({ "Content-Type", "text/javascript;charset=utf-8" });
                fields->append({ "Cache-Control", "no-store" });
                headers(nullptr, *fields, 200, {}, Requests::CacheState::NotCached);
                data(nullptr, Requests::ResponseData::from_bytes(entry.bytes()));
                complete(true, { .encoded_body_size = static_cast<i64>(entry.bytes().size()) }, {}, {});
                return nullptr;
            }
            live = LB_REQUEST_SCRIPT;
        }
#endif
        // Send the full web URL so only the browser can authorize its origin.
        auto reference = external_asset ? ErrorOr<String> { url.serialize(URL::ExcludeFragment::Yes) }
                                        : query.has_value() ? String::formatted("{}?{}", path, *query) : String::from_utf8(path);
        if (reference.is_error() || reference.value().bytes().size() > (post ? 4091u : 4096u)) {
            complete(false, {}, "invalid reference"sv, {});
            return nullptr;
        }
        if (live == LB_REQUEST_FETCH && fetch_resource && !path.starts_with("//"sv)
            && (destination == Destination::Style || destination == Destination::Script || font || (image && !query.has_value()))) {
            auto kind = font ? LB_FONT : image ? LB_IMAGE : destination == Destination::Style ? LB_STYLE : LB_CLASSIC_SCRIPT;
            if (external_asset)
                kind = destination == Destination::Style ? LB_CORS_STYLE : LB_CORS_SCRIPT;
            Optional<ByteBuffer> body;
            auto bytes = reference.value().bytes();
            auto fetch = external_asset ? fetch_recorded_asset : fetch_resource;
            if (!fetch(kind, bytes.data(), bytes.size(), &body, (image || font) ? copy_binary : copy_resource) || !body.has_value()) {
                complete(false, {}, "resource unavailable"sv, {});
                return nullptr;
            }
            fetched_resource = true;
            auto fields = HTTP::HeaderList::create();
            if (image) {
                static constexpr uint8_t png[] = { 0x89, 'P', 'N', 'G', 13, 10, 26, 10 };
                static constexpr uint8_t jpeg[] = { 0xff, 0xd8, 0xff };
                static constexpr uint8_t icon[] = { 0, 0, 1, 0 };
                static constexpr uint8_t jxl[] = { 0xff, 0x0a };
                static constexpr uint8_t jxl_box[] = { 0, 0, 0, 12, 'J', 'X', 'L', ' ', 13, 10, 0x87, 10 };
                auto contents = StringView(body->data(), body->size());
                if (body->bytes().starts_with(png))
                    fields->append({ "Content-Type", "image/png" });
                else if (body->bytes().starts_with(jpeg))
                    fields->append({ "Content-Type", "image/jpeg" });
                else if (body->size() >= 12 && !memcmp(body->data(), "RIFF", 4) && !memcmp(body->data() + 8, "WEBP", 4))
                    fields->append({ "Content-Type", "image/webp" });
                else if (contents.starts_with("GIF87a"sv) || contents.starts_with("GIF89a"sv))
                    fields->append({ "Content-Type", "image/gif" });
                else if (contents.starts_with("BM"sv))
                    fields->append({ "Content-Type", "image/bmp" });
                else if (body->bytes().starts_with(icon))
                    fields->append({ "Content-Type", "image/x-icon" });
                else if (body->bytes().starts_with(jxl) || body->bytes().starts_with(jxl_box))
                    fields->append({ "Content-Type", "image/jxl" });
                else if (has_svg_signature({ contents.characters_without_null_termination(), contents.length() }))
                    fields->append({ "Content-Type", "image/svg+xml" });
                else {
                    complete(false, {}, "unknown image type"sv, {});
                    return nullptr;
                }
            } else if (font)
                fields->append({ "Content-Type", "font/ttf" });
            else if (kind == LB_STYLE || kind == LB_CORS_STYLE)
                fields->append({ "Content-Type", "text/css;charset=utf-8" });
            else
                fields->append({ "Content-Type", "text/javascript;charset=utf-8" });
            if (external_asset)
                fields->append({ "Access-Control-Allow-Origin", "*" });
            fields->append({ "Cache-Control", "no-store" });
#ifdef LB_MANUAL_TICK
            guard.disarm();
#endif
            headers(nullptr, *fields, 200, {}, Requests::CacheState::NotCached);
            data(nullptr, Requests::ResponseData::from_bytes(body->bytes()));
            complete(true, { .encoded_body_size = static_cast<i64>(body->size()) }, {}, {});
            return nullptr;
        }
        bool fixture = (path == "/next"sv && !query.has_value())
            || (path == "/stock"sv && query.has_value() && query->starts_with("item="sv) && query->length() <= 64);
        if ((live == LB_REQUEST_FETCH && destination.has_value()) || path.contains("//"sv) || !path.starts_with('/')
            || (!fetch_resource && !worker_requests && !fixture) || last_serial == UINT64_MAX) {
            complete(false, {}, "unsupported subresource"sv, {});
            return nullptr;
        }
        for (auto& slot : pending) {
            if (!slot.has_value()) {
                auto content = LB_UNTYPED;
                ByteBuffer upload;
                if (post) {
                    auto type = post_type(request.headers());
                    if (!type.has_value() || request.body().size() > (1u << 20)) {
                        complete(false, {}, "unsupported POST body"sv, {});
                        return nullptr;
                    }
                    auto bytes = ByteBuffer::copy(request.body().bytes());
                    if (bytes.is_error()) {
                        complete(false, {}, "failed to copy POST body"sv, {});
                        return nullptr;
                    }
                    upload = bytes.release_value();
                    content = type.value();
                }
                slot = Pending { m_id, ++last_serial, reference.release_value(), live,
                    move(headers), move(data), move(complete), false, false, content, move(upload) };
                return nullptr;
            }
            if (!fetch_resource && !worker_requests)
                break;
        }
        complete(false, {}, "too many pending requests"sv, {});
        return nullptr;
    }

private:
    Engine::FetchId m_id;
};

class HostEngine final : public Engine::EngineCommandSink {
public:
    void attach_to_executor(Engine::FetchExecutor& executor) override { m_engine.attach_to_executor(executor); }
    void release_network_loaders() override { m_engine.release_network_loaders(); }

    void handle_command(Engine::EngineCommand command) override
    {
        if (auto* start = command.get_pointer<Engine::Command::StartFetch>()) {
            // FetchId is unique within this process. The fixture has one
            // document and no external RequestServer or redirect service.
            auto request = start->input.main_fetch.fetch_params->request();
            if (request->redirect_chain_id() == 0)
                request->set_redirect_chain_id(start->input.fetch_id.value());
            start->input.network_loader = adopt_ref(*new HostLoader(start->input.fetch_id));
        }
        if (auto* abort = command.get_pointer<Engine::Command::Abort>())
            cancel(abort->fetch_id);
        if (auto* stop = command.get_pointer<Engine::Command::Stop>())
            cancel(stop->fetch_id);
        if (auto* terminate = command.get_pointer<Engine::Command::Terminate>())
            cancel(terminate->fetch_id);
        m_engine.handle_command(move(command));
    }

private:
    static void cancel(Engine::FetchId id)
    {
        for (auto& slot : pending) {
            if (!slot.has_value() || slot->id != id)
                continue;
            if (slot->taken)
                slot->aborted = true;
            else
                slot.clear();
        }
    }

    Web::Fetch::Fetching::FetchEngine m_engine { Web::HTML::surrounding_agent().network_activity_observers,
        make<Engine::FetchEngineRecords::Agent>() };
};

bool ready(Web::HTML::EventLoop& loop)
{
#ifdef LB_MANUAL_TICK
    return !loop.execution_paused() && (loop.task_queue().has_runnable_tasks() || !loop.microtask_queue_empty());
#else
    return !loop.task_queue().is_empty() || !loop.microtask_queue_empty();
#endif
}

void pump(bool loading = false)
{
    auto& loop = Web::HTML::current_event_loop();
    unsigned quiet = 0;
    while (quiet < 32) {
        fetched_resource = false;
        auto dispatched = Core::ThreadEventQueue::current().process();
        if (ready(loop))
            loop.process();
        else if (!dispatched)
            break;
        // Only Commit can spend the browser's finite parser resource budget.
        quiet = loading && fetched_resource ? 0 : quiet + 1;
    }
}

bool live_agent(lb_page* page)
{
    return page ? is_open_page(page) : worker_requests;
}

Optional<Pending>* taken(lb_page* page, uint64_t serial)
{
    if (!live_agent(page))
        return nullptr;
    for (auto& slot : pending) {
        if (slot.has_value() && slot->taken && slot->serial == serial)
            return &slot;
    }
    return nullptr;
}
}

Optional<bool> LoopbackHSTS::known_answer(String const& host) const
{
    auto answer = m_provider->known_answer(host);
    // Only the HTTP-only loopback fixture has a known empty dynamic store.
    if (!answer.has_value() && host == loopback_name && allowed_origin.has_value()
        && allowed_origin->host().serialize() == host)
        return false;
    return answer;
}

bool set_address(Web::DOM::Document& document, uint8_t const* data, size_t length, AddressSource source)
{
    if (!data || !length || length > (1u << 20))
        return false;
    StringView input { data, length };
    if (input == "about:blank"sv)
        return source == AddressSource::Fixture && document.url().serialize() == input;
    auto parsed = URL::Parser::basic_parse(input);
    if (!parsed.has_value() || parsed->includes_credentials() || parsed->serialize() != input)
        return false;
    auto& url = *parsed;
    if (source == AddressSource::Https || source == AddressSource::RelayedHttp) {
        auto scheme = source == AddressSource::Https ? "https"sv : "http"sv;
        if (url.scheme() != scheme || !url.host().has_value() || url.origin().is_opaque() || !fetch_resource)
            return false;
        document.set_origin(url.origin());
        allowed_origin = url.origin();
    } else if (url.scheme() == "http"sv) {
        if (!url.host().has_value())
            return false;
        auto host = url.serialized_host();
        if (host != "127.0.0.1"sv && host != loopback_name)
            return false;
        document.set_origin(url.origin());
        allowed_origin = url.origin();
#ifdef LB_MANUAL_TICK
    } else if (installed_origin(url)) {
        document.set_origin(url.origin());
        allowed_origin = url.origin();
        using Policy = Web::ContentSecurityPolicy::Policy;
        auto policy = Policy::parse_a_serialized_csp(
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src data:; base-uri 'none'"_string,
            Policy::Source::Header, Policy::Disposition::Enforce);
        policy->set_self_origin(document.origin());
        document.policy_container()->csp_list.enforce_policy(policy);
#endif
    } else if ((!input.starts_with("data:text/html,"sv) && !input.starts_with("about:blank#"sv))
        || !document.origin().is_opaque()) {
        return false;
    }
    // Data and blank documents keep the fresh worker's unique opaque origin.
    document.set_url(url);
    auto& settings = document.relevant_settings_object();
    settings.set_creation_url(url);
    settings.set_top_level_creation_url(url);
    settings.set_top_level_origin(document.origin());
    return true;
}

bool lb_install_resources(lb_fetch fetch)
{
    if (!fetch || fetch_resource || allowed_origin.has_value())
        return false;
    fetch_resource = fetch;
    return true;
}

#ifdef LB_MANUAL_TICK
bool lb_install_recorded_assets(lb_fetch fetch)
{
    if (!fetch || !fetch_resource || fetch_recorded_asset || allowed_origin.has_value())
        return false;
    fetch_recorded_asset = fetch;
    return true;
}
#endif

void install_requests()
{
    auto& agent = Web::HTML::surrounding_agent();
    if (!agent.fetch_executor)
        agent.fetch_executor = Web::Fetch::Fetching::create_inline_fetch_executor(agent.network_activity_observers);
    Engine::FetchExecutorServices services {
        .event_loop = Core::EventLoop::current_weak(),
        .known_hsts_host_provider = make_ref_counted<LoopbackHSTS>(agent.fetch_executor->known_hsts_host_provider()),
        .authentication_entries = agent.fetch_executor->authentication_entries(),
        .preflight_cache = agent.fetch_executor->preflight_cache(),
    };
    agent.fetch_executor = Engine::InlineFetchExecutor::create(move(services), make<HostEngine>());
    // Let the platform start the user agent style index during bootstrap.
    pump();
}

#ifdef LB_MANUAL_TICK
bool fetch_child_html(URL::URL const& url, ByteBuffer& result, uint32_t& serial)
{
    if (!fetch_resource || !allowed_origin.has_value()
        || url.scheme() != "http"sv || !url.origin().is_same_origin(*allowed_origin)
        || url.includes_credentials() || url.fragment().has_value())
        return false;
    auto path = url.serialize_path();
    if (path.starts_with("//"sv))
        return false;
    auto query = url.query();
    auto reference = query.has_value() ? String::formatted("{}?{}", path, *query) : String::from_utf8(path);
    if (reference.is_error() || reference.value().bytes().size() > 4096)
        return false;
    auto bytes = reference.value().bytes();
    Optional<ByteBuffer> body;
    serial = fetch_resource(LB_CHILD_DOCUMENT, bytes.data(), bytes.size(), &body, copy_resource);
    if (!serial || !body.has_value() || body->size() > (1u << 20))
        return false;
    result = body.release_value();
    fetched_resource = true;
    return true;
}
#endif

void pump_requests(bool loading)
{
    pump(loading);
}

void finish_parser_requests()
{
    parser_finished = true;
}

void clear_requests()
{
    parser_finished = false;
    worker_requests = false;
#ifdef LB_MANUAL_TICK
    module_worker.clear();
#endif
    for (auto& slot : pending)
        slot.clear();
    allowed_origin.clear();
}

int lb_take_request(lb_page* page, uint32_t* kind, uint64_t* serial, uint8_t* path, size_t capacity, size_t* written)
{
    if (!live_agent(page) || !kind || !serial || !path || !written)
        return 1;
    *serial = 0;
    *written = 0;
    if (page) {
#ifdef LB_MANUAL_TICK
        lb_fire_expired_timers();
        auto& loop = Web::HTML::main_thread_event_loop();
        auto now = Web::HighResolutionTime::unsafe_shared_current_time();
        if (now - loop.last_render_opportunity_time() >= frame_interval) {
            frame_requested(*open_document(page)) = false;
            loop.rendering_opportunity(now, Web::HTML::EventLoop::RenderingOpportunitySource::Manual);
        }
#endif
        pump();
    }
    Pending* next = nullptr;
    size_t in_flight = 0;
    for (auto& slot : pending) {
        if (!slot.has_value())
            continue;
        if (slot->taken)
            ++in_flight;
        else if (!next || slot->serial < next->serial)
            next = &slot.value();
    }
    if (!next || in_flight >= max_in_flight)
        return 0;
    *written = next->path.bytes().size();
    if (*written > capacity)
        return 3;
    memcpy(path, next->path.bytes().data(), *written);
    *kind = next->kind;
    *serial = next->serial;
    next->taken = true;
    return 0;
}

#ifdef LB_MANUAL_TICK
CanvasCallbacks const& canvas_callbacks()
{
    return canvas;
}

bool lb_install_canvas_codecs(lb_blank_pixels blank, lb_encode_canvas jpeg, lb_encode_canvas webp)
{
    if (!blank || !jpeg || !webp || canvas.blank || allowed_origin.has_value())
        return false;
    canvas = { blank, jpeg, webp };
    return true;
}

bool lb_install_image_decoder(lb_decode_image decode)
{
    if (!decode || decode_image || allowed_origin.has_value())
        return false;
    decode_image = decode;
    return true;
}

extern "C" void* lb_local_image(uint8_t const* bytes, size_t size)
{
    auto guard = ArmedScopeGuard([] { image_unavailable = true; });
    if (!bytes || !size || !decode_image)
        return nullptr;
    uint32_t width = 0;
    uint32_t height = 0;
    int fd = decode_image(bytes, size, &width, &height);
    if (fd < 0)
        return nullptr;
    auto handle = Core::Handle::adopt(fd);
    auto pixels = static_cast<uint64_t>(width) * height;
    if (!pixels || pixels > (2u << 20))
        return nullptr;
    auto buffer = Core::AnonymousBuffer::create_from_handle(move(handle), pixels * 4);
    if (buffer.is_error() || buffer.value().validate_backing_size().is_error())
        return nullptr;
    auto frame = Gfx::DecodedImageFrame::create_over_shared_memory(buffer.release_value(), 0,
        { static_cast<int>(width), static_cast<int>(height) }, Gfx::BitmapFormat::RGBA8888, Gfx::AlphaType::Unpremultiplied);
    if (frame.is_error())
        return nullptr;
    guard.disarm();
    return new Gfx::DecodedImageFrame(frame.release_value());
}

bool missing_image()
{
    return image_unavailable;
}

size_t pending_request_count()
{
    size_t count = 0;
    for (auto const& slot : pending)
        count += slot.has_value();
    return count;
}

bool installed_origin(URL::URL const& url)
{
    if (url.scheme() != "chrome-extension"sv || url.includes_credentials() || url.port().has_value() || url.origin().is_opaque())
        return false;
    auto host = url.serialized_host();
    if (host.length() != 32)
        return false;
    for (char ch : host) {
        if (ch < 'a' || ch > 'p')
            return false;
    }
    return true;
}

void allow_worker_requests(URL::URL const& url, Optional<String> entry)
{
    if (entry.has_value())
        module_worker = ModuleWorker { url, move(entry) };
    allowed_origin = url.origin();
    worker_requests = true;
}

uint32_t dedicated_wake_delay()
{
    if (Core::ThreadEventQueue::current().has_pending_events() || ready(Web::HTML::current_event_loop()))
        return 1;
    return lb_next_timer_delay();
}

int lb_next_wake(lb_page* page, uint32_t* milliseconds)
{
    auto* document = open_document(page);
    if (!document || !milliseconds)
        return 1;
    auto& loop = Web::HTML::main_thread_event_loop();
    for (auto& slot : pending) {
        if (slot.has_value() && slot->aborted) {
            *milliseconds = 1;
            return 0;
        }
    }
    if (Core::ThreadEventQueue::current().has_pending_events()
        || ready(loop)) {
        *milliseconds = 1;
        return 0;
    }
    auto delay = lb_next_timer_delay();
    if (frame_requested(*document)) {
        auto elapsed = Web::HighResolutionTime::unsafe_shared_current_time() - loop.last_render_opportunity_time();
        auto frame = static_cast<uint32_t>(ceil(clamp(frame_interval - elapsed, 1.0, frame_interval)));
        if (!delay || frame < delay)
            delay = frame;
    }
    *milliseconds = delay;
    return 0;
}
#endif

bool lb_post_body(lb_page* page, uint64_t serial, uint8_t* type, lb_span* body)
{
    auto* slot = taken(page, serial);
    if (!page || !slot || !type || !body || slot->value().kind != LB_REQUEST_POST)
        return false;
    auto const& request = slot->value();
    *type = request.content;
    *body = { request.upload.data(), request.upload.size() };
    return true;
}

int lb_check_request(lb_page* page, uint64_t serial, int* active)
{
    auto* slot = taken(page, serial);
    if (!active || !slot)
        return 1;
#ifndef LB_MANUAL_TICK
    pump();
#endif
    *active = !slot->value().aborted;
    return 0;
}

int lb_response(lb_page* page, uint64_t serial, unsigned status, unsigned format, uint8_t const* body, size_t length)
{
    auto* slot = taken(page, serial);
    bool const redirect = format == LB_RESPONSE_LOCATION;
    if (!slot || status < 200 || status > 599 || length > (16u << 20)
        || (redirect && (slot->value().kind != LB_REQUEST_POST || !length || length > 4091
            || (status != 301 && status != 302 && status != 303 && status != 307 && status != 308)))
        || (length && (status == 204 || status == 205 || status == 304))
        || (!redirect && format != LB_RESPONSE_TEXT && format != LB_RESPONSE_WASM && format != LB_RESPONSE_PNG && format != LB_RESPONSE_JSON)
        || (slot->value().kind == LB_INTERCEPT_EXTENSION_READ
                ? (format != LB_RESPONSE_JSON || status != 200)
                : (slot->value().kind != LB_REQUEST_FETCH && slot->value().kind != LB_REQUEST_POST
                    && (format != LB_RESPONSE_TEXT || status >= 300 || (status >= 204 && status <= 206))))
        || (length && !body)
        || (redirect && (body[0] != '/' || (length > 1 && body[1] == '/') || !HTTP::is_header_value(StringView(body, length))))
        || (length && (format == LB_RESPONSE_TEXT || format == LB_RESPONSE_JSON) && !Utf8View(StringView(body, length)).validate(AllowLonelySurrogates::No)))
        return 1;
#ifndef LB_MANUAL_TICK
    pump();
#endif
    auto request = slot->release_value();
    if (!request.aborted) {
        auto headers = HTTP::HeaderList::create();
        if (redirect) {
            headers->append({ "Location", ByteString(StringView(body, length)) });
            length = 0;
        } else if (request.kind == LB_REQUEST_STYLE)
            headers->append({ "Content-Type", "text/css;charset=utf-8" });
        else if (request.kind == LB_REQUEST_SCRIPT)
            headers->append({ "Content-Type", "text/javascript;charset=utf-8" });
        else if (format == LB_RESPONSE_WASM)
            headers->append({ "Content-Type", "application/wasm" });
        else if (format == LB_RESPONSE_PNG || format == LB_RESPONSE_JSON) {
            if (format == LB_RESPONSE_PNG)
                headers->append({ "Content-Type", "image/png" });
            else
                headers->append({ "Content-Type", "application/json" });
#ifdef LB_MANUAL_TICK
            // The browser authorizes the read and supplies a new, credential-free
            // response for this extension. Keep ordinary Fetch CORS checks intact.
            auto address = request.path.bytes_as_string_view();
            if (worker_requests && allowed_origin.has_value() && allowed_origin->scheme() == "chrome-extension"sv
                && (address.starts_with("https://"sv) || address.starts_with("http://"sv))) {
                auto recipient = allowed_origin->serialize();
                headers->append({ "Access-Control-Allow-Origin", ByteString(recipient.bytes()) });
                // Fetch also checks this flag for credentials mode "include" when
                // the host sent no credentials. Only the manifest JSON grant covers it.
                if (format == LB_RESPONSE_JSON && address.starts_with("https://"sv))
                    headers->append({ "Access-Control-Allow-Credentials", "true" });
            }
#endif
        } else
            headers->append({ "Content-Type", "text/plain;charset=utf-8" });
        headers->append({ "Cache-Control", "no-store" });
        request.headers(nullptr, *headers, status, {}, Requests::CacheState::NotCached);
        // WholeBodyTransport waits for set_body even for a zero-byte response.
        request.data(nullptr, Requests::ResponseData::from_bytes({ body, length }));
        request.complete(true, { .encoded_body_size = static_cast<i64>(length) }, {}, {});
        pump();
    }
    return 0;
}

int lb_network_error(lb_page* page, uint64_t serial)
{
    auto* slot = taken(page, serial);
    if (!slot)
        return 1;
#ifndef LB_MANUAL_TICK
    pump();
#endif
    auto request = slot->release_value();
    if (!request.aborted) {
        request.complete(false, {}, "network error"sv, {});
        pump();
    }
    return 0;
}
