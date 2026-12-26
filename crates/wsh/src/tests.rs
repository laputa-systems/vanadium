use super::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use web_page::LayoutBox;

use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn before_deadline<T>(phase: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut backoff = Duration::from_micros(100);
    loop {
        if let Some(value) = check() { return value; }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {phase}");
        std::thread::park_timeout(backoff.min(remaining));
        backoff = backoff.saturating_mul(2);
    }
}

struct NoOutput;
impl Write for NoOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        panic!("interrupted shell wrote {} bytes", bytes.len());
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

#[test]
fn interrupt_discards_the_provider_answer_and_reraises_sigint() {
    if std::env::var_os("WSH_INTERRUPT_CHILD").is_some() {
        let args = ["--root=tests", "--document=no-report.html", "--dump=dom"].map(OsString::from);
        let result = one_shot(args, |doc, host| {
            host.present(Answer::Dom("unpublished page"))?;
            let status = Command::new("kill").args(["-s", "INT"]).arg(std::process::id().to_string())
                .status().unwrap();
            assert!(status.success());
            before_deadline("SIGINT delivery", || shell_interrupt::interrupted().then_some(()));
            assert_eq!(resources::read_font(std::path::Path::new("absent.ttf")), Err(Error::Interrupted));
            assert!(matches!(host.load(doc.path, "no-report.html", Destination::ClassicScript), Err(Error::Interrupted)));
            assert!(matches!(host.submit_form(doc.path, form::PATH, b"x"), Err(Error::Interrupted)));
            assert!(matches!(host.publish("begin", 0, &[]), Err(Error::Interrupted)));
            assert!(host.failure.is_none(), "interrupted work reached the page host");
            eprintln!("provider stopped");
            Ok(())
        }, NoOutput, io::stderr().lock());
        panic!("interrupted shell returned {result:?}");
    }

    let fixture = Fixture::new();
    let diagnostics = fixture.0.join("interrupt.stderr");
    let mut child = Running(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::interrupt_discards_the_provider_answer_and_reraises_sigint", "--nocapture"])
        .env("WSH_INTERRUPT_CHILD", "1")
        .stderr(fs::File::create(&diagnostics).unwrap()).stdout(Stdio::null()).spawn().unwrap());
    let status = before_deadline("interrupt child exit", || child.0.try_wait().unwrap());
    let error = fs::read_to_string(diagnostics).unwrap();
    assert_eq!(status.signal(), Some(2), "{error}");
    assert!(error.starts_with("provider stopped\nInterrupted."), "{error}");
    assert!(!error.contains("wsh:"), "{error}");
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.work/tmp");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!("wsh-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        fs::create_dir_all(path.join("root/pages")).unwrap();
        fs::create_dir(path.join("root/resources")).unwrap();
        fs::write(path.join("root/pages/input.html"), b"<p>input</p>").unwrap();
        fs::write(path.join("root/resources/testharnessreport.js"), b"disk").unwrap();
        Self(path)
    }

    fn args(&self, mode: &str) -> Vec<OsString> {
        vec![
            format!("--root={}/root", self.0.display()).into(),
            "--document=pages/input.html".into(),
            format!("--dump={mode}").into(),
        ]
    }

    fn run(&self, mode: &str, provider: impl FnOnce(Document<'_>, &mut Shell) -> Result<(), Error>) -> (u8, Vec<u8>, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = command(self.args(mode), provider, &mut out, &mut err);
        (code, out, String::from_utf8(err).unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
}

#[test]
fn rendering_formats_and_viewport() {
    let page = Fixture::new();
    let dom = "<html><body>λ</body></html>";
    let output = page.run("dom", |doc, host| {
        assert_eq!(doc.bytes, b"<p>input</p>");
        assert_eq!(doc.path, "/pages/input.html");
        assert_eq!(doc.viewport, Viewport { width: 800, height: 600, scale: 1 });
        assert_eq!(doc.request, Request::Dom);
        let script = host.load(doc.path, report::PATH, Destination::ClassicScript)?;
        assert!(matches!(script.source, Source::Bytes(bytes) if bytes == b"disk"));
        host.present(Answer::Dom(dom))
    });
    assert_eq!(output, (0, dom.as_bytes().to_vec(), String::new()));

    let output = page.run("layout", |doc, host| {
        assert_eq!(doc.request, Request::Layout);
        host.present(Answer::Layout(&[
            LayoutBox { node: 7, x: -2., y: 0.5, width: 800., height: 600. },
            LayoutBox { node: 1, x: 10., y: 3., width: 20., height: 0. },
        ]))
    });
    assert_eq!(output, (0, b"7\t-2\t0.5\t800\t600\n1\t10\t3\t20\t0\n".to_vec(), String::new()));

    let mut pixels = vec![255; 800 * 600 * 4];
    pixels[..4].copy_from_slice(&[10, 20, 30, 255]);
    let output = page.run("pixels", |doc, host| {
        assert_eq!(doc.request, Request::Pixels);
        host.present(Answer::Pixels(&pixels))
    });
    assert_eq!(output, (0, pixels, String::new()));
}

#[test]
fn invalid_arguments_never_run_page_code() {
    let valid = Fixture::new().args("dom");
    let mut cases = Vec::new();
    for i in 0..valid.len() {
        let mut args = valid.clone();
        args.remove(i);
        cases.push(args);
        let mut args = valid.clone();
        args.push(valid[i].clone());
        cases.push(args);
    }
    for extra in ["--script=x", "--expected=x", "other", "--document=second"] {
        let mut args = valid.clone();
        args.push(extra.into());
        cases.push(args);
    }
    for (i, invalid) in [(0, "--root="), (1, "--document="), (1, "--document=/absolute"),
                         (1, "--document=../escape"), (2, "--dump=text"), (2, "--dump=")] {
        let mut args = valid.clone();
        args[i] = invalid.into();
        cases.push(args);
    }
    for args in cases {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(command(args, |_, _| panic!("invalid arguments reached provider"), &mut out, &mut err), 2);
        assert!(out.is_empty());
        assert!(!err.is_empty());
    }
}

#[test]
fn host_cancellation_without_a_signal_discards_all_output_and_allows_reuse() {
    let page = Fixture::new();
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    for mode in ["dom", "layout", "pixels"] {
        let output = page.run(mode, |doc, host| {
            cx.termination_flag().request();
            web_page::run_in(&cx, doc, host)
        });
        assert_eq!(output, (130, Vec::new(), "wsh: page execution interrupted\n".into()), "{mode}");
        assert_eq!(cx.take_stop(), None);
    }
    let (code, out, err) = page.run("dom", |doc, host| web_page::run_in(&cx, doc, host));
    assert_eq!(code, 0, "{err}");
    assert!(String::from_utf8(out).unwrap().contains("<p>input</p>"));
}

#[test]
fn failures_discard_partial_answers() {
    let page = Fixture::new();
    for mode in ["dom", "layout", "pixels", "tests"] {
        let output = page.run(mode, |_, _| Err(Error::Unsupported("page rendering")));
        assert_eq!(output, (3, Vec::new(), "wsh: unsupported page rendering\n".into()));
        let output = page.run(mode, |_, _| Err(Error::Interrupted));
        assert_eq!(output, (130, Vec::new(), "wsh: page execution interrupted\n".into()));
    }
    let cancelled = page.run("dom", |_, host| {
        host.present(Answer::Dom("discarded"))?;
        Err(Error::Interrupted)
    });
    assert_eq!(cancelled, (130, Vec::new(), "wsh: page execution interrupted\n".into()));
    let (code, out, _) = page.run("dom", |_, host| {
        host.present(Answer::Dom("partial"))?;
        Err(Error::Failed("evaluation failed"))
    });
    assert_eq!((code, out), (1, Vec::new()));
    assert_eq!(page.run("dom", |_, _| Ok(())).0, 1);
    assert_eq!(page.run("dom", |_, host| host.present(Answer::Completed)).0, 1);
    assert_eq!(page.run("dom", |_, host| {
        host.present(Answer::Dom("first"))?;
        assert!(host.present(Answer::Dom("second")).is_err());
        Ok(())
    }).0, 1);
    for len in [0, PIXEL_BYTES-1, PIXEL_BYTES+1] {
        let (code, output, _) = page.run("pixels", |_, host| host.present(Answer::Pixels(&vec![0; len])));
        assert_eq!((code, output), (1, Vec::new()));
    }
    assert_eq!(page.run("dom", |_, host| host.present(Answer::Dom(&"x".repeat(MAX_OUTPUT + 1)))).0, 1);
    assert_eq!(page.run("layout", |_, host| host.present(Answer::Layout(&[
        LayoutBox { node: 0, x: f64::NAN, y: 0., width: 1., height: 1. },
    ]))).0, 1);
    fs::remove_file(page.0.join("root/pages/input.html")).unwrap();
    assert_eq!(page.run("dom", |_, _| panic!("missing document reached provider")).0, 1);
}

#[test]
fn resources_resolve_relative_to_their_referrer() {
    let page = Fixture::new();
    fs::write(page.0.join("root/resources/style one.css"), b"style").unwrap();
    fs::write(page.0.join("root/resources/font"), b"font").unwrap();
    symlink("resources", page.0.join("root/static")).unwrap();
    let output = page.run("dom", |doc, host| {
        let css = host.load(doc.path, "../resources/style%20one.css?x=1#anchor", Destination::Style)?;
        assert_eq!(css.path, "/resources/style one.css");
        assert!(matches!(css.source, Source::Bytes(bytes) if bytes == b"style"));
        for reference in ["./font", "/resources/font", "/static/font"] {
            let loaded = host.load(&css.path, reference, Destination::Style)?;
            assert!(matches!(loaded.source, Source::Bytes(bytes) if bytes == b"font"));
        }
        host.present(Answer::Dom("ok"))
    });
    assert_eq!(output, (0, b"ok".to_vec(), String::new()));
}

#[test]
fn denied_resources_fail_even_when_provider_ignores_errors() {
    let page = Fixture::new();
    fs::write(page.0.join("outside"), b"secret").unwrap();
    symlink("../../outside", page.0.join("root/pages/bad")).unwrap();
    symlink("../..", page.0.join("root/pages/link")).unwrap();
    fs::File::create(page.0.join("root/pages/large")).unwrap().set_len((16 << 20) + 1).unwrap();
    for url in ["bad", "link/outside", "../../outside", "../%2e%2e/outside", "//host/x",
                "http://elsewhere/", "data:text/plain#,", "file:/x", "x%2fy", "x%5cy", "x\\y",
                "x%00y", "x%zz", "absent", "large", "/resources"] {
        for destination in [Destination::Style, Destination::ClassicScript] {
            let (code, bytes, err) = page.run("dom", |doc, host| {
                assert!(host.load(doc.path, url, destination).is_err(), "{url}");
                assert!(host.present(Answer::Dom("ignored")).is_err());
                Ok(())
            });
            assert_eq!((code, bytes), (1, Vec::new()), "{url}");
            assert!(!err.is_empty());
        }
    }
    let input = page.0.join("root/pages/input.html");
    fs::remove_file(&input).unwrap();
    symlink("../../outside", input).unwrap();
    assert_eq!(page.run("dom", |_, _| panic!("escaped root")).0, 1);
}

#[test]
fn a_stylesheet_request_cannot_enable_test_reporting() {
    let page = Fixture::new();
    let (code, output, _) = page.run("tests", |doc, host| {
        let sheet = host.load(doc.path, report::PATH, Destination::Style)?;
        assert!(matches!(sheet.source, Source::Bytes(bytes) if bytes == b"disk"));
        assert!(host.publish("begin", 0, &[]).is_err());
        Ok(())
    });
    assert_eq!((code, output), (1, Vec::new()));
}

fn reporter(doc: Document<'_>, host: &mut Shell) -> Result<(), Error> {
    assert_eq!(doc.request, Request::Run);
    let resource = host.load(doc.path, "../resources/testharnessreport.js?q", Destination::ClassicScript)?;
    let Source::HostScript(source) = resource.source else { panic!("missing injected script") };
    assert!(source.contains("setup({output: false})"));
    assert!(source.contains("add_completion_callback"));
    Ok(())
}

#[test]
fn reports_keep_all_statuses_and_utf16_units() {
    let page = Fixture::new();
    let result = page.run("tests", |doc, host| {
        reporter(doc, host)?;
        host.publish("begin", 3, &[])?;
        host.publish("case", 0, &[65])?;
        host.publish("case", 1, &[0xd800, 9, 10, 0xdcfe])?;
        host.publish("case", 4, &[0xd83d, 0xde00])?;
        host.publish("done", 2, &[])?;
        host.present(Answer::Completed)
    });
    assert_eq!(result, (0, b"case\t0\t0041\ncase\t1\td8000009000adcfe\ncase\t4\td83dde00\ndone\t2\n".to_vec(), String::new()));
}

#[test]
fn missing_duplicate_and_malformed_reports_fail() {
    let page = Fixture::new();
    for messages in [
        vec![],
        vec![("begin", 1)],
        vec![("begin", 2), ("case", 0), ("done", 0)],
        vec![("begin", 2), ("case", 0), ("case", 1), ("done", 0)],
        vec![("begin", 1), ("case", 5), ("done", 0)],
        vec![("begin", 0), ("done", 4)],
        vec![("begin", 0), ("done", 0), ("done", 0)],
    ] {
        let (code, output, _) = page.run("tests", |doc, host| {
            reporter(doc, host)?;
            for (label, n) in messages {
                host.publish(label, n, if label == "case" { &[42] } else { &[] })?;
            }
            host.present(Answer::Completed)
        });
        assert_eq!((code, output), (1, Vec::new()));
    }
    assert_eq!(page.run("tests", |_, host| host.publish("begin", 0, &[])).0, 1);
}

#[test]
fn form_navigation_echoes_escaped_bytes_without_reading_the_server_file() {
    let page = Fixture::new();
    let endpoint = "/FileAPI/file/resources/echo-content-escaped.py";
    let script = page.0.join("root/FileAPI/file/resources/echo-content-escaped.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(script, b"unrelated disk content").unwrap();
    let output = page.run("tests", |doc, host| {
        let input = b"--abc\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\n\
            <b>\x00\t\x1f ~\x7f\x80\xc3\xa9\xff\\\r\n--abc--\r\n";
        let response = host.submit_form(doc.path, endpoint, input)?;
        assert_eq!(response.path, endpoint);
        assert_eq!(response.text.as_bytes(),
            b"--abc\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\n\
            <b>\\x00\\x09\\x1f ~\\x7f\\x80\\xc3\\xa9\\xff\\\\\r\n--abc--\r\n");
        for (input, expected) in [
            (&b""[..], &b""[..]),
            (b"plain=1+2", b"plain=1+2"),
            (b"\rA\n\r\n\r\r\n", b"\\x0dA\\x0a\r\n\\x0d\r\n"),
            (b"\\x0d\\x0a", b"\\\\x0d\\\\x0a"),
            (b"\\x0d\n", b"\\\r\n"),
            (b"\r\\x0a", b"\\x0d\\\\x0a"),
        ] {
            let text = host.submit_form(doc.path, "../FileAPI/file/resources/echo-content-escaped.py?ref#frag", input)?.text;
            assert_eq!(text.as_bytes(), expected);
        }
        let mut split = vec![b'a'; 4095];
        split.extend_from_slice(b"\r\n");
        assert_eq!(host.submit_form(doc.path, endpoint, &split)?.text.as_bytes(), split);
        reporter(doc, host)?;
        host.publish("begin", 1, &[])?;
        host.publish("case", 0, &[65])?;
        host.publish("done", 0, &[])?;
        host.present(Answer::Completed)
    });
    assert_eq!(output, (0, b"case\t0\t0041\ndone\t0\n".to_vec(), String::new()));
    assert_eq!(page.run("tests", |doc, host| {
        assert!(matches!(host.load(doc.path, endpoint, Destination::ClassicScript), Err(Error::Unavailable(_))));
        Ok(())
    }).0, 1);
}

#[test]
fn form_posts_reject_wrong_modes_destinations_and_invalid_paths() {
    let page = Fixture::new();
    for mode in ["dom", "layout", "pixels"] {
        let (code, out, _) = page.run(mode, |doc, host| {
            assert!(matches!(host.submit_form(doc.path, form::PATH, b"x"), Err(Error::Unsupported(_))));
            Ok(())
        });
        assert_eq!((code, out), (3, Vec::new()), "{mode}");
    }
    for action in ["", "input.html", "/missing", "/FileAPI/file/resources/echo-content.py",
                   "/resources/testharnessreport.js", "//remote/", "http://host/path", "../../outside",
                   "/FileAPI/%GG", "/FileAPI%2ffile/resources/echo-content-escaped.py", "/x%00y"] {
        let (code, out, _) = page.run("tests", |doc, host| {
            let error = host.submit_form(doc.path, action, b"x").unwrap_err();
            assert!(matches!(error, Error::Failed(_) | Error::Unavailable(_)), "{action}");
            assert_eq!(host.submit_form(doc.path, form::PATH, b"ok"), Err(error));
            Ok(())
        });
        assert_eq!((code, out), (1, Vec::new()), "{action}");
    }
}

#[test]
fn form_post_limits_include_the_document_and_worst_case_expansion() {
    let page = Fixture::new();
    let (code, bytes, _) = page.run("tests", |doc, host| {
        let mut input = vec![0xff; 1 << 20];
        let response = host.submit_form(doc.path, form::PATH, &input)?;
        assert_eq!(response.text.len(), 4 << 20);
        assert!(response.text.as_bytes().chunks_exact(4).all(|chunk| chunk == b"\\xff"));
        input.push(0);
        assert!(matches!(host.submit_form(doc.path, form::PATH, &input), Err(Error::Failed(_))));
        Ok(())
    });
    assert_eq!((code, bytes), (1, Vec::new()));
    let (code, bytes, _) = page.run("tests", |doc, host| {
        for _ in 1..4096 { host.submit_form(doc.path, form::PATH, &[])?; }
        assert!(matches!(host.submit_form(doc.path, form::PATH, &[]), Err(Error::Failed(_))));
        Ok(())
    });
    assert_eq!((code, bytes), (1, Vec::new()));
}

#[test]
fn sigint_reaches_an_active_inline_script() {
    interrupt_script("tests::sigint_reaches_an_active_inline_script",
        b"<script>queueMicrotask(() => 1); Date.now(); while (true) {}</script>");
}

#[test]
fn sigint_reaches_a_running_job() {
    interrupt_script("tests::sigint_reaches_a_running_job",
        b"<script>queueMicrotask(() => { Date.now(); while (true) {} })</script>");
}

#[test]
fn sigint_reaches_an_active_external_script() {
    interrupt_script("tests::sigint_reaches_an_active_external_script", b"<script src=loop.js></script>");
}

fn interrupt_script(test: &str, html: &[u8]) {
    if let Some(root) = std::env::var_os("WSH_SCRIPT_INTERRUPT_ROOT") {
        struct Agent;
        impl js_engine::Host for Agent {
            // The job case must signal readiness inside the callback, after enqueueing.
            fn now(&self, _: &js_engine::Context) -> js_engine::JsResult<i128> {
                let root = PathBuf::from(std::env::var_os("WSH_SCRIPT_INTERRUPT_ROOT").unwrap());
                fs::write(root.join("running"), []).unwrap();
                Ok(0)
            }
        }
        let args = [OsString::from("--root"), root, "--document=pages/input.html".into(), "--dump=dom".into()];
        let result = one_shot(args, |doc, host| {
            let cx = js_engine::Context::with_host(web_page::DEFAULT_HEAP_BYTES, false, &Agent).unwrap();
            let result = run_document(&cx, doc, host);
            assert_eq!(result, Err(Error::Interrupted));
            result
        }, NoOutput, io::stderr().lock());
        panic!("interrupted shell returned {result:?}");
    }

    let fixture = Fixture::new();
    let root = fixture.0.join("root");
    fs::write(root.join("pages/input.html"), html).unwrap();
    fs::write(root.join("pages/loop.js"), b"queueMicrotask(() => 1); Date.now(); while (true) {}").unwrap();
    let diagnostics = fixture.0.join("script.stderr");
    let mut child = Running(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("WSH_SCRIPT_INTERRUPT_ROOT", &root)
        .stderr(fs::File::create(&diagnostics).unwrap()).stdout(Stdio::null()).spawn().unwrap());
    before_deadline("script execution", || {
        assert!(child.0.try_wait().unwrap().is_none(), "{}", fs::read_to_string(&diagnostics).unwrap());
        root.join("running").try_exists().unwrap().then_some(())
    });
    let sent = Command::new("kill").args(["-s", "INT"]).arg(child.0.id().to_string()).status().unwrap();
    assert!(sent.success());
    let status = before_deadline("script cancellation", || child.0.try_wait().unwrap());
    let error = fs::read_to_string(diagnostics).unwrap();
    assert_eq!(status.signal(), Some(2), "{error}");
    assert!(error.starts_with("Interrupted."), "{error}");
    assert!(!error.contains("wsh:"), "{error}");
}

#[test]
fn ordinary_scripts_load_disk_bytes_without_the_report_binding() {
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    let page = Fixture::new();
    fs::write(page.0.join("root/resources/testharnessreport.js"),
        b"document.body.id = typeof publish;").unwrap();
    fs::write(page.0.join("root/pages/input.html"),
        b"<body><script src='../resources/testharnessreport.js?x#y'>document.body.id='wrong'</script>").unwrap();
    let (code, output, error) = page.run("dom", |doc, host| web_page::run_in(&cx, doc, host));
    assert_eq!(code, 0, "{error}");
    assert_eq!(String::from_utf8(output).unwrap(), concat!(
        "<html><head></head><body id=\"undefined\"><script src=\"../resources/testharnessreport.js?x#y\">",
        "document.body.id='wrong'</script></body></html>"));
    // In tests mode the host script runs instead. No harness supplied setup.
    let output = page.run("tests", |doc, host| web_page::run_in(&cx, doc, host));
    assert_eq!(output, (1, Vec::new(), "wsh: host script execution\n".into()));
}

#[test]
fn external_script_failures_keep_invalid_files_distinct_from_unsupported_sources() {
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    let page = Fixture::new();
    fs::write(page.0.join("outside.js"), b"document.body.id='escaped'").unwrap();
    symlink("../../outside.js", page.0.join("root/pages/escape.js")).unwrap();
    for (resource, expected) in [
        ("missing.js", 1), ("escape.js", 1), ("../../outside.js", 1), ("https://example.org/x.js", 1),
        ("bad%xx.js", 1), ("data:text/javascript", 1), ("data:text/javascript,1", 3),
    ] {
        fs::write(page.0.join("root/pages/input.html"), format!("<body><script src='{resource}'></script>")).unwrap();
        let (code, output, diagnostics) = page.run("dom", |doc, host| web_page::run_in(&cx, doc, host));
        assert_eq!((code, output), (expected, Vec::new()), "{resource} {diagnostics}");
    }
}

#[test]
fn data_urls_are_unsupported_by_the_file_host() {
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    let page = Fixture::new();
    for html in [
        "<link rel=stylesheet href='data:text/css,@layer{body{color:red}}'>",
        "<script src='DaTa:text/javascript,1'></script>",
        "<script src='data:text/plain,abc'></script>",
    ] {
        fs::write(page.0.join("root/pages/input.html"), html).unwrap();
        let (code, output, diagnostics) = page.run("dom", |doc, host| {
            let result = web_page::run_in(&cx, doc, host);
            assert_eq!(result, Err(Error::Unsupported("data URL")));
            assert!(host.present(Answer::Dom("ignored")).is_err());
            Ok(())
        });
        assert_eq!((code, output), (3, Vec::new()), "{html} {diagnostics}");
    }
}

#[test]
fn operator_font_is_separate_from_the_document_root_and_rejects_symlink_components() {
    let fixture = Fixture::new();
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"face\xff.ttf");
    let file = fixture.0.join(name);
    fs::write(&file, b"font bytes").unwrap();
    assert_eq!(resources::read_font(&file).unwrap(), b"font bytes");
    symlink(&file, fixture.0.join("root/alias")).unwrap();
    symlink(&fixture.0, fixture.0.join("root/dir")).unwrap();
    for relative in [PathBuf::from("alias"), PathBuf::from("dir").join(name)] {
        let path = fixture.0.join("root").join(relative);
        assert_eq!(resources::read_font(&path), Err(Error::Failed("--font does not allow symlinks")));
    }
    assert_eq!(fixture.run("layout", |_, host| {
        host.load("/", "alias", Destination::Style)?;
        panic!("operator file became available to the page")
    }).0, 1);
    let handle = fs::File::create(&file).unwrap();
    handle.set_len(16 << 20).unwrap();
    assert_eq!(resources::read_font(&file).unwrap().len(), 16 << 20);
    handle.set_len((16 << 20) + 1).unwrap();
    assert_eq!(resources::read_font(&file), Err(Error::Failed("--font exceeds 16 MiB")));
}

#[test]
fn fifo_inputs_are_rejected_without_waiting_for_a_writer() {
    if std::env::var_os("WSH_FIFO_CHILD").is_some() {
        let fixture = Fixture::new();
        let root = fixture.0.join("root");
        let fifo = root.join("pipe");
        rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, rustix::fs::Mode::RUSR).unwrap();
        assert_eq!(resources::read_font(&fifo), Err(Error::Failed("--font requires a regular file")));
        assert!(matches!(resources::Files::open(&root).unwrap().read("/pipe"), Err(Error::Unavailable(_))));
        return;
    }
    let mut child = Running(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::fifo_inputs_are_rejected_without_waiting_for_a_writer"])
        .env("WSH_FIFO_CHILD", "1").spawn().unwrap());
    let status = before_deadline("FIFO refusal", || child.0.try_wait().unwrap());
    assert!(status.success(), "{status}");
}

fn run_report(cx: &js_engine::Context, action: &str) -> (u8, Vec<u8>, String) {
    let page = Fixture::new();
    let root = page.0.join("root");
    fs::write(root.join("resources/harness.js"), r#"
        let complete, setupCalled = false;
        function setup(options) {
            if (options.output !== false || typeof publish !== "undefined") throw 1;
            setupCalled = true;
        }
        function add_completion_callback(callback) {
            if (!setupCalled || typeof window.publish !== "undefined") throw 2;
            complete = callback;
        }
    "#).unwrap();
    fs::write(root.join("pages/input.html"), format!(r#"
        <script src="/resources/harness.js"></script>
        <script src="/resources/testharnessreport.js"></script>
        <script>{action}</script>
    "#)).unwrap();
    page.run("tests", |document, host| web_page::run_in(cx, document, host))
}

#[test]
fn installed_reporter_registers_privately_and_keeps_utf16_and_numeric_statuses() {
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    let output = run_report(&cx, r#"
        if ("publish" in window || typeof publish !== "undefined") throw 3;
        window.publish = function() { throw 4; };
        queueMicrotask(() => complete([
            {name: "A", status: 0}, {name: "\ud800\t😀", status: 4}
        ], {status: 2}));
    "#);
    assert_eq!(output, (0, b"case\t0\t0041\ncase\t4\td8000009d83dde00\ndone\t2\n".to_vec(), String::new()));
    assert_eq!(run_report(&cx, "complete([], {status:0})"), (0, b"done\t0\n".to_vec(), String::new()));
}

#[test]
fn missing_partial_duplicate_or_malformed_completion_discards_every_case() {
    let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false).unwrap();
    for action in [
        "window.publish('done', 0, '')",
        "complete([{name:'A', status:0}, null], {status:0})",
        "complete([{name:'A', status:0}, {name:'A', status:1}], {status:0})",
        "complete([], {status:0}); complete([], {status:0})",
        "complete([{name:'A', status:7}], {status:0})",
        "try { complete([{name:'A', status:'0'}], {status:0}) } catch (e) {}",
    ] {
        let (code, output, error) = run_report(&cx, action);
        assert_eq!(code, 1, "{action} {error}");
        assert!(output.is_empty(), "{action}");
    }
}
