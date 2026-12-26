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
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn caught(pid: u32, signal: i32) -> bool {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let mask = status.lines().find_map(|line| line.strip_prefix("SigCgt:")).unwrap();
    u64::from_str_radix(mask.trim(), 16).unwrap() & (1 << (signal - 1)) != 0
}

fn probe(shell: &str, arg: &str, signal: i32) -> io::Result<()> {
    // Hold wsh inside a real write. vsh waits for EOF from its script pipe.
    let (mut writer, _reader) = UnixStream::pair()?;
    writer.set_nonblocking(true)?;
    loop {
        match writer.write(&[0; 4096]) {
            Ok(0) => panic!("socket closed"),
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
    let send = || {
        let status = Command::new("kill").arg(format!("-{signal}")).arg(pid.to_string()).status().unwrap();
        assert!(status.success(), "cannot signal {shell} with {signal}");
    };
    let mut sent = false;
    let mut retry = false;
    let status = loop {
        if let Some(status) = child.try_wait()? { break status; }
        assert!(Instant::now() < deadline, "{shell} hung testing signal {signal}");
        if !sent && caught(pid, SIGTERM) {
            retry = matches!(signal, SIGSEGV | SIGBUS) && caught(pid, signal);
            sent = true;
            send();
        } else if retry && !caught(pid, signal) {
            // Retry the synthetic fault only after Rust has restored the default disposition.
            retry = false;
            send();
        }
        std::thread::park_timeout(Duration::from_millis(1));
    };
    let mut message = String::new();
    child.stderr.take().unwrap().read_to_string(&mut message)?;
    assert!(sent, "{shell} exited before installing handlers: {message}");
    assert_eq!(status.signal(), Some(signal), "{shell}: {message}");
    assert!(message.is_empty(), "{shell}: {message}");
    Ok(())
}

#[test]
#[ignore = "make check runs this against both built commands after make build"]
fn shell_crashes_keep_the_original_signal() -> io::Result<()> {
    let bin = std::env::var("VANADIUM_SHELL_DIR").expect("run make check");
    for (name, arg) in [("vsh", "--script=/dev/stdin"), ("wsh", "--version")] {
        for signal in [SIGABRT, SIGILL, SIGTRAP, SIGSEGV, SIGBUS, SIGFPE] {
            probe(&format!("{bin}/{name}"), arg, signal)?;
        }
    }
    Ok(())
}
