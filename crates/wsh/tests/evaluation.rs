//! Exercise the installed shell entry point, including its choice of engine stack.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use rustix::fs::inotify;
use std::fs;
use std::mem::MaybeUninit;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Page(PathBuf);

impl Page {
    fn new(name: &str, html: &str) -> Self {
        let root = std::env::temp_dir().join(format!("wsh-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let page = Self(root);
        fs::write(page.0.join("page.html"), html).unwrap();
        page
    }

    fn dump(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wsh"));
        command.arg("--root").arg(&self.0).args(["--document=page.html", "--dump=dom"]);
        command
    }
}

impl Drop for Page {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[test]
fn dump_observes_inline_script_mutation() {
    let page = Page::new("inline", "<body><script>document.body.id='changed'</script>");
    let output = page.dump().output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout,
        b"<html><head></head><body id=\"changed\"><script>document.body.id='changed'</script></body></html>");
}

#[test]
fn failures_discard_the_page_and_retain_their_exit_status() {
    for (name, html, status, diagnostic) in [
        ("missing", "<script src=missing.js></script>", 1, "unavailable resource \"/missing.js\""),
        ("unsupported", "<body><script>document.body.textContent='x'</script>", 3, "unsupported DOM mutation"),
    ] {
        let page = Page::new(name, html);
        let output = page.dump().output().unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, format!("wsh: {diagnostic}\n").as_bytes());
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn before_deadline<T>(deadline: Instant, phase: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let mut backoff = Duration::from_micros(100);
    loop {
        if let Some(value) = check() { return value; }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {phase}");
        std::thread::park_timeout(backoff.min(remaining));
        // Keep startup failures observable promptly even on a slow host.
        backoff = backoff.saturating_mul(2).min(Duration::from_millis(20));
    }
}

#[test]
fn interrupt_during_page_execution_is_reraised_without_output() {
    let page = Page::new("interrupt", "<script src=loop.js></script>");
    let script = page.0.join("loop.js");
    fs::write(&script, "while (true) {}").unwrap();

    // Loading an external script happens after the engine flag is registered.
    // Wait for that read instead of racing process startup with a fixed delay.
    let watch = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC).unwrap();
    inotify::add_watch(&watch, &script, inotify::WatchFlags::CLOSE_NOWRITE).unwrap();
    let mut buffer = [MaybeUninit::uninit(); 512];
    let mut events = inotify::Reader::new(watch, &mut buffer);
    // Regular files keep the child independent of pipe capacity and avoid
    // waiting for EOF on an inherited descriptor after the child exits.
    let stdout = page.0.join("stdout");
    let stderr = page.0.join("stderr");
    let mut shell = Running(page.dump()
        .stdout(fs::File::create(&stdout).unwrap()).stderr(fs::File::create(&stderr).unwrap()).spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    before_deadline(deadline, "script load", || {
        if let Some(status) = shell.0.try_wait().unwrap() {
            panic!("shell exited before script load: {status}");
        }
        match events.next() {
            Ok(_) => Some(()),
            Err(rustix::io::Errno::WOULDBLOCK) => None,
            Err(error) => panic!("cannot observe script load: {error}"),
        }
    });
    let sent = Command::new("kill").args(["-s", "INT"]).arg(shell.0.id().to_string()).status().unwrap();
    assert!(sent.success());
    let status = before_deadline(deadline, "script cancellation", || shell.0.try_wait().unwrap());
    assert_eq!(status.signal(), Some(2));
    assert_eq!(fs::metadata(stdout).unwrap().len(), 0);
    use std::io::Read;
    let diagnostic = std::io::read_to_string(fs::File::open(stderr).unwrap().take(4097)).unwrap();
    assert!(diagnostic.len() <= 4096, "unexpectedly large signal diagnostic");
    assert!(diagnostic.starts_with("Interrupted."), "{diagnostic}");
    assert!(!diagnostic.contains("wsh:"), "{diagnostic}");
}
