/*
 * Page creation adapted from Ladybird Tests/LibWeb/TestInlineStyle.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include "probe.h"
#ifdef LB_PIXELS
#    include "raster.h"
#endif
#include <Tests/LibWeb/TestPageClient.h>
#include <LibCore/EventLoop.h>
#include <LibGC/Root.h>
#include <LibGfx/Font/FontDatabase.h>
#include <LibWeb/Bindings/MainThreadVM.h>
#include <LibWeb/CSS/StyleEngineInput.h>
#include <LibWeb/HTML/HTMLDocument.h>
#include <LibWeb/HTML/LocalTraversableNavigable.h>
#include <LibWeb/HTML/Scripting/ClassicScript.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/XMLSerializer.h>
#include <stdlib.h>
#include <string.h>

struct lb_page {
    GC::Root<Web::HTML::LocalTraversableNavigable> traversable;
    GC::Root<Web::DOM::Document> document;
};

static lb_page active;
static bool initialized;
static bool opened;

int lb_initialize()
{
    if (initialized || setenv("LIBJS_JIT", "off", 1) || setenv("LIBWASM_JIT", "off", 1))
        return 1;
    initialized = true;
    static Core::EventLoop loop;
    Gfx::FontDatabase::install_fonts_of_this_process(StringView(LB_FONT_URI, sizeof(LB_FONT_URI) - 1));
    install_font_plugin();
    (void)Web::Bindings::create_a_window_for_testing();
    auto client = GC::Heap::the().allocate<TestPageClient>();
    auto page = Web::Page::create(client);
    client->m_page = page.ptr();
    auto traversable = Web::HTML::LocalTraversableNavigable::create_a_new_top_level_traversable(page, nullptr, {});
    page->set_top_level_traversable(traversable);
    traversable->set_viewport_size({ LB_WIDTH, LB_HEIGHT });
    active.traversable = traversable;
    auto document = traversable->active_document();
    if (!document)
        return 1;

    Web::CSS::prepare_non_author_stylesheets(*document);
    document->update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
    // Resolve the lazy HTMLDocument bindings without declaring globals or touching the DOM.
    auto script = Web::HTML::ClassicScript::create("startup.js"sv, "void document;"_utf16,
        document->relevant_settings_object(), document->url());
    if (!script->run())
        return 1;
    active.document = document;
    return 0;
}

lb_page* lb_open(uint8_t const* html, size_t length)
{
    if (!active.document || opened || !html || length > (1u << 20))
        return nullptr;
    auto input = Utf16String::from_well_formed_utf8(StringView(html, length));
    if (!input.has_value())
        return nullptr;
    opened = true;
    active.document->remove_all_children();
    active.document->parse_html_from_a_string(input.value());
    active.document->update_layout(Web::DOM::UpdateLayoutReason::InspectDOMTree);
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

int lb_serialize(lb_page* page, uint8_t* output, size_t capacity, size_t* written)
{
    if (!written)
        return 1;
    *written = 0;
    if (page != &active || !opened || !active.document || !output)
        return 1;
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
    constexpr size_t size = LB_WIDTH * LB_HEIGHT * 4;
    if (capacity < size) {
        *written = size;
        return 3;
    }
    if (!rasterize(*page->document, output))
        return 2;
    *written = size;
    return 0;
}
#endif

void lb_close(lb_page* page)
{
    if ((page && page != &active) || !active.traversable)
        return;
    active.traversable->destroy_top_level_traversable();
    active.document = nullptr;
    active.traversable = nullptr;
}
