use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn fatal_signals_reach_the_parent_without_a_cancellation_notice() {
    use signal_hook::consts::{SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGTRAP};

    let fatal = [SIGABRT, SIGILL, SIGTRAP, SIGSEGV, SIGBUS, SIGFPE];
    if let Ok(value) = std::env::var("SHELL_TEST_FATAL") {
        let signal = value.parse().unwrap();
        assert!(fatal.contains(&signal));
        let raise = || {
            signal_hook::low_level::raise(signal).unwrap();
            // Rust's stack guard can reset the disposition and return to retry the faulting instruction.
            if matches!(signal, SIGSEGV | SIGBUS) {
                eprintln!("retry");
                signal_hook::low_level::raise(signal).unwrap();
            }
            panic!("fatal signal {signal} returned");
        };
        let status = if std::env::var_os("SHELL_TEST_UNHANDLED").is_some() { raise() }
            else { shell_interrupt::run(raise) };
        panic!("fatal signal {signal} was intercepted with {status:?}");
    }
    for signal in fatal {
        let mut command = Command::new("sh");
        command.args(["-c", "ulimit -c 0 && exec \"$@\"", "shell-fatal"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "fatal_signals_reach_the_parent_without_a_cancellation_notice", "--nocapture"])
            .env("SHELL_TEST_FATAL", signal.to_string());
        let control = command.env("SHELL_TEST_UNHANDLED", "1").output().unwrap();
        let output = command.env_remove("SHELL_TEST_UNHANDLED").output().unwrap();
        assert_eq!(control.status.signal(), Some(signal), "{control:?}");
        assert_eq!(output.status.signal(), Some(signal), "{output:?}");
        assert_eq!(output.stderr, control.stderr, "{output:?}");
    }
}

#[test]
fn stop_while_running() {
    let Ok(value) = std::env::var("SHELL_TEST_INTERRUPT") else { return };
    let signal = value.parse::<i32>().unwrap();
    let result = shell_interrupt::run(|| {
        let stop = Arc::new(AtomicBool::new(false));
        assert!(!shell_interrupt::interrupted());
        if signal == SIGHUP { signal_hook::low_level::raise(signal).unwrap(); }
        shell_interrupt::forward(stop.clone()).unwrap();
        if signal != SIGHUP { signal_hook::low_level::raise(signal).unwrap(); }
        assert!(stop.load(Ordering::SeqCst));
        assert!(shell_interrupt::interrupted());
        eprintln!("cleanup");
        if signal == SIGQUIT {
            signal_hook::low_level::raise(SIGINT).unwrap();
            panic!("the second signal returned");
        }
        ExitCode::SUCCESS
    });
    panic!("interrupted shell returned {result:?}");
}

#[test]
fn preserve_interrupt_status_even_before_engine_start_and_on_second_signal() {
    for signal in [SIGHUP, SIGINT, SIGTERM, SIGQUIT] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "stop_while_running", "--nocapture"])
            .env("SHELL_TEST_INTERRUPT", signal.to_string()).output().unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        let forced = signal == SIGQUIT;
        assert_eq!(output.status.signal(), Some(if forced { SIGINT } else { signal }), "{err}");
        assert!(err.starts_with("cleanup\n"), "{err}");
        assert_eq!(err.contains("Interrupted."), !forced, "{err}");
    }
}
