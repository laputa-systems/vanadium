use js_engine::{Buf, Context, Stop};
use web_page::{Answer, CookieHooks, Destination, Error, FormResponse, Host, Page, Resource, Source};

struct Browser<'a>(Option<&'a str>);

impl Host for Browser<'_> {
    type Bytes = &'static [u8];

    fn document_address(&self) -> Option<&str> { self.0 }

    fn cookie_hooks(&self) -> Option<CookieHooks> {
        Some(CookieHooks {
            read: || Ok("session=original".into()),
            write: |value| { assert_eq!(value, "a=b"); Ok(()) },
        })
    }

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        assert_eq!((base, reference, destination), ("/final path", "script.js", Destination::ClassicScript));
        self.0 = Some("https://elsewhere.invalid/changed");
        Ok(Resource { path: "/redirected/script.js".into(), source: Source::Bytes(b"let external = document.URL") })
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
    let result = page.evaluate(source(script).as_slice());
    assert_eq!(result.unwrap_or_else(|error| panic!("{script}: {error}")).as_bool(), Some(true), "{script}");
}

const FINAL: &str = "https://site.invalid:8443/final%20path?q=%23&x=2#section";

#[test]
fn committed_address_survives_preload_resource_redirect_and_collection() {
    let cx = Context::new(32 << 20, true).unwrap();
    let page = {
        let final_url = FINAL.to_owned();
        let mut browser = Browser(Some(&final_url));
        let init = source("let saved = window.location; let early = document.body === null && document.URL; \
            let job; queueMicrotask(() => job = String(saved)); let loaded; \
            addEventListener('load', () => loaded = document.location)");
        let html = br#"<script src="script.js"></script><body><script>let inline = location.href</script>"#;
        Page::load_with_scripts(&cx, "/final path", html, &mut browser, &[init.as_slice()]).unwrap()
    };
    cx.heap().collect();
    check(&page, &format!("early === '{FINAL}' && early === job && job === external && external === inline && \
        inline === document.documentURI && inline === saved.href && saved === loaded && saved === location && \
        saved === document.location && saved === self.location && saved instanceof Location && \
        saved.toString() === inline && '' + saved === inline"));
    check(&page, "document.cookie = 'a=b'; document.cookie === 'session=original'");
}

#[test]
fn first_external_script_and_a_second_window_keep_separate_addresses() {
    let cx = Context::new(32 << 20, false).unwrap();
    let mut browser = Browser(Some(FINAL));
    let first = Page::load(&cx, "/final path", b"<script src=script.js></script>", &mut browser).unwrap();
    let second = Page::load(&cx, "/final path", b"", &mut browser).unwrap();
    cx.heap().collect();
    check(&first, &format!("external === '{FINAL}' && location.href === external"));
    check(&second, "document.URL === 'https://elsewhere.invalid/changed' && document.URL === location.href");
    check(&first, "Object.defineProperty(document, 'URL', {value:'https://fake.invalid/'}); \
        document.URL !== location.href && document.documentURI === external && document.cookie === 'session=original'");
}

#[test]
fn location_descriptors_are_unforgeable_and_check_the_receiver_before_conversion() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(FINAL))).unwrap();
    check(&page, "let desc = Object.getOwnPropertyDescriptor; let saved = location; \
        Object.prototype.toString.call(saved) === '[object Location]' && Object.getPrototypeOf(saved) === Location.prototype");
    for (target, key) in [("window", "location"), ("document", "location"), ("location", "href")] {
        check(&page, &format!("desc({target}, '{key}').enumerable && !desc({target}, '{key}').configurable && \
            typeof desc({target}, '{key}').set === 'function' && !delete {target}.{key}"));
        check(&page, &format!("try {{ Object.defineProperty({target}, '{key}', {{value:0}}); false }} \
            catch (e) {{ e instanceof TypeError }}"));
        check(&page, &format!("try {{ desc({target}, '{key}').get.call({{}}); false }} catch (e) {{ e instanceof TypeError }}"));
        check(&page, &format!("try {{ desc({target}, '{key}').set.call({{}}, {{toString() {{ throw 3 }} }}); false }} \
            catch (e) {{ e instanceof TypeError }}"));
    }
    for key in ["URL", "documentURI"] {
        check(&page, &format!("desc(Document.prototype, '{key}').enumerable && desc(Document.prototype, '{key}').configurable && \
            desc(Document.prototype, '{key}').set === undefined"));
        check(&page, &format!("try {{ desc(Document.prototype, '{key}').get.call({{}}); false }} catch (e) {{ e instanceof TypeError }}"));
    }
    check(&page, "saved.valueOf === Object.prototype.valueOf && saved[Symbol.toPrimitive] === undefined && \
        !desc(saved, Symbol.toPrimitive).configurable && !desc(saved, Symbol.toPrimitive).writable && \
        !desc(saved, 'valueOf').writable && !desc(saved, 'valueOf').enumerable && \
        desc(saved, 'toString').enumerable && !desc(saved, 'toString').writable && !desc(saved, 'toString').configurable");
    check(&page, "try { saved.toString.call({}); false } catch (e) { e instanceof TypeError }");
    check(&page, "try { new Location(); false } catch (e) { e instanceof TypeError }");
    check(&page, "saved.toString = () => 'fake'; saved.valueOf = () => 'fake'; saved[Symbol.toPrimitive] = () => 'fake'; \
        saved === window.location && String(saved) === document.URL && '' + saved === document.URL");
}

#[test]
fn navigation_never_overwrites_the_address_or_swallows_a_conversion_error() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"", &mut Browser(Some(FINAL))).unwrap();
    check(&page, "let saved = location; let reads = 0; let bad = {toString() { reads++; throw 7 }}; true");
    for (index, target) in ["location", "window.location", "document.location", "location.href"].iter().enumerate() {
        check(&page, &format!("try {{ {target} = bad; false }} catch (e) {{ e === 7 && reads === {} }}", index + 1));
    }
    for script in [
        "location = '/other'", "window.location = '/other'", "document.location = '/other'",
        "location.href = '/other'", "location.hash = '#other'", "location.assign('/other')",
        "location.replace('/other')", "location.reload()",
    ] {
        assert!(page.evaluate(source(script).as_slice()).is_err(), "{script}");
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("location navigation")), "{script}");
        check(&page, &format!("saved === document.location && location.href === '{FINAL}'"));
    }
}

#[test]
fn addresses_are_bounded_before_execution_and_never_inferred_from_paths() {
    let cx = Context::new(32 << 20, false).unwrap();
    let load = |address| Page::load(&cx, "/private", b"", &mut Browser(address));
    for invalid in ["", "x\ny", "https://a/\0", "\u{85}"] {
        assert!(matches!(load(Some(invalid)), Err(Error::Failed(_))));
    }
    let exact = "é".repeat(web_protocol::MAX_ADDRESS / 2);
    let page = load(Some(&exact)).unwrap();
    check(&page, &format!("document.URL.length === {}", exact.len() / 2));
    let oversized = format!("{exact}x");
    assert_eq!(load(Some(&oversized)).unwrap_err(), Error::Limit);
    let unknown = load(None).unwrap();
    for script in ["location", "document.location", "document.URL", "document.documentURI"] {
        assert!(unknown.evaluate(source(script).as_slice()).is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Unsupported("document address")));
    }
}
