//! Runs cases in the engine's shell and judges what it reports.

use std::collections::hash_map::RandomState;
use std::fs::{self, File};
use std::hash::BuildHasher as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::suite::{CaseId, Mode, Negative, Phase, Test};

/// More output than any test prints; past it the engine is stopped.
const OUTPUT_LIMIT: u64 = 8 << 20;

const COMPLETED: i32 = 0;
const UNCAUGHT: i32 = 1;
const UNSUPPORTED: i32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Uncaught { phase: Phase, error: String, message: String },
    /// Finished although the test expects an error.
    NoError(Negative),
    /// Claimed success without reaching the script that follows the test.
    Unfinished,
    Async(String),
    NoAsyncResult,
    /// The report does not follow docs/shell.md.
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    /// Looks like a pass, but this engine has not shown that it can fail such a test.
    Unproven,
    Fail(Failure),
    Unsupported(String),
    Crash(String),
    Timeout,
}

impl Outcome {
    pub fn describe(&self) -> String {
        match self {
            Self::Pass => "pass".into(),
            Self::Unproven => "unproven: the engine fails the canaries".into(),
            Self::Fail(Failure::Uncaught { phase, error, message }) => {
                format!("fail: uncaught {} {error}: {message}", phase.name())
            }
            Self::Fail(Failure::NoError(negative)) => {
                format!("fail: finished, but {} {} was expected", negative.phase.name(), negative.error)
            }
            Self::Fail(Failure::Unfinished) => "fail: did not run to the end".into(),
            Self::Fail(Failure::Async(message)) => format!("fail: {message}"),
            Self::Fail(Failure::NoAsyncResult) => "fail: $DONE was not called exactly once".into(),
            Self::Fail(Failure::Unreadable) => "fail: the report does not follow docs/shell.md".into(),
            Self::Unsupported(what) => format!("unsupported: {what}"),
            Self::Crash(how) => format!("crash: {how}"),
            Self::Timeout => "timeout".into(),
        }
    }
}

pub struct Report {
    pub outcome: Outcome,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub enum Harness {
    Test262(PathBuf),
    Mjsunit(PathBuf),
}

pub struct Runner {
    pub engine: PathBuf,
    pub harness: Harness,
    pub scratch: PathBuf,
    pub timeout: Duration,
    pub jobs: usize,
    pub gc_stress: bool,
}

/// What the canaries showed about an engine.
#[derive(Clone, Copy, Debug)]
struct Trust {
    /// Reports a failed assertion.
    assertions: bool,
    /// Reports a failed asynchronous test.
    asynchronous: bool,
    /// Does not call a correct program wrong.
    correct_programs: bool,
}

impl Trust {
    fn covers(self, harness: &Harness, test: &Test) -> bool {
        if matches!(harness, Harness::Mjsunit(_)) {
            return self.assertions && self.correct_programs;
        }
        match &test.negative {
            Some(Negative { phase: Phase::Runtime, .. }) => self.assertions && self.correct_programs,
            Some(_) => self.correct_programs,
            None => self.assertions && (self.asynchronous || !test.asynchronous),
        }
    }
}

impl Runner {
    pub fn run(&self, cases: &[(&Test, Mode)]) -> Result<Vec<(CaseId, Outcome)>, String> {
        if !self.engine.is_file() {
            return Err(format!("{} is missing; run make build", self.engine.display()));
        }
        let trust = self.trust()?;
        let mut results = parallel(&self.scratch, self.jobs, cases, |place, (test, mode)| {
            let mut outcome = self.one(place, test, *mode)?.outcome;
            if outcome == Outcome::Pass && !trust.covers(&self.harness, test) {
                outcome = Outcome::Unproven;
            }
            Ok((CaseId::new(test, *mode), outcome))
        })?;
        if shell_interrupt::interrupted() {
            return Err("interrupted before reporting grades".into());
        }
        results.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(results)
    }

    pub fn report(&self, test: &Test, mode: Mode) -> Result<Report, String> {
        self.one(&Place::new(&self.scratch)?, test, mode)
    }

    fn trust(&self) -> Result<Trust, String> {
        let place = Place::new(&self.scratch)?;
        let canary = |source: &str, asynchronous: bool| -> Result<Outcome, String> {
            let test = Test {
                path: String::new(),
                modes: vec![Mode::Sloppy],
                asynchronous,
                cannot_block: false,
                in_place: false,
                negative: None,
                includes: Vec::new(),
            };
            let source = source.replace("NONCE", &nonce());
            match self.source(&place, &test, Mode::Sloppy, source.as_bytes())?.outcome {
                Outcome::Timeout => Err(format!("the engine needs too long for a trivial script: {}", source.trim_end())),
                outcome => Ok(outcome),
            }
        };
        if matches!(self.harness, Harness::Mjsunit(_)) {
            let failure = canary("assertEquals('NONCE', 2);\n", false)?;
            let correct = canary("assertEquals(['NONCE'], ['NONCE']);\n", false)?;
            return Ok(Trust {
                assertions: matches!(failure, Outcome::Fail(Failure::Uncaught {
                    phase: Phase::Runtime, error, ..
                }) if error == "MjsUnitAssertionError"),
                asynchronous: false,
                correct_programs: correct == Outcome::Pass,
            });
        }
        let assertion = canary("assert.sameValue('NONCE', 2);\n", false)?;
        let asynchronous = canary("$DONE(new Test262Error('NONCE'));\n", true)?;
        let correct = canary("var canary = 'NONCE';\n", false)?;
        Ok(Trust {
            assertions: matches!(assertion, Outcome::Fail(Failure::Uncaught { phase: Phase::Runtime, error, .. }) if error == "Test262Error"),
            asynchronous: matches!(asynchronous, Outcome::Fail(Failure::Async(_))),
            correct_programs: correct == Outcome::Pass,
        })
    }

    pub fn path(&self, test: &Test) -> PathBuf {
        let root = match &self.harness {
            Harness::Test262(root) | Harness::Mjsunit(root) => root,
        };
        root.join("test").join(test.file())
    }

    fn one(&self, place: &Place, test: &Test, mode: Mode) -> Result<Report, String> {
        let path = self.path(test);
        if test.in_place {
            return self.launch(place, test, mode, &path);
        }
        let source = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let source = match self.harness {
            Harness::Test262(_) => without_metadata(source),
            Harness::Mjsunit(_) => source,
        };
        self.source(place, test, mode, &source)
    }

    /// Runs a copy under a neutral name, so the engine cannot tell which test it is.
    fn source(&self, place: &Place, test: &Test, mode: Mode, source: &[u8]) -> Result<Report, String> {
        let path = place.directory.join("case.js");
        fs::write(&path, source).map_err(|error| format!("{}: {error}", path.display()))?;
        self.launch(place, test, mode, &path)
    }

    fn launch(&self, place: &Place, test: &Test, mode: Mode, path: &Path) -> Result<Report, String> {
        let describe = |error: std::io::Error| format!("{}: {error}", place.directory.display());
        let (first, second) = (nonce(), nonce());
        let token = format!("{first}{second}");
        let last = place.directory.join("last.js");
        fs::write(&last, format!("print(\"{first}\" + \"{second}\");\n")).map_err(describe)?;
        let mut arguments = Vec::new();
        let mut load = |kind: &str, path: &Path| {
            let mut argument = std::ffi::OsString::from(format!("--{kind}="));
            argument.push(path);
            arguments.push(argument);
        };
        match &self.harness {
            Harness::Test262(root) if mode != Mode::Raw => {
                let helpers = ["assert.js", "sta.js"].into_iter().chain(test.asynchronous.then_some("doneprintHandle.js"));
                for name in helpers.chain(test.includes.iter().map(String::as_str)) {
                    load("script", &root.join("harness").join(name));
                }
            }
            Harness::Test262(_) => {}
            Harness::Mjsunit(root) => load("script", &root.join("test/mjsunit/mjsunit.js")),
        }
        load(
            match mode {
                Mode::Sloppy | Mode::Raw => "script",
                Mode::Strict => "strict",
                Mode::Module => "module",
            },
            path,
        );
        load("script", &last);
        if test.cannot_block {
            arguments.push("--no-can-block".into());
        }
        if self.gc_stress {
            arguments.push("--gc-stress".into());
        }
        let (end, bytes, stderr) = place.capture(&self.engine, self.timeout, arguments)?;
        let stdout = String::from_utf8_lossy(&bytes).into_owned();
        Ok(Report { outcome: judge(test, &end, &stdout, &stderr, &token), stdout, stderr })
    }
}

pub(crate) fn nonce() -> String {
    format!("{:016x}", RandomState::new().hash_one(0))
}

/// Blanks the comment that says what the test expects. Every other byte keeps its line and column.
fn without_metadata(mut source: Vec<u8>) -> Vec<u8> {
    let find = |text: &[u8], from: usize| source[from..].windows(text.len()).position(|part| part == text).map(|at| from + at);
    let start = find(b"/*---", 0).map(|start| start + 2);
    if let Some((start, end)) = start.and_then(|start| Some((start, find(b"*/", start)?))) {
        source[start..end].iter_mut().filter(|byte| !matches!(byte, b'\n' | b'\r')).for_each(|byte| *byte = b' ');
    }
    source
}

pub(crate) fn parallel<T: Sync, R: Send>(
    scratch: &Path, jobs: usize, cases: &[T], run: impl Fn(&Place, &T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, String> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(cases.len()));
    std::thread::scope(|scope| {
        let work = || -> Result<(), String> {
            let place = Place::new(scratch)?;
            while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                if shell_interrupt::interrupted() {
                    return Err("interrupted before next case".into());
                }
                let outcome = run(&place, case)?;
                results.lock().map_err(|_| "a runner thread panicked")?.push(outcome);
            }
            Ok(())
        };
        let threads: Vec<_> = (0..jobs.max(1).min(cases.len())).map(|_| scope.spawn(work)).collect();
        threads.into_iter().try_for_each(|thread| thread.join().map_err(|_| "a runner thread panicked")?)
    })?;
    results.into_inner().map_err(|_| "a runner thread panicked".into())
}

/// A scratch directory of one thread, removed with it.
pub(crate) struct Place {
    pub directory: PathBuf,
}

impl Place {
    pub fn new(scratch: &Path) -> Result<Self, String> {
        let directory = scratch.join(format!("run-{}-{}", std::process::id(), nonce()));
        fs::create_dir_all(scratch).and_then(|()| fs::create_dir(&directory))
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        Ok(Self { directory })
    }

    pub fn capture(
        &self, engine: &Path, timeout: Duration, arguments: Vec<std::ffi::OsString>,
    ) -> Result<(End, Vec<u8>, String), String> {
        let describe = |error: std::io::Error| format!("{}: {error}", self.directory.display());
        let (out, err) = (self.directory.join("out"), self.directory.join("err"));
        // The processor limit stops an engine that outlives a killed harness.
        let seconds = timeout.as_secs().saturating_add(5).to_string();
        let mut command = Command::new("sh");
        command.args(["-ec", "ulimit -t \"$1\"; shift; exec \"$@\"", "sh"]).arg(seconds).arg(engine).args(arguments);
        command.current_dir(&self.directory).env("TZ", "UTC").stdin(Stdio::null());
        command.stdout(File::create(&out).map_err(describe)?).stderr(File::create(&err).map_err(describe)?);
        let mut end = wait(&mut command, timeout, [&out, &err])
            .map_err(|error| format!("{}: {error}", engine.display()))?;
        let mut bounded = |path: &Path| -> Result<Vec<u8>, String> {
            let mut bytes = Vec::new();
            File::open(path).map_err(describe)?.take(OUTPUT_LIMIT + 1).read_to_end(&mut bytes).map_err(describe)?;
            if bytes.len() as u64 > OUTPUT_LIMIT {
                end = End::Flooded;
                return Ok(Vec::new());
            }
            Ok(bytes)
        };
        let (stdout, stderr) = (bounded(&out)?, bounded(&err)?);
        Ok((end, stdout, String::from_utf8_lossy(&stderr).into_owned()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

pub(crate) enum End {
    Exit(ExitStatus),
    TimedOut,
    Flooded,
}

fn wait(command: &mut Command, timeout: Duration, outputs: [&PathBuf; 2]) -> std::io::Result<End> {
    if shell_interrupt::interrupted() {
        return Err(std::io::ErrorKind::Interrupted.into());
    }
    let mut child = command.spawn()?;
    let start = Instant::now();
    let mut pause = Duration::from_micros(200);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(End::Exit(status));
        }
        let flooded = outputs.iter().any(|path| fs::metadata(path).is_ok_and(|data| data.len() > OUTPUT_LIMIT));
        if flooded || start.elapsed() > timeout || shell_interrupt::interrupted() {
            child.kill()?;
            child.wait()?;
            if shell_interrupt::interrupted() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            return Ok(if flooded { End::Flooded } else { End::TimedOut });
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(5));
    }
}

fn judge(test: &Test, end: &End, stdout: &str, stderr: &str, token: &str) -> Outcome {
    let status = match end {
        End::TimedOut => return Outcome::Timeout,
        End::Flooded => return Outcome::Crash("printed without end".into()),
        End::Exit(status) => status,
    };
    let report = stderr.lines().rev().find_map(|line| line.strip_prefix("vsh: "));
    match status.code() {
        Some(COMPLETED) => {
            if let Some(negative) = &test.negative {
                return Outcome::Fail(Failure::NoError(negative.clone()));
            }
            if stdout.lines().next_back() != Some(token) {
                return Outcome::Fail(Failure::Unfinished);
            }
            if test.asynchronous {
                if let Some(line) = stdout.lines().find(|line| line.starts_with("Test262:AsyncTestFailure:")) {
                    return Outcome::Fail(Failure::Async(line.to_owned()));
                }
                if stdout.lines().filter(|line| *line == "Test262:AsyncTestComplete").count() != 1 {
                    return Outcome::Fail(Failure::NoAsyncResult);
                }
            }
            Outcome::Pass
        }
        Some(UNCAUGHT) => {
            let Some((phase, error, message)) = report.and_then(uncaught) else {
                return Outcome::Fail(Failure::Unreadable);
            };
            match &test.negative {
                Some(negative) if negative.phase == phase && negative.error == error => Outcome::Pass,
                _ => Outcome::Fail(Failure::Uncaught { phase, error, message }),
            }
        }
        Some(UNSUPPORTED) => match report.and_then(|line| line.strip_prefix("unsupported ")) {
            Some(what) => Outcome::Unsupported(what.to_owned()),
            None => Outcome::Fail(Failure::Unreadable),
        },
        _ => Outcome::Crash(status.to_string()),
    }
}

/// `uncaught PHASE NAME: MESSAGE`
fn uncaught(line: &str) -> Option<(Phase, String, String)> {
    let (phase, rest) = line.strip_prefix("uncaught ")?.split_once(' ')?;
    let (error, message) = rest.split_once(':')?;
    Some((Phase::parse(phase)?, error.to_owned(), message.trim().to_owned()))
}
