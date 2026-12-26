use std::process::{Command, Output};

const SHELL: &str = env!("CARGO_BIN_EXE_vsh");

fn run(args: &[&str]) -> Output {
    Command::new(SHELL).args(args).output().unwrap()
}

#[test]
fn bare_invocation_stays_silent_and_offline_queries_run_no_scripts() {
    let bare = run(&[]);
    assert!(bare.status.success() && bare.stdout.is_empty() && bare.stderr.is_empty());
    let help = run(&["-h"]);
    assert!(help.status.success() && help.stderr.is_empty());
    assert_eq!(help, run(&["--script=no-such-file", "--help"]));
    let text = std::str::from_utf8(&help.stdout).unwrap();
    let mut lines = text.lines();
    for section in ["Usage", "Options", "Examples", "Exit status", "Ctrl-C", "Vanadium at"] {
        assert!(lines.any(|line| line.starts_with(section)), "{section} in {text}");
    }

    let version = run(&["--version"]);
    assert!(version.status.success() && version.stderr.is_empty());
    assert_eq!(version, run(&["-v"]));
    let revision = match option_env!("VANADIUM_REVISION").filter(|s| !s.is_empty()) {
        Some(id) => format!("git {id}"),
        None => "unversioned".into(),
    };
    assert_eq!(version.stdout, format!("vsh {} ({revision})\n", env!("CARGO_PKG_VERSION")).as_bytes());
}

#[test]
fn invalid_arguments_and_unreadable_sources_have_distinct_statuses() {
    for args in [
        &["--max-heap=0"][..], &["--max-heap", "bad"], &["--script="], &["--strict"],
        &["--gc-stress=false"], &["--gc-stress", "--gc-stress"], &["--bogus"], &["--", "extra"],
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
        let text = String::from_utf8(result.stderr).unwrap();
        let flag = args[0].split('=').next().unwrap();
        assert!(text.contains(if flag == "--" { "extra" } else { flag }) && text.contains("vsh -h"), "{text}");
    }
    for args in [&["--script=no-such-file"][..], &["--strict", "no-such-file"]] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        assert!(result.stdout.is_empty());
        let text = String::from_utf8(result.stderr).unwrap();
        assert!(text.starts_with("vsh: ") && text.contains("no-such-file") && !text.contains("vsh -h"), "{text}");
    }
}

#[cfg(unix)]
#[test]
fn interrupt_after_script_start_is_signal_death() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    struct Running(Child);
    impl Drop for Running {
        fn drop(&mut self) {
            // Also reap the script on a timeout or assertion failure.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    std::thread::scope(|scope| {
        let mut child = Running(Command::new(SHELL).arg("--script=/dev/stdin")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
        child.0.stdin.take().unwrap().write_all(b"print('ready'); while (true) {}").unwrap();
        let stdout = child.0.stdout.take().unwrap();
        let (send, receive) = mpsc::channel();
        scope.spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let _ = send.send(line);
        });
        let timeout = Duration::from_secs(10);
        assert_eq!(receive.recv_timeout(timeout).unwrap(), "ready\n");
        let signal = Command::new("kill").arg("-INT").arg(child.0.id().to_string()).status().unwrap();
        assert!(signal.success());
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                assert_eq!(status.signal(), Some(2), "{status}");
                break;
            }
            assert!(Instant::now() < deadline, "vsh ignored SIGINT");
            std::thread::yield_now();
        }
    });
}
