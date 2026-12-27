use js_engine::Context;
use web_page::{Answer, Destination, Error, FormResponse, Host, Page, Resource, Source};

#[derive(Default)]
struct Browser {
    requests: String,
}

impl Host for Browser {
    type Bytes = &'static [u8];

    fn load(&mut self, _: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error> {
        self.requests.push_str(reference);
        self.requests.push(' ');
        let bytes: &[u8] = match (reference, destination) {
            ("a.css" | "b.css", Destination::Style) => b"body { margin:0 }",
            ("a.js", Destination::ClassicScript) => b"let order = 'a'",
            ("b.js", Destination::ClassicScript) => b"document.body.id = order + 'b'",
            _ => return Err(Error::Unavailable(reference.into())),
        };
        Ok(Resource { path: reference.into(), source: Source::Bytes(bytes) })
    }

    fn submit_form(&mut self, _: &str, _: &str, _: &[u8]) -> Result<FormResponse, Error> {
        panic!("unexpected form")
    }

    fn publish(&mut self, _: &str, _: u32, _: &[u16]) -> Result<(), Error> {
        panic!("unexpected publication")
    }

    fn present(&mut self, _: Answer<'_>) -> Result<(), Error> {
        panic!("unexpected presentation")
    }
}

#[test]
fn each_link_blocks_the_next_script_and_the_last_link_flushes_at_eof() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Browser::default();
    let html = b"<!doctype html><table><td><link rel=stylesheet href=a.css><script src=a.js></script>\
        <script>1</script><td><link rel=stylesheet href=b.css><script src=b.js></script>\
        </table><link rel=stylesheet href=a.css>";
    let page = Page::load(&cx, "/", html, &mut host).unwrap();
    assert_eq!(host.requests, "a.css a.js b.css b.js a.css ");
    assert!(page.serialize().unwrap().contains("<body id=\"ab\">"));
}

#[test]
fn a_failed_sheet_stops_later_resources_and_the_next_document_loads_cleanly() {
    let cx = Context::new(16 << 20, false).unwrap();
    let mut host = Browser::default();
    let html = b"<link rel=stylesheet href=missing.css><script src=a.js></script>";
    assert_eq!(Page::load(&cx, "/", html, &mut host).unwrap_err(), Error::Unavailable("missing.css".into()));
    assert_eq!(host.requests, "missing.css ");
    Page::load(&cx, "/", b"<link rel=stylesheet href=a.css>", &mut host).unwrap();
    assert_eq!(host.requests, "missing.css a.css ");
}
