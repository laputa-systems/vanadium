use js_engine::{Buf, Context, Stop};
use web_page::{Answer, Error, FormResponse, Host, Page, Resource};

struct Inline;

impl Host for Inline {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, _: &str, _: web_page::Destination) -> Result<Resource<Self::Bytes>, Error> {
        panic!("unexpected resource")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected submission")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected message")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("unexpected answer")
    }
}

fn source(script: &str) -> Buf<u16> {
    let mut units = Buf::new();
    for unit in script.encode_utf16() { units.push(unit); }
    units
}

fn check(page: &Page<'_>, script: &str) {
    assert_eq!(page.evaluate(source(script).as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

#[test]
fn node_arguments_precede_pre_insertion_and_document_constraints() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><body><div>A</div><p>B</p><!--comment-->";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let original = page.serialize().unwrap();
    check(&page, "let body = document.body, div = body.firstChild, text = div.firstChild, p = div.nextSibling; \
        let html = document.documentElement, dt = document.doctype, comment = body.lastChild; \
        let original = DOMException; Object.defineProperty(window, 'DOMException', {get(){throw 1}}); \
        let d = Object.getOwnPropertyDescriptor(Node.prototype, 'insertBefore'); \
        d.enumerable && d.writable && d.configurable && d.value.length === 2 && d.value.name === 'insertBefore' && \
        body.appendChild.name === 'appendChild' && body.appendChild.length === 1");
    for call in [
        "body.appendChild()", "body.appendChild(null)", "body.appendChild({nodeType:1})",
        "body.appendChild.call({},div)", "body.insertBefore(div)", "text.insertBefore(div,{})",
        "div.insertBefore(null,null)", "div.insertBefore(body,1)", "body.insertBefore.call(null,p,div)",
    ] {
        check(&page, &format!("try {{ {call}; false }} catch (e) {{ e instanceof TypeError }}"));
    }
    for call in [
        "text.appendChild(p)", "div.insertBefore(body,p)", "p.appendChild(p)", "body.appendChild(document)",
        "body.appendChild(dt)", "document.appendChild(html)", "document.insertBefore(html,html)",
        "document.insertBefore(html,null)", "document.insertBefore(dt,dt)", "document.appendChild(dt)",
        "document.insertBefore(dt,html)", "document.appendChild(text)", "document.appendChild(p)",
    ] {
        check(&page, &format!("try {{ {call}; false }} catch (e) {{ e instanceof original && \
            e.name === 'HierarchyRequestError' && e.code === 3 && e.code === original.HIERARCHY_REQUEST_ERR }}"));
    }
    for call in ["p.insertBefore(div,text)", "body.insertBefore(p,dt)", "document.insertBefore(text,p)"] {
        check(&page, &format!("try {{ {call}; false }} catch (e) {{ e instanceof original && \
            e.name === 'NotFoundError' && e.code === 8 && e.code === original.NOT_FOUND_ERR }}"));
    }
    check(&page, "body.insertBefore(div,div) === div && body.insertBefore(div,p) === div && \
        body.appendChild(comment) === comment && body.insertBefore(comment,undefined) === comment");
    assert_eq!(page.serialize().unwrap(), original);
    check(&page, "document.insertBefore(comment, dt) === comment && document.firstChild === comment && \
        comment.parentNode === document && body.insertBefore(comment,null) === comment");
    assert_eq!(page.serialize().unwrap(), original);
}

#[test]
fn borrowed_methods_keep_the_exception_realm_and_do_not_adopt_foreign_nodes() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body><p></p><div></div>";
    let a = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let b = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let insert = a.evaluate(source("Node.prototype.insertBefore").as_slice()).unwrap();
    let prototype = a.evaluate(source("DOMException.prototype").as_slice()).unwrap();
    let foreign = a.evaluate(source("document.body.firstChild").as_slice()).unwrap();
    let body = b.evaluate(source("document.body").as_slice()).unwrap();
    let local = b.evaluate(source("document.body.firstChild").as_slice()).unwrap();
    cx.heap().collect();
    let error = cx.call(insert, body, &[local, foreign]).unwrap_err().exception().unwrap();
    assert!(cx.prototype(error).unwrap().same_bits(prototype));
    assert_eq!(cx.get(error, cx.key("code").unwrap()).unwrap().as_number(), Some(8.));
    assert!(cx.call(insert, body, &[foreign, local]).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("cross-document adoption")));
    assert_eq!(a.serialize().unwrap(), b.serialize().unwrap());
    assert!(cx.call(insert, body, &[local, js_engine::Value::null()]).unwrap().same_bits(local));
    check(&a, "document.body.firstChild.nodeName === 'P'");
    check(&b, "document.body.lastChild.nodeName === 'P'");
}

#[test]
fn retained_subtree_lists_and_snapshots_survive_moves_and_collection() {
    let cx = Context::new(32 << 20, true).unwrap();
    let html = b"<body><div><p id=item>text</p></div><section><p></p></section>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let initial = page.snapshot().unwrap();
    check(&page, "let body = document.body, div = body.firstChild, section = body.lastChild, p = div.firstChild; \
        let text = p.firstChild, old = document.querySelectorAll('p'), live = div.childNodes, next = section.childNodes; \
        live[0] === p && old[0] === p && next[0] === old[1] && section.appendChild(p) === p");
    cx.heap().collect();
    check(&page, "live === div.childNodes && live.length === 0 && live.item(0) === null && live[0] === undefined && \
        next.length === 2 && next[1] === p && old[0] === p && old[1] === next[0] && text.parentNode === p && \
        p.parentNode === section && section.contains(text) && !div.contains(p) && text.isConnected && \
        p === document.getElementById('item') && document.querySelector('section > p') === old[1] && \
        p.matches('section > p') && p.closest('section') === section");
    let moved = page.snapshot().unwrap();
    let current = moved.as_slice();
    assert!(current.iter().map(|n| n.key.get()).eq([1, 2, 3, 4, 5, 8, 9, 6, 7]));
    assert_eq!(current[7].parent, 5);
    assert_eq!(current[8].parent, 7);
    assert_eq!(page.outer_html(5).unwrap(), "<section><p></p><p id=\"item\">text</p></section>");
    check(&page, "section.querySelector({toString(){body.insertBefore(section,div); return '#item'}}) === p && \
        body.firstChild === section && section.firstChild === old[1] && next.item(1) === p && \
        div.appendChild(p) === p && body.appendChild(section) === section && live[0] === p && next.length === 1");
    assert_eq!(page.snapshot().unwrap().as_slice(), initial.as_slice());
}

struct Face;

impl web_layout::Font for Face {
    fn metrics(&self) -> web_dom::Result<web_layout::Metrics> {
        Ok(web_layout::Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, _: &str) -> web_dom::Result<&[web_layout::Glyph]> {
        panic!("unexpected text in box-only document")
    }
}

const VIEW: web_page::Viewport = web_page::Viewport { width: 120, height: 80, scale: 1 };

fn mouse(page: &mut Page<'_>, y: f64, action: web_protocol::MouseAction) {
    let input = web_protocol::MouseInput::new(5., y, action).unwrap();
    page.mouse(VIEW, &mut Face, input).unwrap();
}

#[test]
fn capture_moves_the_target_but_bubbling_stays_on_the_original_path() {
    use web_protocol::MouseAction::Move;

    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div><div style='height:20px'></div></div><section></section>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let a = document.body.firstChild, b = a.nextSibling, item = a.firstChild, log = ''; \
        a.addEventListener('mousemove', function(e) { b.appendChild(item); log += 'capture'; }, true); \
        item.addEventListener('mousemove', function(e){ if (e.target === item && this === item) log += 'item'; }); \
        a.addEventListener('mousemove', function(e){ if (item.parentNode === b && this === a) log += 'old'; }); \
        b.addEventListener('mousemove', function(){ log += 'new'; }); true");
    mouse(&mut page, 5., Move);
    cx.heap().collect();
    check(&page, "log === 'captureitemold' && !a.hasChildNodes() && b.firstChild === item");
    mouse(&mut page, 5., Move);
    check(&page, "log === 'captureitemolditemnew'");
}

#[test]
fn reordering_a_sibling_preserves_the_pressed_target_across_collection() {
    use web_protocol::MouseAction::{Press, Release};

    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div id=a style='height:20px'></div><div id=b style='height:20px'></div>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let a = document.body.firstChild, b = a.nextSibling, log = ''; \
        a.addEventListener('mousedown', function(e){ document.body.insertBefore(b,a); log += e.target.id; }); \
        document.addEventListener('mouseup', function(e){ log += e.target.id; }); \
        document.addEventListener('click', function(e){ log += e.target.id; }); true");
    mouse(&mut page, 5., Press { click_count: 1 });
    cx.heap().collect();
    mouse(&mut page, 25., Release { click_count: 1 });
    check(&page, "log === 'aaa' && a.previousSibling === b");
}

#[test]
fn fresh_layout_retargets_boxes_paint_and_scroll_after_reparenting() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><style>body {margin:0} #item {height:180px;background:red} \
        section > #item {height:20px;background:blue}</style>\
        <body><div id=item></div><section></section>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    assert_eq!(page.scroll(VIEW, &mut Face, 0, 120).unwrap().y, 100);
    assert_eq!(&page.render(VIEW).unwrap().as_slice()[..4], &[255, 0, 0, 255]);
    let selector = source("#item");
    let old = page.query_selector(0, selector.as_slice()).unwrap().unwrap();
    let key = page.snapshot().unwrap().as_slice()[old.get() as usize].key;
    check(&page, "let item = document.body.firstChild; document.body.lastChild.appendChild(item) === item");
    assert_eq!(page.viewport(VIEW, &mut Face).unwrap().y, 0);
    check(&page, "window.scrollY === 0");
    let moved = page.query_selector(0, selector.as_slice()).unwrap().unwrap();
    assert_ne!(moved, old);
    assert_eq!(page.snapshot().unwrap().as_slice()[moved.get() as usize].key, key);
    assert_eq!(page.client_rects(VIEW, &mut Face, moved.get()).unwrap().as_slice()[0].height, 20.);
    assert_eq!(page.hit_test(VIEW, &mut Face, 2., 4.).unwrap(), Some(moved));
    assert_ne!(page.hit_test(VIEW, &mut Face, 2., 25.).unwrap(), Some(moved));
    let pixels = page.render(VIEW).unwrap();
    assert_eq!(&pixels.as_slice()[..4], &[0, 0, 255, 255]);
    let offset = 20 * VIEW.width as usize * 4;
    assert_eq!(&pixels.as_slice()[offset..offset + 4], &[255; 4]);
}

#[test]
fn parser_moves_stop_but_dom_content_loaded_can_move_existing_nodes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let early = b"<body>text<script>document.body.appendChild(document.body.firstChild)</script>";
    let error = Page::load(&cx, "/", early, &mut Inline).unwrap_err();
    assert_eq!(error, Error::Unsupported("DOM move during parsing"));
    let html = b"<body><div></div><script>document.addEventListener('DOMContentLoaded',function(){ \
        document.body.appendChild(document.body.firstChild); });</script><p></p>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "document.body.lastChild.nodeName === 'DIV' && document.body.firstChild.nodeName === 'SCRIPT'");
}

#[test]
fn unsupported_html_effects_stop_only_after_validation_without_reordering() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<style>div{color:red}</style><body><div><script>let ran = 1;</script></div><p>x</p><br>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let original = page.serialize().unwrap();
    check(&page, "let body = document.body, div = body.firstChild, script = div.firstChild, p = div.nextSibling; \
        let sheet = document.head.firstChild; \
        try { script.appendChild(div); false } catch (e) { e instanceof DOMException && e.code === 3 }");
    check(&page, "try { p.insertBefore(script,div); false } catch (e) { e instanceof DOMException && e.code === 8 }");
    for expression in [
        "body.appendChild(div)", "p.appendChild(script)", "body.appendChild(sheet)", "p.appendChild(sheet.firstChild)",
        "sheet.appendChild(p.firstChild)", "script.appendChild(p)", "p.appendChild(script.firstChild)",
        "body.lastChild.appendChild(p)", "body.appendChild(document.head)", "document.head.appendChild(body)",
    ] {
        let script = format!("try {{ {expression}; }} catch (e) {{ ran++; }}");
        assert!(page.evaluate(source(&script).as_slice()).is_err(), "{script}");
        assert!(matches!(cx.take_stop(), Some(Stop::Unsupported(_))), "{script}");
        assert_eq!(page.serialize().unwrap(), original);
    }
    check(&page, "ran === 1 && sheet === document.head.firstChild && p.previousSibling === div");
}

#[test]
fn reinserting_the_pressed_node_or_its_ancestor_cancels_the_click_even_without_reordering() {
    use web_protocol::MouseAction::{Press, Release};

    let cx = Context::new(32 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div><div style='height:20px'></div>\
        <div style='height:20px'></div></div><div></div>";
    for trigger in ["mousedown", "mouseup"] {
        for (operation, y, expected) in [
            ("other.insertBefore(b,null)", 5., "duc"),
            ("first.insertBefore(b,a)", 25., "duc"),
            ("first.insertBefore(a,a)", 5., "du"),
            ("first.appendChild(a)", 25., "du"),
            ("other.appendChild(a)", 25., "du"),
            ("other.appendChild(first)", 5., "du"),
            ("try { a.appendChild(first) } catch(e) { if(e.code !== 3) log += '!' }", 5., "duc"),
            ("try { first.insertBefore(a,other) } catch(e) { if(e.code !== 8) log += '!' }", 5., "duc"),
        ] {
            let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
            check(&page, &format!("let first = document.body.firstChild, other = first.nextSibling; \
                let a = first.firstChild, b = a.nextSibling, log = ''; \
                document.addEventListener('mousedown', function(e){{if (e.target === a) log += 'd'}}); \
                document.addEventListener('mouseup', function(e){{if (e.target === a) log += 'u'}}); \
                document.addEventListener('click', function(e){{log += e.target === a ? 'c' : '!'}}); \
                a.addEventListener('{trigger}', function(){{ {operation} }}); true"));
            mouse(&mut page, 5., Press { click_count: 1 });
            cx.heap().collect();
            mouse(&mut page, if trigger == "mouseup" { 5. } else { y }, Release { click_count: 1 });
            let result = format!("log === '{expected}'");
            assert_eq!(page.evaluate(source(&result).as_slice()).unwrap().as_bool(), Some(true), "{trigger} {operation}");
        }
    }
}

#[test]
fn an_interrupted_mouse_turn_clears_the_press_before_the_next_release() {
    use web_protocol::{MouseAction, MouseInput};

    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<body style='margin:0'><div style='height:20px'></div><script></script>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let clicks = 0; document.addEventListener('click', function(){ clicks++ }); \
        document.addEventListener('mousedown', function(){ \
            document.body.insertBefore(document.body.lastChild, document.body.firstChild); \
        }, {once:true}); true");
    let down = MouseInput::new(5., 5., MouseAction::Press { click_count: 1 }).unwrap();
    assert_eq!(page.mouse(VIEW, &mut Face, down), Err(Error::Unsupported("active subtree move")));
    mouse(&mut page, 5., MouseAction::Release { click_count: 1 });
    check(&page, "clicks === 0");
    page.mouse(VIEW, &mut Face, down).unwrap();
    mouse(&mut page, 5., MouseAction::Release { click_count: 1 });
    check(&page, "clicks === 1");
}
