#![cfg(target_os = "linux")]

use signal_hook::consts::{SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGTERM, SIGTRAP};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        if let Err(error) = self.0.kill() { eprintln!("shell probe cleanup: kill: {error}"); }
        if let Err(error) = self.0.wait() { eprintln!("shell probe cleanup: wait: {error}"); }
    }
}

fn caught_mask(status: &str) -> Option<u64> {
    let field = status.lines().find_map(|line| line.strip_prefix("SigCgt:"))?;
    u64::from_str_radix(field.trim(), 16).ok()
}

#[test]
fn caught_mask_reads_the_hex_disposition_field() {
    assert_eq!(caught_mask("SigIgn:\t0000000000004000\nSigCgt:\t80000000000000af\n"), Some(0x80000000000000af));
    assert_eq!(caught_mask("SigIgn:\t0000000000004000\n"), None);
    assert_eq!(caught_mask("SigCgt:\tinvalid\n"), None);
}

fn caught(pid: u32, signal: i32) -> io::Result<bool> {
    let path = format!("/proc/{pid}/status");
    let status = std::fs::read_to_string(&path)
        .inspect_err(|_| eprintln!("reading {path} for signal {signal}"))?;
    let mask = caught_mask(&status)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("{path}: missing or invalid SigCgt")))?;
    Ok(mask & (1 << (signal - 1)) != 0)
}

fn probe(shell: &str, arg: &str, signal: i32) -> io::Result<()> {
    let (mut writer, _reader) = UnixStream::pair()?;
    writer.set_nonblocking(true)?;
    loop {
        match writer.write(&[0; 4096]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) => return Err(error),
        }
    }
    writer.set_nonblocking(false)?;
    let mut running = Running(Command::new("sh")
        .args(["-c", "ulimit -c 0 && exec \"$@\"", "shell-test", shell, arg])
        .stdin(Stdio::piped()).stdout(OwnedFd::from(writer)).stderr(Stdio::piped()).spawn()?);
    let child = &mut running.0;
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = child.id();
    let send = || -> io::Result<()> {
        let status = Command::new("kill").arg(format!("-{signal}")).arg(pid.to_string()).status()
            .inspect_err(|_| eprintln!("sending signal {signal} to {shell} ({pid})"))?;
        if !status.success() {
            return Err(io::Error::other(format!("cannot signal {shell} with {signal}: {status}")));
        }
        Ok(())
    };
    let mut sent = false;
    let mut retry = false;
    let status = loop {
        if let Some(status) = child.try_wait()? { break status; }
        assert!(Instant::now() < deadline, "{shell} hung testing signal {signal}");
        if !sent && caught(pid, SIGTERM)? {
            retry = matches!(signal, SIGSEGV | SIGBUS) && caught(pid, signal)?;
            sent = true;
            send()?;
        } else if retry && !caught(pid, signal)? {
            // Retry the synthetic fault only after Rust has restored the default disposition.
            retry = false;
            send()?;
        }
        std::thread::park_timeout(Duration::from_millis(1));
    };
    let mut message = String::new();
    child.stderr.take().ok_or_else(|| io::Error::other("missing shell stderr"))?.read_to_string(&mut message)?;
    assert!(sent, "{shell} exited before installing handlers: {message}");
    assert_eq!(status.signal(), Some(signal), "{shell}: {message}");
    assert!(message.is_empty(), "{shell}: {message}");
    Ok(())
}

#[test]
#[ignore = "make check runs this against both built commands after make build"]
fn shell_crashes_keep_the_original_signal() -> Result<(), Box<dyn std::error::Error>> {
    let bin = std::env::var("VANADIUM_SHELL_DIR")
        .inspect_err(|_| eprintln!("VANADIUM_SHELL_DIR must name the built shells. Run make check"))?;
    for (name, arg) in [("vsh", "--script=/dev/stdin"), ("wsh", "--version")] {
        for signal in [SIGABRT, SIGILL, SIGTRAP, SIGSEGV, SIGBUS, SIGFPE] {
            probe(&format!("{bin}/{name}"), arg, signal)?;
        }
    }
    Ok(())
}
