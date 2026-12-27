#pragma once

#include "probe.h"

namespace Web::DOM {
class Document;
}

void install_requests(Web::DOM::Document&);
bool is_open_page(lb_page*);
void clear_requests();
