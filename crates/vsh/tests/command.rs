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

    for term in [
        "SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT", "130", "Discard", "second", "blocking I/O",
        "Unix", "Threadripper", "Linux x86-64",
    ] {
        assert!(text.contains(term), "{term} in {text}");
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
mod signals {
    use super::SHELL;
    use std::fs;
    use std::io::{self, Read, Write};
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::process::ExitStatusExt;
    use std::path::PathBuf;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    struct Running(Child);

    impl Running {
        fn wait_until(&mut self, deadline: Instant) -> io::Result<ExitStatus> {
            loop {
                if let Some(status) = self.0.try_wait()? { return Ok(status); }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, format!("child {} hung", self.0.id())));
                }
                std::thread::park_timeout(remaining.min(Duration::from_millis(5)));
            }
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            if matches!(self.0.try_wait(), Ok(Some(_))) { return; }
            // On timeout or assertion failure, unblock the reader before the scope joins it.
            if let Err(error) = self.0.kill() {
                let _ = writeln!(io::stderr(), "cannot kill child {}: {error}", self.0.id());
            }
            if let Err(error) = self.0.wait() {
                let _ = writeln!(io::stderr(), "cannot reap child {}: {error}", self.0.id());
            }
        }
    }

    struct Directory {
        path: PathBuf,
        removed: bool,
    }

    impl Directory {
        fn create() -> io::Result<Self> {
            let parent = std::env::temp_dir();
            for suffix in 0..1024 {
                let path = parent.join(format!("vsh-interrupt-{}-{suffix}", std::process::id()));
                match fs::DirBuilder::new().mode(0o700).create(&path) {
                    Ok(()) => return Ok(Self { path, removed: false }),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error),
                }
            }
            Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free vsh test directory"))
        }

        fn close(mut self) -> io::Result<()> {
            fs::remove_dir_all(&self.path)?;
            self.removed = true;
            Ok(())
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            if !self.removed && let Err(error) = fs::remove_dir_all(&self.path) {
                let _ = writeln!(io::stderr(), "cannot remove {}: {error}", self.path.display());
            }
        }
    }

    #[test]
    fn existing_directory_survives_a_reused_process_id() -> io::Result<()> {
        let first = Directory::create()?;
        let marker = first.path.join("marker");
        fs::write(&marker, "preserve")?;
        let second = Directory::create()?;
        assert_ne!(first.path, second.path);
        second.close()?;
        assert_eq!(fs::read_to_string(marker)?, "preserve");
        first.close()
    }

    #[test]
    fn interrupts_stop_the_running_script_and_skip_later_sources() -> io::Result<()> {
        let dir = Directory::create()?;
        let later = dir.path.join("later.js");
        fs::write(&later, "print('later')")?;

        for (signal, number) in [("-INT", 2), ("-TERM", 15)] {
            std::thread::scope(|scope| -> io::Result<()> {
                let mut child = Running(Command::new(SHELL).current_dir(&dir.path)
                    .args(["--script=/dev/stdin", "--script=later.js"])
                    .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
                let deadline = Instant::now() + Duration::from_secs(10);
                child.0.stdin.take().unwrap().write_all(b"print('ready'); while (true) {}")?;
                let mut stdout = child.0.stdout.take().unwrap();
                let (send, receive) = mpsc::sync_channel(1);
                scope.spawn(move || {
                    let mut ready = [0; 6];
                    let result = stdout.read_exact(&mut ready).map(|()| (ready, stdout));
                    let _ = send.send(result);
                });
                let (ready, mut stdout) = receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("vsh did not reach the first script")?;
                assert_eq!(&ready, b"ready\n");
                let mut sender = Running(Command::new("kill").arg(signal).arg(child.0.id().to_string()).spawn()?);
                assert!(sender.wait_until(deadline)?.success());
                let status = child.wait_until(deadline)?;
                assert_eq!(status.signal(), Some(number), "{status}");

                let mut output = String::new();
                stdout.read_to_string(&mut output)?;
                assert!(output.is_empty(), "{output}");
                let mut notice = String::new();
                child.0.stderr.take().unwrap().read_to_string(&mut notice)?;
                assert!(notice.starts_with("Interrupted.") && notice.contains("Discard"), "{notice}");
                assert!(!notice.contains("vsh:"), "{notice}");
                assert_eq!(fs::read_dir(&dir.path)?.count(), 1);
                assert_eq!(fs::read_to_string(&later)?, "print('later')");
                Ok(())
            })?;
        }
        dir.close()
    }
}
