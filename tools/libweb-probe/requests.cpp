/*
 * Executor setup adapted from Ladybird Tests/LibWeb/FetchTestFixtures.h
 * and TestFetchAlgorithms.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "requests.h"
#ifdef LB_MANUAL_TICK
#    include <LibWebCommon/HighResolutionTime/Clocks.h>
#    include <math.h>
extern "C" void lb_fire_expired_timers();
extern "C" uint32_t lb_next_timer_delay();
static constexpr double frame_interval = 1000.0 / 60;
#endif
#include <AK/ByteBuffer.h>
#include <AK/Utf8View.h>
#include <LibCore/EventLoop.h>
#include <LibCore/ThreadEventQueue.h>
#include <LibFetch/Fetch/Engine/EngineCommand.h>
#include <LibFetch/Fetch/Engine/InlineFetchExecutor.h>
#include <LibFetch/Fetch/Fetching/FetchEngine.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Requests.h>
#include <LibRequests/Request.h>
#include <LibURL/Parser.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/Fetch/Fetching/Fetching.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventLoop/TaskQueue.h>
#include <LibWeb/HTML/Scripting/Agent.h>
#include <LibWeb/HTML/Scripting/Environments.h>

namespace {
namespace Engine = Web::Fetch::Engine;

struct Pending {
    Engine::FetchId id;
    uint64_t serial;
    String path;
    Engine::NetworkLoader::OnHeadersReceived headers;
    Engine::NetworkLoader::OnDataReceived data;
    Engine::NetworkLoader::OnComplete complete;
    bool taken { false };
    bool aborted { false };
};

Optional<Pending> pending;
Optional<URL::Origin> allowed_origin;
lb_fetch fetch_resource;
#ifdef LB_MANUAL_TICK
bool image_unavailable;
#endif

extern "C" {
static bool copy_resource(void* context, uint8_t const* bytes, size_t size)
{
    auto& body = *static_cast<Optional<ByteBuffer>*>(context);
    if (body.has_value() || !bytes || size > (16u << 20)
        || !Utf8View(StringView(bytes, size)).validate(AllowLonelySurrogates::No))
        return false;
    auto result = ByteBuffer::copy(bytes, size);
    if (result.is_error())
        return false;
    body = result.release_value();
    return true;
}
}
// A Fetch retry can start a new load with the same fetch id.
uint64_t last_serial;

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
#ifdef LB_MANUAL_TICK
        if (request.destination() == Web::Fetch::Infrastructure::Request::Destination::Image)
            image_unavailable = true;
#endif
        if (pending.has_value() || last_serial == UINT64_MAX || request.is_navigation_request() || request.method() != "GET"sv
            || !request.body().is_empty() || !request.url().has_value()
            || !allowed_origin.has_value() || request.url()->includes_credentials()
            || request.url()->scheme() != "http"sv || !request.url()->origin().is_same_origin(*allowed_origin)) {
            complete(false, {}, "unsupported request"sv, {});
            return nullptr;
        }
        auto path = request.url()->serialize_path();
        auto query = request.url()->query();
        using Destination = Web::Fetch::Infrastructure::Request::Destination;
        auto destination = request.destination();
        if (fetch_resource && !query.has_value() && !path.starts_with("//"sv)
            && (destination == Destination::Style || destination == Destination::Script)) {
            auto kind = destination == Destination::Style ? LB_STYLE : LB_CLASSIC_SCRIPT;
            Optional<ByteBuffer> body;
            if (!fetch_resource(kind, path.bytes().data(), path.length(), &body, copy_resource) || !body.has_value()) {
                complete(false, {}, "resource unavailable"sv, {});
                return nullptr;
            }
            auto fields = HTTP::HeaderList::create();
            if (kind == LB_STYLE)
                fields->append({ "Content-Type", "text/css;charset=utf-8" });
            else
                fields->append({ "Content-Type", "text/javascript;charset=utf-8" });
            fields->append({ "Cache-Control", "no-store" });
            headers(nullptr, *fields, 200, {}, Requests::CacheState::NotCached);
            data(nullptr, Requests::ResponseData::from_bytes(body->bytes()));
            complete(true, { .encoded_body_size = static_cast<i64>(body->size()) }, {}, {});
            return nullptr;
        }
        if (destination.has_value() || !((path == "/next"sv && !query.has_value())
                || (path == "/stock"sv && query.has_value() && query->starts_with("item="sv) && query->length() <= 64))) {
            complete(false, {}, "unsupported fixture endpoint"sv, {});
            return nullptr;
        }
        auto reference = query.has_value() ? String::formatted("{}?{}", path, *query) : String::from_utf8(path);
        if (reference.is_error()) {
            complete(false, {}, "invalid reference"sv, {});
            return nullptr;
        }
        pending = Pending { m_id, ++last_serial, reference.release_value(),
            move(headers), move(data), move(complete) };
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
        if (!pending.has_value() || pending->id != id)
            return;
        if (pending->taken)
            pending->aborted = true;
        else
            pending.clear();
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

void pump()
{
    auto& loop = Web::HTML::main_thread_event_loop();
    for (unsigned i = 0; i < 32; ++i) {
        auto dispatched = Core::ThreadEventQueue::current().process();
        if (ready(loop))
            loop.process();
        else if (!dispatched)
            break;
    }
}

bool taken(lb_page* page, uint64_t serial)
{
    return is_open_page(page) && pending.has_value() && pending->taken && pending->serial == serial;
}
}

bool set_address(Web::DOM::Document& document, uint8_t const* data, size_t length)
{
    if (!data || !length || length > (1u << 20))
        return false;
    StringView input { data, length };
    if (input == "about:blank"sv)
        return document.url().serialize() == input;
    auto parsed = URL::Parser::basic_parse(input);
    if (!parsed.has_value() || parsed->includes_credentials() || parsed->serialize() != input)
        return false;
    auto& url = *parsed;
    if (url.scheme() == "http"sv && url.serialized_host() == "127.0.0.1"sv) {
        document.set_origin(url.origin());
        allowed_origin = url.origin();
    } else if (!input.starts_with("data:text/html,"sv) || !document.origin().is_opaque()) {
        return false;
    }
    // Each data document keeps the fresh worker's unique opaque origin.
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

void install_requests()
{
    auto& agent = Web::HTML::surrounding_agent();
    if (!agent.fetch_executor)
        agent.fetch_executor = Web::Fetch::Fetching::create_inline_fetch_executor(agent.network_activity_observers);
    Engine::FetchExecutorServices services {
        .event_loop = Core::EventLoop::current_weak(),
        .known_hsts_host_provider = agent.fetch_executor->known_hsts_host_provider(),
        .authentication_entries = agent.fetch_executor->authentication_entries(),
        .preflight_cache = agent.fetch_executor->preflight_cache(),
    };
    agent.fetch_executor = Engine::InlineFetchExecutor::create(move(services), make<HostEngine>());
    // Let the platform start the user agent style index during bootstrap.
    pump();
}

void pump_requests()
{
    pump();
}

void clear_requests()
{
    pending.clear();
    allowed_origin.clear();
}

int lb_take_request(lb_page* page, uint64_t* serial, uint8_t* path, size_t capacity, size_t* written)
{
    if (!is_open_page(page) || !serial || !path || !written)
        return 1;
    *serial = 0;
    *written = 0;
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
    if (!pending.has_value() || pending->taken)
        return 0;
    *written = pending->path.bytes().size();
    if (*written > capacity)
        return 3;
    memcpy(path, pending->path.bytes().data(), *written);
    *serial = pending->serial;
    pending->taken = true;
    return 0;
}

#ifdef LB_MANUAL_TICK
bool missing_image()
{
    return image_unavailable;
}

int lb_next_wake(lb_page* page, uint32_t* milliseconds)
{
    auto* document = open_document(page);
    if (!document || !milliseconds)
        return 1;
    auto& loop = Web::HTML::main_thread_event_loop();
    if ((pending.has_value() && pending->aborted) || Core::ThreadEventQueue::current().has_pending_events()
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

int lb_check_request(lb_page* page, uint64_t serial, int* active)
{
    if (!active || !taken(page, serial))
        return 1;
    pump();
    *active = !pending->aborted;
    return 0;
}

int lb_response(lb_page* page, uint64_t serial, unsigned status, uint8_t const* body, size_t length)
{
    if (!taken(page, serial) || status < 200 || status > 599 || length > (16u << 20)
        || (length && (status == 204 || status == 205 || status == 304))
        || (length && (!body || !Utf8View(StringView(body, length)).validate(AllowLonelySurrogates::No))))
        return 1;
    pump();
    auto request = pending.release_value();
    if (!request.aborted) {
        auto headers = HTTP::HeaderList::create();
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
    if (!taken(page, serial))
        return 1;
    pump();
    auto request = pending.release_value();
    if (!request.aborted) {
        request.complete(false, {}, "network error"sv, {});
        pump();
    }
    return 0;
}
