#pragma once

#include <LibWeb/Page/Page.h>

using JobReply = Function<void(IPC::ReplyOr<Web::ServiceWorker::ServiceWorkerJobResult>)>;
using ReadyReply = Function<void(IPC::ReplyOr<Web::ServiceWorker::ServiceWorkerRegistrationSnapshot>)>;

void schedule_service(Web::DOM::Document*, Web::ServiceWorker::ServiceWorkerJobRequest const&, JobReply);
void await_service(Web::HTML::EnvironmentId const&, URL::URL const&, ReadyReply);
bool claim_service_client();
void clear_service();
void dispatch_service_events();

Web::Page* agent_page();
void bind_service_scope(Web::HTML::WorkerGlobalScope&, Web::HTML::MessagePort&);
