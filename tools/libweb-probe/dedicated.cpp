/*
 * Dedicated worker setup adapted from Ladybird
 * Services/WebContent/Worker/WorkerHost.cpp.
 * Copyright (c) 2023, Andrew Kaster <akaster@serenityos.org>
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "requests.h"
#include "service.h"
#include <AK/MemoryStream.h>
#include <AK/NeverDestroyed.h>
#include <LibGC/Heap.h>
#include <LibGC/Root.h>
#include <LibIPC/Decoder.h>
#include <LibURL/Parser.h>
#include <LibWeb/Bindings/MainThreadVM.h>
#include <LibWeb/HTML/DedicatedWorkerGlobalScope.h>
#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/HTML/Scripting/ClassicScript.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/Fetching.h>
#include <LibWeb/HTML/Scripting/WorkerEnvironmentSettingsObject.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/Page/Page.h>
#include <LibWebCommon/HTML/PolicyContainers.h>
#include <LibWebCommon/HTML/Scripting/SerializedEnvironmentSettingsObject.h>

namespace {

struct Dedicated {
    GC::Root<Web::Page> page;
    GC::Root<Web::HTML::WorkerGlobalScope> scope;
    GC::Root<Web::HTML::MessagePort> relay;
    bool graph_failed { false };
};

NeverDestroyed<Dedicated> roots;
auto& worker = roots.get();

}

void install_dedicated_page(Web::Page& page)
{
    worker.page = page;
}

Web::Page* agent_page()
{
    return worker.scope ? nullptr : worker.page.ptr();
}

void bind_service_scope(Web::HTML::WorkerGlobalScope& scope, Web::HTML::MessagePort& relay)
{
    worker.scope = scope;
    worker.relay = relay;
}

void* lb_worker_relay()
{
    return worker.relay.ptr();
}

void* lb_run_dedicated(lb_span address, lb_span label, lb_span environment, lb_span source, bool module)
{
    if (!worker.page || worker.scope || !address.data || !environment.data || !source.data
        || !label.data || label.length > 4096 || address.length > 4096 || environment.length > 4096 || source.length > (1u << 20))
        return nullptr;
    StringView input { address.data, address.length };
    auto parsed = URL::Parser::basic_parse(input);
    if (!parsed.has_value() || parsed->scheme() != "http"sv || parsed->includes_credentials()
        || parsed->fragment().has_value() || parsed->serialize() != input)
        return nullptr;
    auto const& url = *parsed;
    FixedMemoryStream stream(ReadonlyBytes { environment.data, environment.length });
    Queue<IPC::Attachment> attachments;
    IPC::Decoder decoder(stream, attachments);
    auto owner = decoder.decode<Web::HTML::SerializedEnvironmentSettingsObject>();
    auto name = String::from_utf8(StringView { label.data, label.length });
    if (owner.is_error() || name.is_error() || !stream.is_eof())
        return nullptr;
    auto outside = owner.release_value();
    if (!outside.global.has<Web::HTML::SerializedWindow>() || !url.origin().is_same_origin(outside.origin))
        return nullptr;
    auto text = String::from_utf8(StringView { source.data, source.length });
    if (text.is_error())
        return nullptr;

    auto scope = GC::Heap::the().allocate<Web::HTML::DedicatedWorkerGlobalScope>(*worker.page);
    worker.scope = *scope;
    auto realm = Web::Bindings::create_a_new_javascript_realm(outside.agent_cluster_cross_origin_isolation_mode, scope);
    scope->set_url(url);
    scope->append_to_owner_set(outside.global.get<Web::HTML::SerializedWindow>().associated_document);
    auto settings = Web::HTML::WorkerEnvironmentSettingsObject::setup(*worker.page, move(realm), outside,
        Web::HighResolutionTime::unsafe_shared_current_time(), outside.origin, Web::HTML::EnvironmentId::generate());
    scope->set_name(Utf16String::from_utf8(name.value()));
    scope->set_type(module ? Web::HTML::WorkerType::Module : Web::HTML::WorkerType::Classic);
    scope->set_cross_origin_isolated_capability(false);
    auto inside = Web::HTML::MessagePort::create(*settings);
    worker.relay = Web::HTML::MessagePort::create(*settings);
    inside->entangle_with(*worker.relay);
    inside->set_message_event_target(*scope);
    scope->set_internal_port(*inside);
    if (module) {
        allow_worker_requests(url, text.release_value());
        auto complete = Web::HTML::create_on_fetch_script_complete(GC::Heap::the(), GC::captures(inside),
            [](auto& port, GC::Ptr<Web::HTML::Script> script) {
                if (!script || script->has_error_to_rethrow()) {
                    worker.graph_failed = true;
                    return;
                }
                script->settings_object().set_execution_ready(true);
                as<Web::HTML::ModuleScript>(*script).run();
                port->enable();
            });
        GC::Ref<Web::HTML::EnvironmentSettingsObject> client = settings;
        Web::HTML::fetch_module_worker_script_graph(url, client, Web::Fetch::Infrastructure::Request::Destination::Worker,
            *settings, nullptr, complete);
        return worker.relay.ptr();
    }
    allow_worker_requests(url);
    settings->set_execution_ready(true);
    auto script = Web::HTML::ClassicScript::create(url.serialize().to_byte_string(),
        Utf16String::from_utf8(text.value()), *settings, url);
    if (script->has_error_to_rethrow() || !script->run()) {
        clear_requests();
        return nullptr;
    }
    inside->enable();
    return worker.relay.ptr();
}

extern "C" int lb_read_script(Web::HTML::ClassicScript&, uint64_t, lb_invocation const*, void*, lb_emit);

int lb_inspect_dedicated(uint8_t const* source, size_t length, void* context, lb_emit emit)
{
    if (!worker.scope || worker.scope->is_closing() || !source || length > (1u << 20) || !emit)
        return 1;
    auto input = Utf16String::from_well_formed_utf8(StringView(source, length));
    if (!input.has_value())
        return 1;
    auto& settings = Web::HTML::relevant_settings_object(*worker.scope);
    auto script = Web::HTML::ClassicScript::create("evaluate.js"sv, input.release_value(), settings, worker.scope->url());
    auto status = lb_read_script(*script, 0, nullptr, context, emit);
    pump_requests();
    return status;
}

int lb_step_dedicated(uint32_t* delay)
{
    if (!worker.scope || !delay || worker.scope->is_closing())
        return 1;
    lb_fire_expired_timers();
    pump_requests();
    if (worker.graph_failed)
        return -1;
    // Install and activate listeners may register the next timer in waitUntil().
    dispatch_service_events();
    if (worker.scope->is_closing())
        return 1;
    *delay = dedicated_wake_delay();
    return 0;
}
