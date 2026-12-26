use js_engine::{Buf, Context};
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
fn dom_exception_has_a_branded_prototype_and_legacy_codes() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "let empty = new DOMException(); empty.message === '' && empty.name === 'Error' && \
        empty.code === 0 && DOMException.length === 0 && empty instanceof Error && \
        Object.getPrototypeOf(DOMException.prototype) === Error.prototype");
    check(&page, "let err = new DOMException('bad', 'SyntaxError'); \
        err.code === DOMException.SYNTAX_ERR && err.code === 12 && err.toString() === 'SyntaxError: bad' && \
        Object.prototype.toString.call(err) === '[object DOMException]' && \
        new DOMException('', 'ValidationError').code === 0");
    check(&page, "try { DOMException(); false } catch (e) { e instanceof TypeError }");
    for key in ["name", "message", "code"] {
        check(&page, &format!("try {{ Object.getOwnPropertyDescriptor(DOMException.prototype, '{key}').get.call(new Error()); \
            false }} catch (e) {{ e instanceof TypeError }}"));
    }
}

#[test]
fn validation_follows_conversion_and_retains_the_original_exception_prototype() {
    let cx = Context::new(16 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"<body id=old>", &mut Inline).unwrap();
    check(&page, "let el = document.body; let original = DOMException; let caught; \
        Object.defineProperty(window, 'DOMException', {get() { throw 42 }}); \
        try { el.setAttribute({toString() { el.id = 'inner'; return '/' }}, \
            {toString() { el.className = el.id; return 'outer' }}); false } \
        catch (e) { caught = e; e instanceof original && e instanceof Error && \
            Object.getPrototypeOf(e) === original.prototype && el.className === 'inner' && !el.hasAttribute('/') }");
    cx.heap().collect();
    check(&page, "caught.name === 'InvalidCharacterError' && caught.message.length > 0 && \
        caught.code === caught.INVALID_CHARACTER_ERR && caught.code === original.INVALID_CHARACTER_ERR && \
        caught.code === 5 && el === document.getElementById('inner')");
    check(&page, "try { el.setAttribute('', {toString() { throw 7 }}); false } catch (e) { e === 7 }");
    check(&page, "el.setAttribute('ok', 'saved'); el.getAttribute('ok') === 'saved'");
}

#[test]
fn name_limits_are_distinct_from_invalid_characters() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    let html = page.serialize().unwrap();
    check(&page, &format!("try {{ document.body.setAttribute('{}/', 'x'); false }} \
        catch (e) {{ e instanceof DOMException && e.code === 5 }}", "a".repeat(4096)));
    for name in ["a".repeat(129), "é".repeat(65), "x".repeat(8192)] {
        check(&page, &format!("try {{ document.body.setAttribute('{name}', 'x'); false }} \
            catch (e) {{ e instanceof RangeError }}"));
        assert_eq!(page.serialize().unwrap(), html);
    }
    for name in ["a".repeat(128), "é".repeat(64), "1:<\\v\\u00a0😀".into()] {
        check(&page, &format!("document.body.setAttribute('{name}', 'x'); document.body.getAttribute('{name}') === 'x'"));
    }
}

#[test]
fn selector_syntax_errors_keep_the_document_brand_after_conversion() {
    let cx = Context::new(16 << 20, true).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "let saved = DOMException; let seen = 0; let failure; \
        let bad = {toString() { seen++; Object.defineProperty(window, 'DOMException', \
            {get() { throw 42 }}); return 'body,' }}; \
        try { document.querySelectorAll(bad); false } catch (e) { failure = e; seen === 1 }");
    cx.heap().collect();
    check(&page, "failure instanceof saved && failure instanceof Error && !(failure instanceof SyntaxError) && \
        failure.code === saved.SYNTAX_ERR && failure.code === 12 && failure.name === 'SyntaxError' && \
        Object.prototype.toString.call(failure) === '[object DOMException]'");
}
