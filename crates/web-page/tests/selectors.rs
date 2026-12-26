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
fn partial_scope_and_tree_order_survive_collection() {
    let cx = Context::new(16 << 20, true).unwrap();
    let html = concat!(
        "<body><div id=panel>text<p id=first data-x='A,b'></p><!--gap--><script>",
        "let panel = document.querySelector('body > #panel'); let first = panel.querySelector('p');",
        "let partial = panel.querySelector('#later') === null && ",
        "panel.querySelector(':scope > script:last-child') === panel.lastElementChild;",
        "</script><p id=later></p></div><p id=outside></p>"
    );
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    cx.heap().collect();
    check(&page, "partial && document.querySelector(':scope') === document.documentElement && \
        document.querySelector('#later, #first') === first && first === document.getElementById('first')");
    check(&page, "panel.querySelector(':scope') === null && panel.querySelector('#outside') === null && \
        panel.querySelector('body p') === first && panel.querySelector(':scope > script:last-child') === null && \
        panel.querySelector(':scope > p:nth-child(3)') === document.getElementById('later')");
    check(&page, r#"first.matches(":scope:first-child[DATA-x='a,B' i], #absent") && !first.matches('p p') &&
        first.closest(':scope') === first && first.closest('body, #panel') === panel &&
        first.closest(':scope > div') === null && first.closest('#later') === null"#);
    check(&page, "first.className = 'chosen'; first.removeAttribute('data-x'); \
        !first.matches('[data-x]') && panel.querySelector('.chosen') === first");
    cx.heap().collect();
    check(&page, "document.querySelector({toString() { first.id = 'new'; return '#new' }}) === first && \
        document.querySelector('#first') === null && first.matches('#new.chosen')");
}

#[test]
fn parses_the_whole_list_and_checks_the_receiver_before_conversion() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "let hits = 0; let arg = {toString() { hits++; return 'body' }}; \
        try { document.querySelector.call(document.body, arg); false } catch (e) { e instanceof TypeError && hits === 0 }");
    check(&page, "try { document.body.closest(); false } catch (e) { e instanceof TypeError }");
    check(&page, "try { document.body.matches({toString() { throw 7 }}); false } catch (e) { e === 7 }");
    for script in [
        "document.querySelector('html,')",
        "document.body.querySelector('')",
        "document.querySelectorAll('main[')",
        "document.body.querySelectorAll(':not(a,:unknown)')",
        "document.body.matches('body, p + ~ b')",
        "document.querySelector('p +')",
        "document.querySelector('::unknown')",
        "document.querySelector(':not(::after)')",
        "document.querySelector(':where([x, p)')",
        "document.querySelector(':not(~ p)')",
        "document.body.closest('body { color:red }')",
        "document.querySelector('p[title=\"broken]')",
    ] {
        check(&page, &format!("try {{ {script}; false }} catch (e) {{ \
            e instanceof DOMException && e.name === 'SyntaxError' && e.code === 12 }}"));
    }
    for script in [
        "document.body.matches('body, :hover')",
        "document.body.matches('::before')",
        "document.body.matches(':nth-child(2 of p)')",
    ] {
        assert!(page.evaluate(source(script).as_slice()).is_err(), "{script}");
        assert!(matches!(cx.take_stop(), Some(Stop::Unsupported(_))), "{script}");
        check(&page, "document.querySelector('body') === document.body");
    }
}

#[test]
fn one_budget_covers_all_candidates_and_list_members() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = format!("<div data-x='{}'></div>", "a".repeat(18_000)).repeat(2);
    let page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let selector = format!("[data-x*='{}b']", "a".repeat(1023));
    check(&page, &format!(r#"!document.querySelector('div').matches("{selector}")"#));
    for query in [
        format!(r#"document.querySelector("{selector}")"#),
        format!(r#"document.querySelector('div').matches("{selector},{selector}")"#),
        format!(r#"document.querySelector('div:last-child').matches(":is({selector} + div,{selector} ~ div)")"#),
        format!("document.querySelector('{}html')", "body,".repeat(64)),
        format!(r#"document.querySelector('div').matches(":not(:is({selector}, :where({selector})))")"#),
        format!("document.querySelector(':is({}html)')", ".,".repeat(64)),
        format!("document.querySelector('{}html{}')", ":where(".repeat(17), ")".repeat(17)),
    ] {
        check(&page, &format!("try {{ {query}; false }} catch (e) {{ e instanceof RangeError }}"));
    }
    check(&page, "document.querySelector('div') === document.body.firstElementChild");
}

#[test]
fn query_and_render_agree_after_attribute_changes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let selector = ":scope > body/**/:last-child[data-theme='Blue,green' i], .absent";
    let html = format!("<style>body {{ margin:0; background:red }} {selector} {{ background:blue }}</style><body>");
    let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
    let view = web_page::Viewport { width: 4, height: 4, scale: 1 };
    for (script, matched, expected) in [
        ("document.body.setAttribute('data-theme', 'blue,GREEN')", "document.body", [0, 0, 255, 255]),
        ("document.body.removeAttribute('data-theme')", "null", [255, 0, 0, 255]),
    ] {
        check(&page, &format!(r#"{script}; document.querySelector("{selector}") === {matched}"#));
        cx.heap().collect();
        let frame = page.render(view).unwrap();
        assert_eq!(frame.as_slice().len(), 64);
        assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == expected));
    }
}

fn check_rows(page: &Page<'_>, selector: &str, ids: &str) {
    let mut script = format!(r#"rows = box.querySelectorAll("{selector}"); rows.length === {}"#, ids.len());
    for (index, id) in ids.chars().enumerate() {
        script.push_str(&format!(" && rows[{index}].id === '{id}'"));
    }
    check(page, &script);
}

#[test]
fn nested_functions_preserve_scope_sibling_positions_and_tree_order() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><body><main id=box><p id=a class=hit data-x='),]}('></p>text<!--gap-->\
        <b id=b></b><p id=c class=hit></p></main><p id=d></p>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let box = document.getElementById('box'); let rows; box !== null");
    for (selector, ids) in [
        (":is(p + b, b ~ p)", "bc"),
        (":is(.hit,#b)", "abc"),
        (":where(:scope > p:not(:last-child, #x), #b)", "ab"),
        (":not(:is(.hit, #b))", ""),
        (":is(, #a, .,#c,)", "ac"),
        (":is()", ""),
        (":where(!!)", ""),
        (":is(:unknown, .hit)", "ac"),
        (":where(:not(, #a), #b)", "b"),
        (":not(:where(#b, :bad))", "ac"),
        (":is(main > p:nth-child(3),#a)", "ac"),
        (":is([data-x='),]}('],#b)", "ab"),
        ("#a:not(:where(#b)),:is(#c,#d)", "ac"),
        (":IS(:WHERE(.hit),:not(#b))", "ac"),
        (":is(::before, #b)", "b"),
        (":is({p, #a}, #b)", "b"),
        (":is(> p, #b)", "b"),
        (":not(#x, .hit)", "b"),
        (":not(:scope > p)", "b"),
        (":is(:bad(), :unknown, #c)", "c"),
        (":is(:unknown(1, #a, .hit), .hit[a, #b, #c])", ""),
    ] {
        check_rows(&page, selector, ids);
    }
    check(&page, "let first = box.querySelector(':is(body > main > .hit)'); \
        first.matches(':is(:scope, #x):not(:last-child)') && first.closest(':where(main, #x)') === box");
    cx.heap().collect();
    check(&page, "first.removeAttribute('class'); !first.matches(':is(.hit)') && \
        box.querySelector(':where(.hit)').id === 'c'");
    for selector in [":not()", ":not(#a,)", ":not(.hit, :unknown)"] {
        check(&page, &format!("try {{ box.querySelectorAll('{selector}'); false }} \
            catch (e) {{ e instanceof DOMException && e.name === 'SyntaxError' }}"));
    }
    for (selector, reason) in [
        (":where(*, :hover)", "CSS pseudo-class"),
        (":is(:not(:has(p)), p)", "CSS pseudo-class"),
    ] {
        let script = format!("box.querySelectorAll('{selector}')");
        assert!(page.evaluate(source(&script).as_slice()).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported(reason)), "{selector}");
    }
}

#[test]
fn cascade_uses_the_strongest_valid_branch_and_zero_for_where() {
    let cx = Context::new(32 << 20, false).unwrap();
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    for (selector, competitor, expected) in [
        (":is(#absent,body)", "body.x", blue),
        (":where(#target)", "body", red),
        ("body:not(#absent,.other)", "body.x", blue),
        ("body:is(.x,body)", "body.x", red),
        ("body:where(.x,#target)", ".x", red),
        (":is(:where(#target),.x)", "body", blue),
        (":is(#bogus!,body)", "body.x", red),
        (":is(#bad:not(),body)", "body.x", red),
    ] {
        let html = format!("<!doctype html><style>body{{margin:0}} {selector}{{background:blue}} \
            {competitor}{{background:red}}</style><body id=target class=x>");
        let mut page = Page::load(&cx, "/", html.as_bytes(), &mut Inline).unwrap();
        check(&page, &format!("document.body.matches('{selector}')"));
        let frame = page.render(web_page::Viewport { width: 4, height: 4, scale: 1 }).unwrap();
        assert_eq!(frame.as_slice().len(), 64);
        assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == expected), "{selector} vs {competitor}");
    }
}

#[test]
fn sibling_searches_retry_earlier_elements_and_preserve_scope() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><body><main id=box><div id=a class=lead><i id=u></i></div>text<!--gap-->\
        <p id=b class=x></p><p id=c class=x></p><section id=d><p id=n></p></section><p id=e></p></main><p id=f></p>";
    let page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let box = document.getElementById('box'); let rows; box !== null");
    for (selector, ids) in [
        (":scope > .lead + p", "b"),
        (":scope > .lead ~ p", "bce"),
        ("#a/**/+/**/p.x", "b"),
        ("#a/**/~/**/p", "bce"),
        ("#a+p~section > p", "n"),
        ("#u+p", ""),
        ("p+div", ""),
        ("#a ~ p + p, #a + p, .lead ~ p.x", "bc"),
        ("main :is(#a + p, #c ~ section p)", "bn"),
        ("p:not(:where(#a + p, section ~ p))", "cn"),
        (":is(+ p, p ~ + p, #a + p)", "b"),
        ("main > .lead ~ p:nth-child(2n+1)", "ce"),
        (":where(#a ~ section) > p", "n"),
        (":scope + p", ""),
        ("p + p ~ section + p", "e"),
        ("main > div ~ p ~ section > p", "n"),
        (":scope > .lead ~ section p", "n"),
        (":is(#u + p, #u ~ p)", ""),
        ("p ~ p + section p", "n"),
        ("main :not(#a ~ *)", "aun"),
        ("#a + p ~ p + section p", "n"),
        ("#a/**/+/**/.x", "b"),
    ] {
        check_rows(&page, selector, ids);
    }
    check(&page, "document.getElementById('n').closest('#a + p ~ section').id === 'd' && \
        document.getElementById('f').matches('main + :scope')");
}

#[test]
fn sibling_cascade_and_live_matches_follow_mutation_while_lists_stay_static() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<!doctype html><style>body{margin:0} :is(#a.lead + div) {background:blue} \
        :where(#a ~ div).x {background:red} .x{width:4px;height:4px}</style>\
        <body><div id=a class=lead></div><!--gap--><div id=b class=x></div>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    check(&page, "let old = document.querySelectorAll('.lead ~ div'); let b = document.getElementById('b'); \
        old.length === 1 && old[0] === b && b.matches('.lead + div')");
    let view = web_page::Viewport { width: 4, height: 4, scale: 1 };
    let check_color = |page: &mut Page<'_>, expected: [u8; 4]| {
        cx.heap().collect();
        let frame = page.render(view).unwrap();
        assert_eq!(frame.as_slice().len(), 64);
        assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == expected));
    };
    check_color(&mut page, [0, 0, 255, 255]);
    check(&page, "document.getElementById('a').removeAttribute('class'); \
        old.length === 1 && old[0] === b && document.querySelectorAll('.lead ~ div').length === 0 && \
        !b.matches('.lead + div')");
    check_color(&mut page, [255, 0, 0, 255]);
}

#[test]
fn invalid_style_lists_drop_the_whole_rule_but_forgiving_lists_keep_valid_branches() {
    let cx = Context::new(16 << 20, false).unwrap();
    let html = b"<style>body, {unknown:value} :where(:not(a,),body){margin:0;background:blue} \
        body, :unknown{background:red} body,,p{background:red} body:not(p,){background:red}</style><body>";
    let mut page = Page::load(&cx, "/", html, &mut Inline).unwrap();
    let frame = page.render(web_page::Viewport { width: 4, height: 4, scale: 1 }).unwrap();
    assert!(frame.as_slice().chunks_exact(4).all(|pixel| pixel == [0, 0, 255, 255]));
}
