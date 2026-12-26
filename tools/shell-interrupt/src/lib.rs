//! Process-wide cancellation for a one-shot test shell.
//!
//! Install before starting engine threads. Keep the handlers until process exit,
//! including while destructors run. A second signal restores its default action.

use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::{flag, low_level};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const SIGNALS: [i32; 4] = [SIGHUP, SIGINT, SIGQUIT, SIGTERM];
static RECEIVED: AtomicUsize = AtomicUsize::new(0);
static FORCE: AtomicBool = AtomicBool::new(false);

fn install() -> io::Result<()> {
    for signal in SIGNALS {
        flag::register_conditional_default(signal, &FORCE)?;
        flag::register_usize(signal, &RECEIVED, signal as usize)?;
        flag::register(signal, &FORCE)?;
    }
    Ok(())
}

/// Whether to discard the current result and start no further work.
pub fn interrupted() -> bool { RECEIVED.load(Ordering::SeqCst) != 0 }

/// Also set the single running agent's termination bit on interruption.
/// Call once, after creating the context and before any scripts run.
///
/// # Errors
/// Returns the OS error if a signal registration failed.
pub fn forward(termination: Arc<AtomicBool>) -> io::Result<()> {
    for signal in SIGNALS {
        flag::register(signal, termination.clone())?;
    }
    if interrupted() { termination.store(true, Ordering::SeqCst); }
    Ok(())
}

/// Run the shell once. On interruption, unwind through the shell before
/// re-raising the original signal so its parent observes signal death.
pub fn run(body: impl FnOnce() -> ExitCode) -> ExitCode {
    if let Err(error) = install() {
        eprintln!("cannot install shell signal handlers: {error}");
        return ExitCode::FAILURE;
    }
    let status = body();
    let signal = RECEIVED.load(Ordering::SeqCst) as i32;
    if signal == 0 { return status; }
    let _ = writeln!(io::stderr().lock(), "Interrupted. Discard partial output and rerun from the beginning.");
    if let Err(error) = low_level::emulate_default_handler(signal) {
        eprintln!("cannot restore signal {signal}: {error}");
    }
    ExitCode::FAILURE
}
