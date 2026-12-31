/*
 * Service worker setup and event delivery adapted from Ladybird
 * Services/WebContent/Worker/ServiceWorkerHost.cpp and
 * Libraries/LibWebView/ServiceWorkerRegistry.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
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
#include <LibIPC/Encoder.h>
#include <LibURL/Parser.h>
#include <LibURL/RustIntegration.h>
#include <LibWeb/Bindings/MainThreadVM.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/HTML/Scripting/ClassicScript.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/Fetching.h>
#include <LibWeb/HTML/Scripting/ModuleScript.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/Scripting/WorkerEnvironmentSettingsObject.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/ServiceWorker/ServiceWorkerContainer.h>
#include <LibWeb/ServiceWorker/ServiceWorkerGlobalScope.h>
#include <LibWeb/WebIDL/Promise.h>
#include <LibWebCommon/ContentSecurityPolicy/PolicyList.h>
#include <LibWebCommon/HTML/PolicyContainers.h>
#include <LibWebCommon/HTML/Scripting/SerializedEnvironmentSettingsObject.h>
#include <LibWebCommon/SecureContexts/AbstractOperations.h>

extern "C" bool lb_extension_script(Web::HTML::ClassicScript&, uint8_t);
extern "C" bool lb_dispatch_tab(uint32_t, uint32_t, uint8_t);
extern "C" bool lb_dispatch_command(uint32_t, uint32_t, uint8_t const*, size_t);
extern "C" bool lb_dispatch_worker_event(uint32_t, uint8_t const*, size_t);
extern "C" bool lb_dispatch_external(uint32_t, uint32_t, uint8_t const*, size_t, uint8_t const*, size_t);
extern "C" bool lb_dispatch_extension(uint8_t, uint32_t, uint32_t, uint8_t const*, size_t, bool, uint8_t);

using namespace Web::ServiceWorker;
using Slot = ServiceWorkerRegistrationSlot;
using State = ServiceWorkerState;

namespace {

struct Client {
    Web::HTML::EnvironmentId id;
    GC::Root<Web::HTML::MessagePort> channel;
    ServiceWorkerRegistrationSnapshot registration;
    JobReply pending;
    ReadyReply ready;
};

struct Agent {
    Web::HTML::EnvironmentId client;
    URL::URL url;
    GC::Root<ServiceWorkerGlobalScope> scope;
    ServiceWorkerDescriptor descriptor;
    bool installing { false };
    bool activating { false };
    bool claimed { false };
    bool failed { false };
    lb_registration report { LB_SERVICE_IDLE };
};

NeverDestroyed<Client> client_state;
NeverDestroyed<Agent> agent_state;
auto& client = client_state.get();
auto& agent = agent_state.get();
lb_register_service launch;
u64 next_registration;

ServiceWorkerRegistrationSnapshot initial(URL::URL scope, URL::URL const& script, u64 id)
{
    ServiceWorkerRegistrationSnapshot registration;
    registration.id = id;
    registration.scope_url = move(scope);
    registration.installing_worker = ServiceWorkerDescriptor { id, script, State::Installing };
    return registration;
}

bool register_script(Web::DOM::Document& document, ServiceWorkerJobRequest const& job)
{
    if (!launch || client.channel || next_registration == UINT64_MAX || job.job_type != ServiceWorkerJobType::Register
        || !job.script_url.has_value()
        || job.update_via_cache != ServiceWorkerUpdateViaCache::Imports
        || !job.client.global.has<Web::HTML::HostedEnvironmentSettings::Window>()
        || job.client.id != document.relevant_settings_object().id())
        return false;
    auto const& script = *job.script_url;
    auto scope = URL::Parser::basic_parse("./"sv, script);
    if (!scope.has_value() || scope->serialize() != job.scope_url.serialize()
        || !document.url().serialize().bytes_as_string_view().starts_with(scope->serialize().bytes_as_string_view())
        || script.scheme() != "http"sv
        || script.includes_credentials() || script.fragment().has_value() || script.query().has_value())
        return false;
    auto path = script.serialize_path();
    if (path.contains("//"sv) || path.length() > 4096)
        return false;
    IPC::MessageBuffer settings;
    IPC::Encoder encoder(settings);
    auto id = ++next_registration;
    if (encoder.encode(id).is_error() || encoder.encode(job.client.id).is_error() || encoder.encode(document.url()).is_error()
        || !settings.attachments().is_empty() || settings.data().size() > 4096)
        return false;
    auto channel = Web::HTML::MessagePort::create(document.relevant_settings_object());
    auto module = job.worker_type == Web::HTML::WorkerType::Module;
    if (!launch(channel.ptr(), { path.bytes().data(), path.length() }, { settings.data().data(), settings.data().size() }, module))
        return false;
    client.channel = channel;
    client.id = job.client.id;
    client.registration = initial(scope.release_value(), script, id);
    return true;
}

}

void clear_service()
{
    client = {};
}

void lb_install_service(lb_register_service callback)
{
    launch = callback;
}

void schedule_service(Web::DOM::Document* document, ServiceWorkerJobRequest const& job, JobReply reply)
{
    if (document && job.job_type == ServiceWorkerJobType::Register && job.script_url.has_value()) {
        auto origin = job.script_url->origin();
        if (Web::SecureContexts::is_origin_potentially_trustworthy(origin) == Web::SecureContexts::Trustworthiness::NotTrustworthy
            || !document->origin().is_same_origin(origin) || !document->origin().is_same_origin(job.scope_url.origin())) {
            reply(ServiceWorkerJobResult { ServiceWorkerJobError::SecurityError });
            return;
        }
    }
    if (!document || !register_script(*document, job)) {
        reply(ServiceWorkerJobResult { ServiceWorkerJobError::TypeError });
        return;
    }
    client.pending = move(reply);
}

void await_service(Web::HTML::EnvironmentId const& id, URL::URL const&, ReadyReply reply)
{
    if (id == client.id && client.registration.active_worker.has_value())
        reply(client.registration);
    else if (client.id.is_empty() || client.id == id)
        client.ready = move(reply);
}

void* lb_service_channel(uint64_t id)
{
    return client.channel && id == client.registration.id ? client.channel.ptr() : nullptr;
}

int lb_update_service(lb_registration state)
{
    auto& registration = client.registration;
    if (!client.channel)
        return 1;
    if (state == LB_SERVICE_BAD_TYPE && !client.pending)
        return 1;
    if (state == LB_SERVICE_FAILED || state == LB_SERVICE_BAD_TYPE) {
        if (client.pending) {
            auto reply = move(client.pending);
            auto error = state == LB_SERVICE_BAD_TYPE ? ServiceWorkerJobError::SecurityError : ServiceWorkerJobError::TypeError;
            reply(ServiceWorkerJobResult { error });
        } else if (registration.installing_worker.has_value()) {
            auto descriptor = registration.installing_worker.release_value();
            descriptor.state = State::Redundant;
            service_worker_state_changed(descriptor);
            service_worker_registration_state_changed(registration.id, Slot::Installing, {});
        }
        // ServiceWorkerContainer.ready belongs to the client and can outlive a failed registration.
        client.channel = nullptr;
        client.registration = {};
        return 0;
    }
    if (state == LB_SERVICE_INSTALLING && client.pending) {
        auto reply = move(client.pending);
        reply(ServiceWorkerJobResult { registration });
        service_worker_update_found(registration.id);
        return 0;
    }
    if ((state != LB_SERVICE_ACTIVE && state != LB_SERVICE_CLAIMED)
        || client.pending || !registration.installing_worker.has_value())
        return 1;
    auto descriptor = registration.installing_worker.release_value();
    descriptor.state = State::Installed;
    service_worker_state_changed(descriptor);
    service_worker_registration_state_changed(registration.id, Slot::Installing, {});
    descriptor.state = State::Activating;
    service_worker_state_changed(descriptor);
    service_worker_registration_state_changed(registration.id, Slot::Active, descriptor);
    if (state == LB_SERVICE_CLAIMED)
        service_worker_controller_changed(client.id, descriptor);
    descriptor.state = State::Activated;
    registration.active_worker = descriptor;
    service_worker_state_changed(descriptor);
    if (client.ready) {
        auto reply = move(client.ready);
        reply(registration);
    }
    return 0;
}

namespace {

void begin_install()
{
    agent.report = LB_SERVICE_INSTALLING;
    agent.installing = true;
}

// https://w3c.github.io/ServiceWorker/#run-service-worker-algorithm
void evaluate_service_module(GC::Ptr<Web::HTML::Script> script)
{
    auto* module = as_if<Web::HTML::ModuleScript>(script.ptr());
    if (!module || module->has_error_to_rethrow() || agent.scope->is_async_module(*module)) {
        agent.failed = true;
        return;
    }
    module->settings_object().set_execution_ready(true);
    auto evaluation = module->run(Web::HTML::ModuleScript::PreventErrorReporting::Yes);
    if (Web::WebIDL::promise_state(*evaluation) != Web::WebIDL::PromiseState::Fulfilled) {
        agent.failed = true;
        return;
    }
    begin_install();
}

void activated(void*, bool failed)
{
    if (failed) {
        agent.failed = true;
        return;
    }
    agent.descriptor.state = State::Activated;
    agent.scope->service_worker_state_changed(agent.descriptor);
    agent.report = agent.claimed ? LB_SERVICE_CLAIMED : LB_SERVICE_ACTIVE;
}

void installed(void*, bool failed)
{
    if (failed) {
        agent.failed = true;
        return;
    }
    agent.descriptor.state = State::Installed;
    agent.scope->service_worker_state_changed(agent.descriptor);
    agent.scope->registration_state_changed(Slot::Installing, {});
    agent.descriptor.state = State::Activating;
    agent.scope->service_worker_state_changed(agent.descriptor);
    agent.scope->registration_state_changed(Slot::Active, agent.descriptor);
    agent.activating = true;
}

}

bool claim_service_client()
{
    if (!agent.scope || agent.descriptor.state != State::Activating || agent.failed)
        return false;
    agent.claimed = true;
    return true;
}

static void* start_service(Web::Page& page, URL::URL const& url, ServiceWorkerRegistrationSnapshot const& registration, String text, bool module, Optional<String> preload = {}, bool allow_wasm = false)
{
    agent.descriptor = *registration.installing_worker;
    auto global = GC::Heap::the().allocate<ServiceWorkerGlobalScope>(page);
    agent.scope = global;
    auto realm = Web::Bindings::create_a_new_javascript_realm(Web::HTML::CrossOriginIsolationMode::None, global);
    global->set_url(url);
    global->set_type(module ? Web::HTML::WorkerType::Module : Web::HTML::WorkerType::Classic);
    auto settings = Web::HTML::WorkerEnvironmentSettingsObject::create_for_service_worker(
        page, move(realm), url.origin(), false, url.origin(),
        Web::HighResolutionTime::unsafe_shared_current_time(), Web::HTML::EnvironmentId::generate());
    global->set_service_worker(agent.descriptor);
    global->set_registration(registration);
    auto relay = Web::HTML::MessagePort::create(*settings);
    bind_service_scope(*global, *relay);
    if (module) {
        if (preload.has_value()) {
            using Policy = Web::ContentSecurityPolicy::Policy;
            auto policy = Policy::parse_a_serialized_csp(
                allow_wasm ? "script-src 'self' 'wasm-unsafe-eval'; object-src 'none'"_string : "script-src 'self'; object-src 'none'"_string,
                Policy::Source::Header, Policy::Disposition::Enforce);
            policy->set_self_origin(url.origin());
            settings->policy_container()->csp_list.enforce_policy(policy);
            Web::HTML::TemporaryExecutionContext execution { *settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
            auto script = Web::HTML::ClassicScript::create("extension.js"sv,
                Utf16String::from_utf8(*preload), *settings, url);
            if (script->has_error_to_rethrow() || !lb_extension_script(*script, 0))
                return nullptr;
        }
        allow_worker_requests(url, move(text));
        auto complete = Web::HTML::create_on_fetch_script_complete(GC::Heap::the(), [](GC::Ptr<Web::HTML::Script> script) {
            evaluate_service_module(script);
        });
        GC::Ref<Web::HTML::EnvironmentSettingsObject> fetch_client = settings;
        Web::HTML::fetch_module_worker_script_graph(url, fetch_client, Web::Fetch::Infrastructure::Request::Destination::ServiceWorker,
            *settings, nullptr, complete);
        return relay.ptr();
    }
    allow_worker_requests(url);
    auto script = Web::HTML::ClassicScript::create(url.serialize().to_byte_string(),
        Utf16String::from_utf8(text), *settings, url);
    settings->set_execution_ready(true);
    if (script->has_error_to_rethrow() || !script->run()) {
        clear_requests();
        return nullptr;
    }
    begin_install();
    return relay.ptr();
}
void* lb_run_service(lb_span address, lb_span environment, lb_span source, bool module)
{
    auto* page = agent_page();
    if (!page || !address.data || !environment.data || !source.data || address.length > 4096
        || environment.length > 4096 || source.length > (1u << 20))
        return nullptr;
    StringView input { address.data, address.length };
    auto parsed = URL::Parser::basic_parse(input);
    if (!parsed.has_value() || parsed->scheme() != "http"sv || parsed->includes_credentials()
        || parsed->fragment().has_value() || parsed->query().has_value() || parsed->serialize() != input)
        return nullptr;
    auto const& url = *parsed;
    FixedMemoryStream stream(ReadonlyBytes { environment.data, environment.length });
    Queue<IPC::Attachment> attachments;
    IPC::Decoder decoder(stream, attachments);
    auto registration_id = decoder.decode<u64>();
    auto id = decoder.decode<Web::HTML::EnvironmentId>();
    auto owner = decoder.decode<URL::URL>();
    auto scope = URL::Parser::basic_parse("./"sv, url);
    auto text = String::from_utf8(StringView { source.data, source.length });
    if (registration_id.is_error() || !registration_id.value() || id.is_error() || owner.is_error() || !stream.is_eof() || !scope.has_value() || text.is_error()
        || !url.origin().is_same_origin(owner.value().origin())
        || !owner.value().serialize().bytes_as_string_view().starts_with(scope->serialize().bytes_as_string_view()))
        return nullptr;

    auto registration = initial(scope.release_value(), url, registration_id.value());
    agent.client = id.release_value();
    agent.url = owner.release_value();
    return start_service(*page, url, registration, text.release_value(), module);
}

void* lb_run_extension(lb_span address, lb_span preload, lb_span source, bool allow_wasm)
{
    auto* page = agent_page();
    if (!page || agent.scope || !address.data || !preload.data || !source.data || address.length > 4096
        || !preload.length || !source.length || source.length > (1u << 20) || preload.length > (1u << 20) - source.length)
        return nullptr;
    StringView input { address.data, address.length };
    auto url = URL::Parser::basic_parse(input);
    if (!url.has_value() || !installed_origin(*url) || url->fragment().has_value() || url->query().has_value()
        || url->serialize() != input)
        return nullptr;
    auto scope = URL::Parser::basic_parse("/"sv, *url);
    auto api = String::from_utf8(StringView { preload.data, preload.length });
    auto text = String::from_utf8(StringView { source.data, source.length });
    if (!scope.has_value() || api.is_error() || text.is_error())
        return nullptr;
    agent.client = Web::HTML::EnvironmentId::generate();
    agent.url = *scope;
    return start_service(*page, *url, initial(scope.release_value(), *url, 1), text.release_value(), true, api.release_value(), allow_wasm);
}

static bool active_extension()
{
    return agent.scope && !agent.failed && agent.descriptor.state == State::Activated && installed_origin(agent.url);
}

bool lb_notify_tab(uint32_t tab, uint32_t window, lb_tab_event event)
{
    if (!active_extension() || event < LB_TAB_LOADING || event > LB_TAB_REMOVED)
        return false;
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_tab(tab, window, static_cast<uint8_t>(event));
}

bool lb_notify_command(uint32_t tab, uint32_t window, lb_span name)
{
    if (!active_extension() || !name.data || !name.length || name.length > 64)
        return false;
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_command(tab, window, name.data, name.length);
}

static bool deliver_extension(uint32_t serial, uint32_t tab, lb_span text, lb_extension_kind kind, bool result)
{
    if (!active_extension() || !text.data || (kind == LB_MESSAGE && !result && !text.length) || text.length > 4096)
        return false;
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_extension(0, serial, tab, text.data, text.length, result, static_cast<uint8_t>(kind));
}

static bool notify_worker(uint32_t tab, lb_span details)
{
    if (!active_extension())
        return false;
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_worker_event(tab, details.data, details.length);
}

bool lb_notify_headers(uint32_t tab, lb_span details)
{
    return tab != 0 && notify_worker(tab, details);
}

bool lb_notify_alarm(lb_span details)
{
    return notify_worker(0, details);
}

bool lb_external_message(uint32_t serial, uint32_t tab, lb_span url, lb_span json)
{
    if (!active_extension())
        return false;
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return lb_dispatch_external(serial, tab, url.data, url.length, json.data, json.length);
}

bool lb_extension_request(uint32_t serial, uint32_t tab, lb_span text, lb_extension_kind kind)
{
    if (kind == LB_UNANSWERED || kind == LB_BROADCAST || kind == LB_DOCUMENT_REPLY)
        return false;
    return deliver_extension(serial, tab, text, kind, false);
}

bool lb_extension_result(uint32_t serial, lb_span json)
{
    return deliver_extension(serial, 0, json, LB_MESSAGE, true);
}


void dispatch_service_events()
{
    if (!agent.scope || agent.failed || agent.report != LB_SERVICE_IDLE)
        return;
    if (exchange(agent.installing, false)) {
        dispatch_lifecycle_event(*agent.scope, ServiceWorkerLifecycleEvent::Install, &agent, installed);
        pump_requests();
    }
    if (exchange(agent.activating, false)) {
        dispatch_lifecycle_event(*agent.scope, ServiceWorkerLifecycleEvent::Activate, &agent, activated);
        pump_requests();
    }
}

lb_registration lb_take_service_state()
{
    if (!agent.scope || agent.failed)
        return LB_SERVICE_FAILED;
    return exchange(agent.report, LB_SERVICE_IDLE);
}

bool lb_client_message(lb_page* page, lb_span source, void* channel, lb_span data, lb_client_receive receive)
{
    auto* document = open_document(page);
    if (!document || !installed_origin(document->url()) || !source.data || !source.length || source.length > 4096
        || !channel || !data.data || !data.length || data.length > (16u << 20) || !receive)
        return false;
    StringView address { source.data, source.length };
    auto script = URL::Parser::basic_parse(address);
    if (!script.has_value() || !installed_origin(*script) || !document->origin().is_same_origin(script->origin())
        || script->fragment().has_value() || script->query().has_value() || script->serialize() != address)
        return false;
    auto& settings = document->relevant_settings_object();
    auto origin = document->origin().serialize();
    Web::HTML::TemporaryExecutionContext execution { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    return receive(&settings, source, { origin.bytes().data(), origin.bytes().size() }, channel, data);
}

bool lb_service_message(void* channel, lb_span data, lb_service_receive receive)
{
    if (!agent.scope || agent.failed || agent.descriptor.state != State::Activated || installed_origin(agent.url)
        || !data.data || !data.length || data.length > 4096 || !channel || !receive)
        return false;
    bool handled = false;
    auto name = agent.client.to_string();
    auto address = agent.url.serialize();
    auto id = name.bytes();
    auto url = address.bytes();
    auto& settings = Web::HTML::relevant_settings_object(*agent.scope);
    auto& global = static_cast<Web::DOM::EventTarget&>(*agent.scope);
    URL::RustIntegration::lend_origin_to_ffi(agent.url.origin(), [&](URL::FFI::FfiOrigin const& origin) {
        handled = receive(&settings, &global, { id.data(), id.size() }, { url.data(), url.size() }, &origin, channel, data);
    });
    return handled;
}
