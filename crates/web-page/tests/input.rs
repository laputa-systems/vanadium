use js_engine::{Buf, Context, TerminationFlag};
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, Page, Request, Resource,
    TextResponse, Viewport, run_in};
use web_page::text::{self, Font, Glyph, Metrics};
use web_protocol::{MouseAction, MouseInput, WheelInput};

#[derive(Default)]
struct Offline { dom: String, hooks: Option<web_page::CookieHooks> }

impl Host for Offline {
    type Bytes = &'static [u8];

    fn cookie_hooks(&self) -> Option<web_page::CookieHooks> { self.hooks }

    fn load(&mut self, _: &str, _: &str, _: Destination) -> Result<Resource<Self::Bytes>, Error> {
        panic!("unexpected blocking load")
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected form")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected publication")
    }

    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error> {
        let Answer::Dom(dom) = answer else { panic!("expected serialized document") };
        self.dom = dom.into();
        Ok(())
    }
}

#[derive(Default)]
struct Face { interrupt: Option<TerminationFlag> }

impl Font for Face {
    fn metrics(&self) -> text::Result<Metrics> {
        Ok(Metrics { baseline: 3., line_height: 4., space_advance: 1. })
    }

    fn shape(&mut self, word: &str) -> text::Result<&[Glyph]> {
        if let Some(stop) = &self.interrupt { stop.request(); }
        if word != "a" { return Err(text::Error::Unsupported("test face")); }
        Ok(&[Glyph { id: 1, advance: 2., x_offset: 0., y_offset: 0. }])
    }
}

const VIEW: Viewport = Viewport { width: 120, height: 80, scale: 1 };
const DOWN: MouseAction = MouseAction::Press { click_count: 1 };
const UP: MouseAction = MouseAction::Release { click_count: 1 };

fn send(page: &mut Page<'_>, x: f64, y: f64, action: MouseAction) -> Result<(), Error> {
    page.mouse(VIEW, &mut Face::default(), MouseInput::new(x, y, action).unwrap())
}

fn check(page: &Page<'_>, script: &str) {
    let mut source = Buf::new();
    for unit in script.encode_utf16() { source.push(unit); }
    assert_eq!(page.evaluate(source.as_slice()).unwrap().as_bool(), Some(true), "{script}");
}

#[test]
fn readiness_and_its_jobs_finish_before_presentation() {
    let cx = Context::new(32 << 20, false).unwrap();
    let mut host = Offline::default();
    let html = br#"<script>
        let initial = document.readyState;
        document.addEventListener('readystatechange', function(e) {
            let state = this.readyState;
            queueMicrotask(function() {
                document.body.id = initial + '-' + state;
            });
        });
    </script><body>"#;
    let live = Page::load(&cx, "/", html, &mut host).unwrap();
    let plain = Page::load(&cx, "/", b"", &mut host).unwrap();
    check(&plain, "document.readyState === 'complete' && typeof initial === 'undefined'");
    check(&live, "document.body.id === 'loading-complete' && document.readyState === 'complete'");
    run_in(&cx, Document { path: "/", bytes: html, viewport: VIEW, request: Request::Dom }, &mut host).unwrap();
    assert!(host.dom.contains("<body id=\"loading-complete\">"));
}

#[test]
fn press_controls_count_and_each_event_drains_jobs_in_its_own_window() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div id="item" style="height:20px">a</div>
    <script>
        let log = '', item = document.getElementById('item');
        function record(e) {
            if (!e.isTrusted || e.view !== window || e.button !== 0) throw 1;
            log += e.type + e.detail + e.buttons + e.target.nodeName + e.clientX + ',' + e.clientY;
            e.preventDefault();
            queueMicrotask(function() { throw 2; });
            queueMicrotask(function() { log += '!'; });
        }
        document.addEventListener('mousemove', record);
        document.addEventListener('mousedown', record);
        document.addEventListener('mouseup', record);
        document.addEventListener('click', record);
        document.addEventListener('dblclick', record);
    </script>"#;
    let mut first = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    let mut second = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    send(&mut first, 4.9, 7.25, MouseAction::Press { click_count: 2 }).unwrap();
    send(&mut second, 4., 7., UP).unwrap();
    cx.heap().collect();
    send(&mut first, -0.01, -1.1, MouseAction::Move).unwrap();
    send(&mut first, 4.5, 8.75, MouseAction::Release { click_count: 0 }).unwrap();
    check(&first, "log === 'mousedown21DIV4,7!mousemove00HTML-1,-2!mouseup20DIV4,8!click20DIV4,8!dblclick20DIV4,8!'");
    check(&second, "log === 'mouseup00DIV4,7!'");
    send(&mut second, 0., 0., MouseAction::Press { click_count: 0 }).unwrap();
    send(&mut second, 0., 0., UP).unwrap();
    check(&second, "log === 'mouseup00DIV4,7!mousedown01DIV0,0!mouseup00DIV0,0!'");
    send(&mut second, 3., 1., MouseAction::Press { click_count: 3 }).unwrap();
    send(&mut second, 3., 1., UP).unwrap();
    check(&second, "log === 'mouseup00DIV4,7!mousedown01DIV0,0!mouseup00DIV0,0!mousedown31DIV3,1!mouseup30DIV3,1!click30DIV3,1!'");
}

#[test]
fn reflow_retargets_release_and_activates_the_deepest_shared_ancestor() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = br#"<style>body {margin:0} div {height:20px} .gone {display:none}</style>
    <section><div id="a"></div><div id="b"></div></section><script>
        let log = '';
        let a = document.getElementById('a');
        a.addEventListener('mousedown', function() {
            queueMicrotask(function(){ a.className = 'gone'; });
        });
        document.addEventListener('mouseup', function(e){ log += e.target.id; });
        document.addEventListener('click', function(e){ log += e.target.nodeName; });
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    let before = page.layout_with_text(VIEW, &mut Face::default()).unwrap().boxes().len();
    send(&mut page, 1., 1., DOWN).unwrap();
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "log === 'bSECTION'");
    assert_eq!(page.layout_with_text(VIEW, &mut Face::default()).unwrap().boxes().len(), before - 1);
    send(&mut page, 1., 1., DOWN).unwrap();
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "log === 'bSECTIONbDIV'");
}

#[test]
fn callbacks_can_queue_requests_at_completion_and_on_click() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div id="item" style="height:10px"></div>
    <script>
        function load(path) {
            let x = new XMLHttpRequest();
            x.open('GET', path);
            x.onload = function() { document.body.id += this.responseText; };
            x.send();
        }
        document.addEventListener('readystatechange', function() { load(this.readyState === 'complete' ? 'ready' : this.readyState); });
        document.getElementById('item').addEventListener('click', function() {
            queueMicrotask(function() { load('clicked'); });
        });
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    send(&mut page, 4., 4., DOWN).unwrap();
    send(&mut page, 4., 4., UP).unwrap();
    for path in ["interactive", "ready", "clicked"] {
        let request = page.take_request().unwrap().unwrap();
        assert_eq!(request.reference, path);
        page.complete_request(request.serial, Ok(TextResponse { status: 200, text: path })).unwrap();
    }
    assert_eq!(page.take_request(), Ok(None));
    check(&page, "document.body.id === 'interactivereadyclicked'");
    let mut host = Offline::default();
    let document = Document { path: "/", bytes: html, viewport: VIEW, request: Request::Dom };
    assert_eq!(run_in(&cx, document, &mut host), Err(Error::Unsupported("asynchronous page requests")));
    assert_eq!(host.dom, "");
}

#[test]
fn geometry_errors_and_interruption_run_no_callbacks_and_clear_the_press() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div>a</div><script>
        let log = '';
        document.addEventListener('mousedown', function() { log += 'D'; });
        document.addEventListener('mouseup', function() { log += 'U'; });
        document.addEventListener('click', function() { log += 'C'; });
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    let down = MouseInput::new(1., 1., DOWN).unwrap();
    for invalid in [Viewport { width: 0, ..VIEW }, Viewport { height: u32::MAX, ..VIEW }] {
        assert_eq!(page.mouse(invalid, &mut Face::default(), down), Err(Error::Limit));
    }
    cx.termination_flag().request();
    assert_eq!(send(&mut page, 1., 1., DOWN), Err(Error::Interrupted));
    let mut face = Face { interrupt: Some(cx.termination_flag()) };
    assert_eq!(page.mouse(VIEW, &mut face, down), Err(Error::Interrupted));
    check(&page, "log === ''");
    send(&mut page, 1., 1., DOWN).unwrap();
    assert_eq!(page.mouse(VIEW, &mut face, MouseInput::new(1., 1., UP).unwrap()), Err(Error::Interrupted));
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "log === 'DU'");
    for (markup, feature) in [("other", "test face"), ("<span style='padding:1px'>a</span>", "inline decoration or spacing")] {
        let html = format!("<body style='margin:0'><div>{markup}</div><script>
            let calls = 0; document.addEventListener('mousedown', function() {{ calls++; }});
        </script>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
        assert_eq!(send(&mut page, 1., 1., DOWN), Err(Error::Unsupported(feature)));
        check(&page, "calls === 0");
    }
}

#[test]
fn mouseup_job_stop_prevents_click_and_double_click() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div style="height:10px"></div><script>
        let calls = 0;
        document.addEventListener('mouseup', function() {
            queueMicrotask(function() { new Event('stop'); });
        }, {once: true});
        document.addEventListener('click', function() { calls++; });
        document.addEventListener('dblclick', function() { calls++; });
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    send(&mut page, 1., 1., MouseAction::Press { click_count: 2 }).unwrap();
    assert_eq!(send(&mut page, 1., 1., UP), Err(Error::Unsupported("script event construction")));
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "calls === 0");
}

#[test]
fn fractional_border_edges_overlap_and_viewport_fallback_use_css_pixels() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<!doctype html><style>
        body {margin:0} div {height:10px;width:9.5px;border:1px solid} .overlap {margin-top:-2px}
        </style><div id="a"></div><div id="b" class="overlap"></div>
        <script>
            let log = '';
            document.addEventListener('mousemove', function(e) { log += e.target.id || e.target.nodeName; });
        </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    for (x, y) in [(0., 0.), (11.49, 2.), (11.5, 2.), (1., 10.), (1., 22.), (120., 10.)] {
        send(&mut page, x, y, MouseAction::Move).unwrap();
    }
    check(&page, "log === 'aaBODYbHTMLHTML'");
}

#[test]
fn inline_hits_follow_each_line_and_click_uses_the_shared_span() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div style="width:5px">
        a <span id="s">a <span id="t">a a</span> a</span> a</div>
        <script>
            let log = '';
            function record(e) { log += e.target.id || e.target.nodeName; }
            document.addEventListener('mousemove', record);
            document.addEventListener('click', record);
        </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    for (x, y) in [(0., 1.), (3., 1.), (1., 5.), (4., 5.), (0., 9.), (4., 9.),
        (1., 7.), (1., 7.01), (1., 9.), (1.01, 9.)] {
        send(&mut page, x, y, MouseAction::Move).unwrap();
    }
    send(&mut page, 1., 5., DOWN).unwrap();
    send(&mut page, 1., 9., UP).unwrap();
    check(&page, "log === 'DIVsttsDIVtssDIVs'");
}

#[test]
fn mouse_probes_one_pixel_after_rounding_to_the_layout_grid() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<div style="width:11.5px"><span>a</span></div>
        <script>
            let log = '';
            document.addEventListener('mousemove', function(e) { log += e.target.nodeName + ' '; });
        </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    for (x, y) in [(7., 9.), (7.01, 9.), (9., 7.), (9., 7.01), (9.99, 9.), (9.999, 9.),
        (19.49, 9.), (19.499, 9.), (9., 11.99), (9., 12.)] {
        send(&mut page, x, y, MouseAction::Move).unwrap();
    }
    check(&page, "log === 'HTML SPAN HTML SPAN SPAN DIV DIV BODY SPAN HTML '");
}

#[test]
fn menu_binds_on_dom_content_loaded_and_counts_window_registrations() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><div id="item" style="height:10px"></div>
    <script>
        let log = '', item = document.getElementById('item');
        function capture(e) {
            if (this === window && e.currentTarget === window && e.target === item && e.eventPhase === 1)
                log += 'C';
        }
        function bubble(e) {
            if (this === window && e.currentTarget === self && e.target === item && e.eventPhase === 3)
                log += 'B';
        }
        addEventListener('DOMContentLoaded', function(e) {
            if (document.readyState !== 'interactive' || e.target !== document) return;
            log += 'D';
            item.addEventListener('click', function(e) {
                log += 'T';
                e.preventDefault();
                this.className = 'open';
            }, {once:true});
        }, {once:true});
        window.addEventListener('load', function(e) {
            if (e.target === document && document.readyState === 'complete') log += 'L';
        }, {once:true});
        window.addEventListener('click', capture, true);
        window.addEventListener('click', capture, {capture:true, once:true});
        self.addEventListener('click', bubble);
    </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    check(&page, "log === 'DL' && window instanceof Window && window instanceof EventTarget &&
        Object.getPrototypeOf(window) === Window.prototype &&
        addEventListener === EventTarget.prototype.addEventListener");
    assert_eq!(page.counters().unwrap().1, 3);
    cx.heap().collect();
    send(&mut page, 1., 1., DOWN).unwrap();
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "log === 'DLCTB' && item.className === 'open'");
    assert_eq!(page.counters().unwrap().1, 2);
    check(&page, "removeEventListener('click', bubble); true");
    send(&mut page, 1., 1., DOWN).unwrap();
    send(&mut page, 1., 1., UP).unwrap();
    check(&page, "log === 'DLCTBC'");
    assert_eq!(page.counters().unwrap().1, 1);
}

#[test]
fn mouse_hits_scrolled_content_with_client_coordinates_and_reflows_after_callbacks() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = br#"<style>body{margin:0} #space{height:150px} #item{height:20px;margin-left:130px;width:30px}
        #narrow #item{margin-left:0} #short #space{display:none} #short #item{margin-left:0}</style>
        <div id=space></div><div id=item></div>
        <script>
            let log = '';
            document.addEventListener('mousedown', function(e) {
                log += e.target.id + ':' + e.clientX + ',' + e.clientY;
                queueMicrotask(function(){ document.body.id = 'narrow'; });
                let xhr = new XMLHttpRequest();
                xhr.open('GET', '/done');
                xhr.onload = function(){ document.body.id = this.responseText; };
                xhr.send();
            });
        </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    let mut face = Face::default();
    let m = page.scroll(VIEW, &mut face, 999, 999).unwrap();
    assert_eq!((m.x, m.y), (55, 105));
    assert_eq!(send(&mut page, 106., 47., DOWN), Err(Error::Unsupported("scrollbar mouse input")));
    send(&mut page, 78.5, 48.25, DOWN).unwrap();
    let m = page.viewport(VIEW, &mut face).unwrap();
    assert_eq!((m.x, m.y), (0, 90));
    let request = page.take_request().unwrap().unwrap();
    page.complete_request(request.serial, Ok(TextResponse { status: 200, text: "short" })).unwrap();
    let m = page.viewport(VIEW, &mut face).unwrap();
    assert_eq!((m.x, m.y, m.client_width), (0, 0, 120));
    check(&page, "log === 'item:78,48'");
}

const DESKTOP: Viewport = Viewport { width: 800, height: 600, scale: 1 };
const BLOCKS: &str = "<!doctype html><body style='margin:0'><div id=pad style='height:100px;background:orange'></div>\
    <div id=rest style='width:1800px;height:1200px'></div>";

fn wheel(page: &mut Page<'_>, dx: f64, dy: f64) -> Result<(), Error> {
    page.wheel(DESKTOP, &mut Face::default(), WheelInput::new(20.75, 10.375, dx, dy).unwrap())
}

#[test]
fn wheel_cancellation_coordinates_and_following_click_match_hydrogen() {
    let cx = Context::new(32 << 20, false).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let stop = true, saved, record, clicked;
        document.addEventListener('wheel', e => {
            saved = e;
            record = e.target.id + ':' + e.clientX + ',' + e.clientY + ':' + e.deltaX + ',' + e.deltaY +
                ':' + e.deltaMode + ':' + e.isTrusted + ',' + e.cancelable + ':' + scrollX + ',' + scrollY;
            if (stop) e.preventDefault();
        }, {passive:false});
        window.addEventListener('wheel', e => { record += ':' + e.defaultPrevented }, {passive:false});
        document.addEventListener('click', e => { clicked = e.target.id + ':' + e.pageY });
    </script>"#;
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
    wheel(&mut page, 0., 200.).unwrap();
    check(&page, "record === 'pad:20,10:0,200:0:true,true:0,0:true' && scrollY === 0");
    check(&page, "saved instanceof WheelEvent && saved instanceof MouseEvent && saved instanceof UIEvent && \
        saved instanceof Event && saved.composed && saved.bubbles && saved.view === window && saved.detail === 0 && \
        saved.deltaZ === 0 && saved.wheelDeltaX === 0 && saved.wheelDeltaY === -120 && saved.wheelDelta === -120 && \
        saved.button === 0 && saved.buttons === 0 && saved.eventPhase === 0 && saved.currentTarget === null && \
        saved.DOM_DELTA_PIXEL === 0 && WheelEvent.DOM_DELTA_LINE === 1 && WheelEvent.DOM_DELTA_PAGE === 2");
    check(&page, "try { Object.getOwnPropertyDescriptor(WheelEvent.prototype,'deltaX').get.call({}); false } \
        catch(e) { e instanceof TypeError }");
    check(&page, "stop = false; true");
    wheel(&mut page, 0., 200.).unwrap();
    check(&page, "record === 'pad:20,10:0,200:0:true,true:0,0:false' && scrollY === 200");
    wheel(&mut page, 12.5, 34.75).unwrap();
    cx.heap().collect();
    check(&page, "record === 'rest:20,10:12.5,34.75:0:true,true:0,200:false' && saved.pageX === 20 && saved.pageY === 210");
    for (dx, dy, x, y) in [(0.125,0.25,13,235), (-8.,-12.,5,223), (-10000.,10000.,0,715), (0.,0.,0,715)] {
        wheel(&mut page, dx, dy).unwrap();
        let m = page.viewport(DESKTOP, &mut Face::default()).unwrap();
        assert_eq!((m.client_width, m.client_height, m.x, m.y), (785,585,x,y));
        check(&page, &format!("scrollX === {x} && scrollY === {y}"));
    }
    for action in [DOWN, UP] {
        page.mouse(DESKTOP, &mut Face::default(), MouseInput::new(20., 10., action).unwrap()).unwrap();
    }
    check(&page, "clicked === 'rest:725'");
}

#[test]
fn wheel_passive_defaults_and_scroll_phases_preserve_job_order() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let log = '', pad = document.getElementById('pad');
        function record(e) {
            e.preventDefault();
            log += 'w' + scrollY + e.cancelable + e.defaultPrevented;
            queueMicrotask(() => { log += 'j' + scrollY });
        }
        document.addEventListener('wheel',record);
        window.addEventListener('scroll', e => { log += 'c' + e.eventPhase }, true);
        document.addEventListener('scroll', e => {
            if(e.target === document && e.bubbles && !e.cancelable && e.isTrusted) log += 's' + scrollY;
            queueMicrotask(() => { log += 'j' });
        });
        window.addEventListener('scroll', e => { log += 'b' + e.eventPhase });
    </script>"#;
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
    wheel(&mut page, 0., 10.).unwrap();
    check(&page, "log === 'w10falsefalsej10c1s10jb3'");
    check(&page, "log = ''; document.removeEventListener('wheel',record); \
        window.addEventListener('wheel',record,{passive:true,once:true}); true");
    wheel(&mut page, 0., 10.).unwrap();
    check(&page, "log === 'w20falsefalsej20c1s20jb3'");
    check(&page, "log = ''; pad.addEventListener('wheel',record); true");
    wheel(&mut page, 0., 10.).unwrap();
    check(&page, "log === 'w20truetruej20' && scrollY === 20");
    check(&page, "log = ''; pad.removeEventListener('wheel',record); \
        pad.addEventListener('wheel', () => queueMicrotask(() => { log += 'j' + scrollY })); true");
    wheel(&mut page, 0., 10.).unwrap();
    check(&page, "log === 'j20c1s30jb3'");
}

#[test]
fn wheel_motion_accumulates_and_skips_dispatch_outside_the_client() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let wheels = 0, scrolls = 0, buttons, click;
        document.addEventListener('wheel', e => { wheels++; buttons = e.buttons }, {passive:false});
        window.addEventListener('scroll', () => scrolls++);
        document.addEventListener('click', e => { click = e.target.id });
    </script>"#;
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
    for (dx, dy, x, y, scrolls) in [
        (30.,40.,30,40,1), (0.25,0.25,30,40,1), (0.25,0.25,31,41,2),
        (0.25,0.25,31,41,2), (0.25,0.25,31,41,2), (-0.5,-0.5,31,41,2),
        (-0.5,-0.5,30,40,3), (-0.5,-0.5,30,40,3), (-0.5,-0.5,29,39,4),
        (0.5,-1.5,30,38,5), (-2.5,3.5,27,41,6),
    ] {
        wheel(&mut page, dx, dy).unwrap();
        check(&page, &format!("scrollX === {x} && scrollY === {y} && scrolls === {scrolls}"));
    }
    check(&page, "wheels === 11");
    for (x, y) in [(-0.1,33.), (-1.,33.), (784.9,33.), (785.,33.), (799.,33.), (800.,33.), (10.,590.), (790.,590.)] {
        page.wheel(DESKTOP, &mut Face::default(), WheelInput::new(x, y, 0., 11.).unwrap()).unwrap();
    }
    check(&page, "wheels === 12 && scrolls === 14 && scrollX === 27 && scrollY === 129");
    page.scroll(DESKTOP, &mut Face::default(), 0, 0).unwrap();
    page.mouse(DESKTOP, &mut Face::default(), MouseInput::new(20., 10., DOWN).unwrap()).unwrap();
    wheel(&mut page, 0., 12.).unwrap();
    page.mouse(DESKTOP, &mut Face::default(), MouseInput::new(20., 10., UP).unwrap()).unwrap();
    check(&page, "click === 'pad' && buttons === 0 && scrollY === 12");
}

#[test]
fn wheel_remeasures_after_blocking_listeners_and_stops_on_host_failure() {
    use web_page::{CookieError, CookieHooks};
    let cx = Context::new(16 << 20, false).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let calls = 0, last = 0;
        document.addEventListener('wheel', e => {
            calls++;
            if(calls === 1) document.getElementById('rest').setAttribute('style','height:600px');
            if(calls === 2) document.cookie;
        }, {passive:false});
        window.addEventListener('scroll', () => { last = scrollY });
    </script>"#;
    let hooks = CookieHooks { read: || Err(CookieError::Limit), write: |_| panic!("cookie write") };
    let mut host = Offline { hooks: Some(hooks), ..Offline::default() };
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut host).unwrap();
    let input = WheelInput::new(1., 1., 0., 120.).unwrap();
    for view in [Viewport { width: 0, ..VIEW }, Viewport { height: u32::MAX, ..VIEW }] {
        assert_eq!(page.wheel(view, &mut Face::default(), input), Err(Error::Limit));
    }
    cx.termination_flag().request();
    assert_eq!(wheel(&mut page, 0., 10.), Err(Error::Interrupted));
    check(&page, "calls === 0 && last === 0");
    wheel(&mut page, 0., 300.).unwrap();
    check(&page, "calls === 1 && last === 100 && scrollY === 100");
    assert_eq!(wheel(&mut page, 0., -70.), Err(Error::Limit));
    assert_eq!(page.cookie_error(), Some(CookieError::Limit));
    check(&page, "calls === 2 && last === 100 && scrollY === 100");
    wheel(&mut page, 0., -70.).unwrap();
    check(&page, "calls === 3 && last === 30 && scrollY === 30");
}

#[test]
fn wheel_listener_changes_take_effect_during_bubbling_under_collection() {
    let cx = Context::new(32 << 20, true).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let pad = document.getElementById('pad'), order = '', held;
        function gone() { order += 'removed' }
        document.addEventListener('wheel', gone);
        pad.addEventListener('wheel', e => {
            held = e;
            order += e.eventPhase;
            document.removeEventListener('wheel', gone);
            document.addEventListener('wheel', e => {
                order += e.eventPhase;
                queueMicrotask(() => e.preventDefault());
            }, {once:true, passive:false});
        }, {once:true});
        window.addEventListener('wheel', e => { order += ':' + e.defaultPrevented });
    </script>"#;
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
    wheel(&mut page, 5., 12.).unwrap();
    cx.heap().collect();
    check(&page, "order === '23:true' && held.target === pad && held.deltaX === 5 && held.defaultPrevented && scrollY === 0");
    wheel(&mut page, 5., 12.).unwrap();
    check(&page, "order === '23:true:false' && scrollY === 12 && held.target === pad");
}

#[test]
fn wheel_passive_page_coordinates_and_mutated_scroll_range_match_hydrogen() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = BLOCKS.to_owned() + r#"<script>
        let pad = document.getElementById('pad'), rest = document.getElementById('rest'), held;
        document.addEventListener('wheel', e => { held = e; e.preventDefault() });
    </script>"#;
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Offline::default()).unwrap();
    wheel(&mut page, 25., 0.).unwrap();
    check(&page, "held.pageX === 45 && held.pageY === 10 && held.wheelDelta === -120 && !held.cancelable");
    wheel(&mut page, -12., 0.).unwrap();
    check(&page, "held.pageX === 33 && held.wheelDeltaX === 120 && held.wheelDelta === 120");
    wheel(&mut page, 0., 40.).unwrap();
    check(&page, "held.pageY === 50 && scrollY === 40");
    check(&page, "pad.addEventListener('wheel', () => {}, {passive:false}); true");
    wheel(&mut page, 12.25, 0.).unwrap();
    check(&page, "held.cancelable && !held.defaultPrevented && held.pageX === 33 && scrollX === 25");
    check(&page, "pad.addEventListener('wheel', () => rest.setAttribute('style','width:1800px;height:20px'), \
        {once:true}); true");
    wheel(&mut page, 0., 50.).unwrap();
    check(&page, "scrollX === 25 && scrollY === 0 && held.pageY === 50");
    check(&page, "pad.addEventListener('wheel', () => rest.setAttribute('style','width:1800px;height:1600px'), \
        {once:true}); true");
    wheel(&mut page, 0., 50.).unwrap();
    check(&page, "scrollY === 0");
    wheel(&mut page, 0., 50.).unwrap();
    check(&page, "scrollY === 50");
}

#[test]
fn a_new_wrapper_during_capture_can_receive_the_original_bubble_path() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = br#"<body style="margin:0"><section><div style="height:20px"></div></section>
        <script>
        let held, parent, order = '';
        window.addEventListener('mousedown', e => {
            held = e.target;
            parent = held.parentNode;
            parent.addEventListener('mousedown', e => {
                if (e.currentTarget === parent && e.target === held) order += e.eventPhase;
            });
            held.addEventListener('mousedown', e => { order += e.eventPhase });
        }, true);
        document.addEventListener('mouseup', e => {
            if (e.target === held) {
                held.id = 'changed';
                parent.addEventListener('click', e => {
                    if (e.target === held && e.currentTarget === parent) order += e.target.id;
                });
            }
        });
        </script>"#;
    let mut page = Page::load(&cx, "/", html, &mut Offline::default()).unwrap();
    send(&mut page, 1., 1., DOWN).unwrap();
    cx.heap().collect();
    check(&page, "order === '23' && held === parent.firstChild && parent === document.querySelector('section')");
    send(&mut page, 1., 1., UP).unwrap();
    cx.heap().collect();
    check(&page, "order === '23changed' && document.getElementById('changed') === held");
}
