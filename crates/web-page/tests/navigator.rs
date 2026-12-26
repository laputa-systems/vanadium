use js_engine::{Buf, Context};
use web_page::{Answer, Error, FormResponse, Host, NavigatorIdentity, Page, Resource};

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
fn identity_bounds_apply_to_bytes_and_every_language() {
    let ua = "é".repeat(2048);
    let platform = "a".repeat(256);
    let tag = "b".repeat(128);
    let tags = [tag.as_str(); 32];
    let valid = NavigatorIdentity::new(&ua, &platform, &tags).unwrap();
    assert_eq!(valid.user_agent(), ua);
    assert_eq!(valid.platform(), platform);
    assert_eq!(valid.languages(), tags);
    assert_eq!(NavigatorIdentity::new(&format!("{ua}x"), "x", &["a"]), Err(Error::Limit));
    assert_eq!(NavigatorIdentity::new("x", &format!("{platform}x"), &["a"]), Err(Error::Limit));
    assert_eq!(NavigatorIdentity::new("x", "y", &["a", &format!("{tag}x")]), Err(Error::Limit));
    assert_eq!(NavigatorIdentity::new("x", "y", &["a"; 33]), Err(Error::Limit));
    assert!(matches!(NavigatorIdentity::new("x", "y", &[]), Err(Error::Failed(_))));
    for bad in ["", "a\0", "a\rb", "\n", "\x7f", "\u{85}"] {
        assert!(matches!(NavigatorIdentity::new(bad, "x", &["a"]), Err(Error::Failed(_))));
        assert!(matches!(NavigatorIdentity::new("x", bad, &["a"]), Err(Error::Failed(_))));
        assert!(matches!(NavigatorIdentity::new("x", "y", &["ok", bad]), Err(Error::Failed(_))));
    }
}

#[test]
fn preloads_and_page_scripts_observe_one_live_identity_under_collection() {
    let cx = Context::new(16 << 20, true).unwrap();
    let mut page = {
        let ua = String::from("Example 😀");
        let id = NavigatorIdentity::new(&ua, "First", &["fr", "en"]).unwrap();
        let preload = source("let saved = window.navigator; let initial = navigator.languages; \
            let early = document.body === null && navigator.userAgent === 'Example 😀' && initial[1] === 'en';");
        let html = b"<body><script>if (early && saved === navigator && saved.platform === 'First' && \
            saved.language === 'fr' && saved.languages === initial) document.body.id = 'seen'</script>";
        Page::load_with_identity(&cx, "/", html, &mut Inline, &[preload.as_slice()], id).unwrap()
    };
    cx.heap().collect();
    check(&page, "document.body.id === 'seen' && navigator === self.navigator && saved instanceof Navigator");
    page.set_identity(NavigatorIdentity::new("Changed", "Second", &["fr", "en"]).unwrap()).unwrap();
    check(&page, "saved === navigator && saved.languages === initial && saved.userAgent === 'Changed' && \
        saved.platform === 'Second' && saved.language === 'fr'");
    page.set_identity(NavigatorIdentity::new("Third", "Third", &["de", "en"]).unwrap()).unwrap();
    cx.heap().collect();
    check(&page, "let current = saved.languages; saved === navigator && saved.language === 'de' && \
        current[0] === 'de' && current === saved.languages && initial !== current && initial[0] === 'fr'");
    page.set_identity(NavigatorIdentity::default()).unwrap();
    check(&page, "saved.userAgent === 'Vanadium' && saved.platform === 'Linux x86_64' && saved.language === 'en-US' && \
        saved.languages.length === 1 && saved.languages !== current && current[0] === 'de'");
}

#[test]
fn accessors_require_their_receiver_and_expose_a_frozen_array() {
    let cx = Context::new(16 << 20, false).unwrap();
    let page = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "let list = navigator.languages; let desc = Object.getOwnPropertyDescriptor; \
        let index = desc(list, '0'); let size = desc(list, 'length'); \
        Array.isArray(list) && !Object.isExtensible(list) && !index.writable && !index.configurable && \
        index.enumerable && !size.writable && !size.configurable && !size.enumerable && \
        Object.prototype.toString.call(navigator) === '[object Navigator]'");
    for name in ["userAgent", "platform", "language", "languages"] {
        check(&page, &format!("desc(Navigator.prototype, '{name}').set === undefined && \
            desc(Navigator.prototype, '{name}').enumerable && desc(Navigator.prototype, '{name}').configurable"));
        check(&page, &format!("try {{ desc(Navigator.prototype, '{name}').get.call({{}}); false }} \
            catch(e) {{ e instanceof TypeError }}"));
    }
    for expression in ["new Navigator()", "desc(window, 'navigator').get.call({})", "window.navigator = null",
        "navigator.language = 'fake'", "list[0] = 'fake'", "list.length = 0", "list[1] = 'fake'"] {
        check(&page, &format!("'use strict'; try {{ {expression}; false }} catch(e) {{ e instanceof TypeError }}"));
    }
    check(&page, "navigator.language === 'en-US' && list === navigator.languages && list.length === 1");
}

#[test]
fn updates_are_page_local_and_ignore_script_replacements() {
    let cx = Context::new(24 << 20, false).unwrap();
    let mut page = Page::load(&cx, "/", b"<body><script>let held = navigator</script>", &mut Inline).unwrap();
    let other = Page::load(&cx, "/", b"<body>", &mut Inline).unwrap();
    check(&page, "Object.defineProperty(window, 'navigator', { get() { throw 1 } }); \
        Object.defineProperty(Array.prototype, '0', {set(v){ throw 2 }}); held.language === 'en-US'");
    let id = NavigatorIdentity::new("Custom", "Other", &["it"]).unwrap();
    cx.termination_flag().request();
    assert_eq!(page.set_identity(id), Err(Error::Interrupted));
    check(&page, "held.userAgent === 'Vanadium' && held.language === 'en-US'");
    page.set_identity(id).unwrap();
    check(&page, "held.userAgent === 'Custom' && held.language === 'it' && held.languages[0] === 'it'");
    check(&other, "navigator.userAgent === 'Vanadium' && navigator.language === 'en-US'");
}

#[test]
fn custom_identity_reaches_lazy_windows_without_preloads() {
    let cx = Context::new(24 << 20, false).unwrap();
    let id = NavigatorIdentity::new("Custom", "Other", &["fr"]).unwrap();
    let script = b"<script>let firstRead = navigator.userAgent</script>";
    let active = Page::load_with_identity(&cx, "/", script, &mut Inline, &[], id).unwrap();
    let empty = Page::load_with_identity(&cx, "/", b"<body>", &mut Inline, &[], id).unwrap();
    check(&active, "firstRead === 'Custom'");
    check(&empty, "navigator.platform === 'Other' && navigator.language === 'fr'");
}
