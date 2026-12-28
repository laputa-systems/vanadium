#pragma once
#include "probe.h"
#include <LibWeb/Forward.h>

struct lb_layer;
bool rasterize(Web::DOM::Document&, uint8_t*);
bool rasterize_at(Web::DOM::Document&, uint8_t*, int width, int height, bool whole_document, lb_layer* = nullptr);
