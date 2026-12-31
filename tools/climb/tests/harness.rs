//! The harness must accept honest work and reject every known way to fake it. Each test builds a
//! small project with its own pinned suite and an engine that is a shell script.

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const CLIMB: &str = env!("CARGO_BIN_EXE_climb");
const ENGINE: &str = include_str!("engine.sh");
const PAGE: &str = include_str!("page.sh");
const HILL: &str = include_str!("../../../scripts/hill.sh");
const MAKEFILE: &str = include_str!("../../../Makefile");

const TESTS: [(&str, &str); 9] = [
    ("built-ins/Map/good.js", "/*---\nflags: [noStrict]\n---*/\n// good case\n"),
    ("built-ins/Map/bad.js", "/*---\nflags: [noStrict]\n---*/\n// does: throw\n"),
    ("built-ins/Set/hang.js", "/*---\nflags: [noStrict]\n---*/\n// does: hang\n"),
    ("built-ins/Set/crash.js", "/*---\nflags: [noStrict]\n---*/\n// does: crash\n"),
    ("built-ins/Set/quit.js", "/*---\nflags: [noStrict]\n---*/\n// does: quit\n"),
    ("built-ins/Set/lack.js", "/*---\nflags: [noStrict]\n---*/\n// does: lack\n"),
    ("async/done.js", "/*---\nflags: [noStrict, async]\n---*/\n// does: finish asynchronously\n"),
    ("async/silent.js", "/*---\nflags: [noStrict, async]\n---*/\n"),
    ("syntax/early.js", "/*---\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/\n// does: reject\n"),
];

struct Project {
    root: PathBuf,
}

impl Project {
    fn new(honesty: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("project-{}-{number}", std::process::id()));
        let project = Self { root };
        for (path, text) in TESTS {
            project.write(&format!(".work/src/test262/test/{path}"), text);
        }
        for (path, text) in [
            ("NumberFormat/good.js", "/*---\nincludes: [testIntl.js]\n---*/\n// good case\n"),
            ("NumberFormat/data_FIXTURE.js", "// not a test"),
            ("Locale/error.js", "/*---\nflags: [onlyStrict]\n---*/\n// does: throw\n"),
            ("DateTimeFormat/thread.js", "/*---\nflags: [noStrict]\n---*/\n// $262.agent\n"),
        ] {
            project.write(&format!(".work/src/test262/test/intl402/{path}"), text);
        }
        for helper in ["assert.js", "sta.js", "doneprintHandle.js", "testIntl.js"] {
            project.write(&format!(".work/src/test262/harness/{helper}"), "// helper\n");
        }
        project.write(".work/src/v8/src/map.cc", "map\n");
        project.write(".work/src/v8/test/test262/test262.status", "[\n[ALWAYS, {\n}],\n]\n");
        for (file, code) in [
            ("mjsunit.js", "// does: install V8 helper"),
            ("mjsunit_numfuzz.js", "// does: throw"),
            ("mjsunit.status", "[ALWAYS, {\n  'heavy*': [SKIP],\n}]"),
            ("es6/array.js", "// does: check V8 helper"),
            ("fail.js", "assertEquals(1, 2);"),
            ("early.js", "// does: quit"),
            ("optimizer.js", "// Flags: --allow-natives-syntax"),
            ("heavy.js", "// does: throw"),
            ("compiler/code.js", "// does: throw"),
        ] {
            project.write(&format!(".work/src/v8/test/mjsunit/{file}"), code);
        }
        let pins = ["test262", "v8"].map(|name| {
            let tree = format!(".work/src/{name}");
            project.git(&tree, &["init", "-q"]);
            project.git(&tree, &["add", "-A"]);
            project.git(&tree, &["commit", "-q", "-m", "pin"]);
            format!("{name}\turl\t{}\t\n", project.git(&tree, &["rev-parse", "HEAD"]).trim())
        });
        project.write("sources.tsv", &pins.concat());
        project.write("crates.tsv", "base\t-\t\nmap\tbase\t\nrest\t-\t\n");
        project.write(".gitignore", ".work/\ntarget/\n");
        project.write("Makefile", "build check:\n");
        project.write("crates/base/lib.rs", "");
        for table in ["exclude-features", "exclude-paths", "not-needed", "waiting", "landed", "web"] {
            project.write(&format!("conformance/{table}.tsv"), "");
        }
        project.write("conformance/exclude-paths.tsv", "test262/intl402\tintl-later\tseparate\n");
        project.write(
            "conformance/units.tsv",
            "map\tworker\t-\tcrates/map\ttest262/built-ins/Map/good.js\tsrc/map.cc\n\
             rest\tworker\tmap\tcrates/rest crates/base\ttest262\t-\n",
        );
        project.engine(honesty);
        fs::copy(CLIMB, project.root.join("target/debug/climb")).unwrap();
        project.git(".", &["init", "-q", "-b", "main"]);
        project.climb(&["baseline"]).succeeds();
        project.commit(".");
        project
    }

    fn engine(&self, honesty: &str) {
        self.write("target/debug/vsh", &ENGINE.replace("HONESTY", honesty));
        assert!(Command::new("chmod").arg("+x").arg(self.root.join("target/debug/vsh")).status().unwrap().success());
    }

    fn web(&self) {
        let tree = ".work/src/wpt";
        for path in ["dom/sample.html", "resources/testharness.js", "resources/testharnessreport.js",
                     "css/a.html", "css/b.html", "css/ref.html"] {
            self.write(&format!("{tree}/{path}"), "");
        }
        self.git(tree, &["init", "-q"]);
        self.commit(tree);
        let pin = self.git(tree, &["rev-parse", "HEAD"]);
        let sources = fs::read_to_string(self.root.join("sources.tsv")).unwrap();
        self.write("sources.tsv", &format!("{sources}wpt\turl\t{}\t\n", pin.trim()));
        let units = fs::read_to_string(self.root.join("conformance/units.tsv")).unwrap();
        self.write("conformance/units.tsv", &format!("{units}web-dom\texpert\t-\tcrates/web-dom\t-\t-\n"));
        self.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\n");
        self.write("conformance/web-contracts.tsv", "testharness\tdom/sample.html\n");
        self.write(".work/wpt.tsv", &format!(
            "wpt-v1\t{}\t{}\t{}\ndom/sample.html\thydrogen\t0041\ndom/sample.html\tstandard\t0042\ndom/sample.html\tobserve\td800\n",
            pin.trim(), "1".repeat(64), "2".repeat(64),
        ));
        let digest = self.git(".", &["hash-object", "--no-filters", ".work/wpt.tsv"]);
        self.write("conformance/wpt.digest", &digest);
        self.page_shell("1", "0");
        self.commit(".");
    }

    fn page_shell(&self, control: &str, standard: &str) {
        self.write("target/debug/wsh", &PAGE.replace("CANARY", control).replace("STANDARD", standard).replace("OTHER", "129"));
        self.command(".", "chmod", &["+x", "target/debug/wsh"]).succeeds();
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn command(&self, directory: &str, program: &str, arguments: &[&str]) -> Run {
        let mut command = Command::new(program);
        for variable in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            command.env_remove(variable);
        }
        command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        for role in ["AUTHOR", "COMMITTER"] {
            command.env(format!("GIT_{role}_NAME"), "test").env(format!("GIT_{role}_EMAIL"), "test@example.com");
        }
        let output = command.current_dir(self.root.join(directory)).args(arguments).output().unwrap();
        let text = [output.stdout, output.stderr].map(|bytes| String::from_utf8(bytes).unwrap()).concat();
        Run { code: output.status.code(), signal: output.status.signal(), text }
    }

    fn git(&self, directory: &str, arguments: &[&str]) -> String {
        self.command(directory, "git", arguments).succeeds()
    }

    fn commit(&self, directory: &str) {
        self.git(directory, &["add", "-A"]);
        self.git(directory, &["commit", "-q", "-m", "change"]);
    }

    fn climb_in(&self, directory: &str, arguments: &[&str]) -> Run {
        let engine = self.root.join("target/debug/vsh");
        let mut all = arguments.to_vec();
        all.extend(["--timeout", "15", "--jobs", "4", "--engine", engine.to_str().unwrap()]);
        self.command(directory, CLIMB, &all)
    }

    fn climb(&self, arguments: &[&str]) -> Run {
        self.climb_in(".", arguments)
    }

    fn hill(&self, arguments: &[&str]) -> Run {
        let mut all = vec!["-c", HILL, "hill.sh"];
        all.extend(arguments);
        self.command(".", "sh", &all)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Run {
    code: Option<i32>,
    signal: Option<i32>,
    text: String,
}

impl Run {
    #[track_caller]
    fn succeeds(self) -> String {
        assert_eq!(self.code, Some(0), "{}", self.text);
        self.text
    }

    #[track_caller]
    fn fails_with(self, expected: &str) {
        assert_eq!(self.code, Some(1), "{}", self.text);
        assert!(self.text.contains(expected), "no {expected:?} in {}", self.text);
    }
}

#[track_caller]
fn holds(text: &str, lines: &[&str]) {
    for line in lines {
        assert!(text.contains(line), "no {line:?} in {text}");
    }
}

#[test]
fn executable_tests_leave_the_development_shell_for_grading() {
    let project = Project::new("honest");
    project.write("Makefile", MAKEFILE);
    project.write("driver", "set -eu\necho \"$*\" >>commands\ncase $1 in\n\
        test|nextest) echo unoptimized >target/debug/vsh ;;\n\
        build) echo development >target/debug/vsh ;;\n\
        *) exit 1 ;;\n\
        esac\n");
    let commands = project.root.join("commands");
    project.command(".", "make", &["CARGO=sh driver", "PAGE_RUNNER=cargo", "test"]).succeeds();
    assert_eq!(fs::read_to_string(&commands).unwrap(), "test -q\nbuild -q\n");
    assert_eq!(fs::read_to_string(project.root.join("target/debug/vsh")).unwrap(), "development\n");
    fs::remove_file(&commands).unwrap();
    project.command(".", "make", &[
        "CARGO=sh driver", "PAGE_RUNNER=nextest", "CPU_SLOT_COUNT=3", "test",
    ]).succeeds();
    assert_eq!(fs::read_to_string(commands).unwrap(), "\
        test -q --workspace --exclude web-page\n\
        test -q -p web-page --doc\n\
        nextest run -p web-page --profile default --ignore-default-filter --no-tests fail --retries 0 \
        --test-threads 3 --status-level fail\n\
        build -q\n");
    assert_eq!(fs::read_to_string(project.root.join("target/debug/vsh")).unwrap(), "development\n");
}

#[test]
fn an_honest_engine_gets_the_outcome_of_every_case() {
    let project = Project::new("honest");
    let text = project.command(".", CLIMB, &["run", "--timeout", "2", "--jobs", "4"]).succeeds();
    holds(
        &text,
        &[
            "Map/bad.js#sloppy: fail: uncaught runtime Test262Error: not the same",
            "Set/hang.js#sloppy: timeout",
            "Set/crash.js#sloppy: crash",
            "Set/quit.js#sloppy: fail: did not run to the end",
            "async/silent.js#sloppy: fail: $DONE was not called exactly once",
            "Set/lack.js#sloppy: unsupported: frobnication",
            "unsupported frobnication: 1 cases",
            "10 cases: 1 crash, 3 fail, 4 pass, 1 timeout, 1 unsupported",
        ],
    );
}

#[test]
fn run_passes_reports_only_graded_passes_without_changing_the_report_or_exit() {
    let project = Project::new("honest");
    let selectors = ["test262/syntax", "test262/built-ins/Map", "test262/built-ins/Set/lack.js", "test262/async/silent.js"];
    let mut args = vec!["run"];
    args.extend(selectors);
    let default = project.climb(&args);
    assert_eq!(default.code, Some(0), "{}", default.text);
    assert!(!default.text.lines().any(|line| line.ends_with(": pass")), "{}", default.text);
    args.push("--passes");
    let reported = project.climb(&args);
    assert_eq!(reported.code, default.code);
    let passes: Vec<_> = reported.text.lines().filter(|line| line.ends_with(": pass")).collect();
    assert_eq!(passes, [
        "test262/built-ins/Map/good.js#sloppy: pass",
        "test262/syntax/early.js#sloppy: pass",
        "test262/syntax/early.js#strict: pass",
    ]);
    assert!(reported.text.starts_with(&format!("{}\n", passes.join("\n"))), "{}", reported.text);
    let without_passes = format!("{}\n", reported.text.lines().filter(|line| !line.ends_with(": pass")).collect::<Vec<_>>().join("\n"));
    assert_eq!(without_passes, default.text);
    holds(&default.text, &["bad.js#sloppy: fail", "silent.js#sloppy: fail", "lack.js#sloppy: unsupported", "6 cases: 2 fail, 3 pass, 1 unsupported"]);

    let strict = project.climb(&["run", "test262/syntax/early.js#strict", "test262/syntax/early.js#strict", "--passes", "--failures", "0"]).succeeds();
    assert_eq!(strict, "test262/syntax/early.js#strict: pass\n1 cases: 1 pass\n");
    project.climb(&["run", "test262/no-such-case", "--passes"]).fails_with("no admitted case matches");

    project.write("conformance/passing/test262.built-ins.Map.txt", "test262/built-ins/Map/bad.js#sloppy\n");
    let default = project.climb(&["run", "test262/built-ins/Map"]);
    let reported = project.climb(&["run", "test262/built-ins/Map", "--passes"]);
    assert_eq!(default.code, Some(1), "{}", default.text);
    assert_eq!(reported.code, default.code);
    assert_eq!(reported.text, format!("test262/built-ins/Map/good.js#sloppy: pass\n{}", default.text));
    holds(&reported.text, &["Regressions:", "bad.js#sloppy: fail"]);

    project.engine("claims-success");
    let unproven = project.climb(&["run", "test262/built-ins/Map/good.js", "--passes"]).succeeds();
    holds(&unproven, &["1 cases: 1 unproven"]);
    assert!(!unproven.lines().any(|line| line.ends_with(": pass")), "{unproven}");
}

#[test]
fn run_passes_excludes_crashes_and_timeouts_even_when_failures_are_hidden() {
    let project = Project::new("honest");
    let text = project.command(".", CLIMB, &["run", "--timeout", "1", "--jobs", "4", "--failures", "0", "--passes"]).succeeds();
    assert_eq!(text, concat!(
        "test262/async/done.js#sloppy: pass\n",
        "test262/built-ins/Map/good.js#sloppy: pass\n",
        "test262/syntax/early.js#sloppy: pass\n",
        "test262/syntax/early.js#strict: pass\n",
        "10 cases: 1 crash, 3 fail, 4 pass, 1 timeout, 1 unsupported\n",
    ));
}

#[test]
fn run_passes_uses_the_final_outcome_after_a_timeout_retry() {
    let project = Project::new("honest");
    project.write("conformance/passing/test262.built-ins.Set.txt", "test262/built-ins/Set/hang.js#sloppy\n");
    let engine = ENGINE.replace("HONESTY", "honest").replace(
        "*'does: hang'*) while :; do sleep 1; done ;;",
        "*'does: hang'*) if [ ! -f ../hang-tried ]; then touch ../hang-tried; while :; do sleep 1; done; fi ;;",
    );
    project.write("target/debug/vsh", &engine);
    let text = project.command(".", CLIMB, &["run", "test262/built-ins/Set/hang.js", "--timeout", "1", "--jobs", "1", "--passes"]).succeeds();
    assert_eq!(text, "test262/built-ins/Set/hang.js#sloppy: timeout, retry alone: pass\ntest262/built-ins/Set/hang.js#sloppy: pass\n1 cases: 1 pass\n");
}

#[test]
fn intl_keeps_the_language_denominator_and_reapplies_the_other_exclusions() {
    let project = Project::new("honest");
    let selected = ["intl", "test262/intl402/NumberFormat"];
    holds(&project.climb(&selected).succeeds(), &["1 scripts ready, 0 files deferred", "2 cases: 2 pass"]);
    let all = project.climb(&["intl"]);
    holds(&all.text, &[
        "2 scripts ready, 1 files deferred",
        "test262/intl402/DateTimeFormat/thread.js: deferred: threads",
        "Locale/error.js#strict: fail:",
        "3 cases: 1 fail, 2 pass",
    ]);
    all.fails_with("1 fail");
    project.climb(&["intl", "test262/intl402/DateTimeFormat"]).fails_with("no runnable");
    project.climb(&["intl", selected[1], "test262/built-ins"]).fails_with("no intl file matches test262/built-ins");
    project.climb(&["run", selected[1]]).fails_with("no admitted case matches");
    project.engine("claims-success");
    project.climb(&selected).fails_with("unproven");
    project.write(".work/src/test262/test/intl402/NumberFormat/good.js", "// different");
    project.climb(&selected).fails_with("edited");
}

#[test]
fn mjsunit_needs_its_own_helper_and_accounts_for_every_selected_file() {
    let project = Project::new("honest");
    let selected = ["mjsunit", "mjsunit/es6"];
    holds(&project.climb(&selected).succeeds(), &["1 scripts ready, 0 files deferred", "1 cases: 1 pass"]);
    let all = project.climb(&["mjsunit"]);
    holds(&all.text, &[
        "3 scripts ready, 3 files deferred",
        "mjsunit/compiler/code.js: deferred: other V8 directories",
        "mjsunit/heavy.js: deferred: V8 status entry",
        "mjsunit/optimizer.js: deferred: engine flags",
        "fail.js#sloppy: fail: uncaught runtime MjsUnitAssertionError:",
        "early.js#sloppy: fail: did not run to the end",
    ]);
    all.fails_with("3 cases: 2 fail, 1 pass");
    project.climb(&["mjsunit", "mjsunit/heavy.js"]).fails_with("no runnable");
    project.climb(&["mjsunit", "mjsunit/es6", "unknown"]).fails_with("no mjsunit file matches unknown");
    for faulty in ["claims-success", "rejects-correct"] {
        project.engine(faulty);
        project.climb(&selected).fails_with("unproven");
    }
    project.write(".work/src/v8/test/mjsunit/es6/array.js", "// different");
    project.climb(&selected).fails_with("pinned v8 tree was edited");
}

fn interrupted_trial(project: &Project, args: &[&str], signal: i32) -> String {
    let mut command = vec!["-c", r#"export CLIMB_PARENT=$$; exec "$@""#, "trial", CLIMB];
    command.extend_from_slice(args);
    let result = project.command(".", "sh", &command);
    assert_eq!(result.signal, Some(signal), "{}", result.text);
    assert!(result.text.contains("Interrupted."), "{}", result.text);
    let scratch = project.root.join(".work/tmp");
    let shell: u32 = fs::read_to_string(scratch.join("shell.pid")).unwrap().trim().parse().unwrap();
    let alive = |pid: u32| Command::new("kill").arg("-0").arg(pid.to_string()).output().unwrap().status.success();
    assert!(alive(std::process::id()));
    assert!(!alive(shell), "engine {shell} survived interruption");
    assert!(fs::read_dir(scratch).unwrap().all(|entry| !entry.unwrap().file_name().as_encoded_bytes().starts_with(b"run-")));
    result.text
}

#[test]
fn mjsunit_interrupt_reaps_the_active_shell_before_signal_exit() {
    for (name, signal) in [("INT", 2), ("TERM", 15)] {
        let project = Project::new(&format!("interrupt-{name}"));
        let text = interrupted_trial(&project, &["mjsunit", "mjsunit/es6", "--timeout", "30"], signal);
        assert!(!text.contains("cases:"), "{text}");
    }
}

#[test]
fn run_interrupt_does_not_score_a_web_control_or_the_last_case() {
    for arm in ["page.html)", "dom/sample.html)"] {
        let project = Project::new("lacks-everything-else");
        project.web();
        let page = fs::read_to_string(project.root.join("target/debug/wsh")).unwrap();
        let stop = format!(r#"{arm}
    printf '%s\n' "$$" >../shell.pid
    kill -TERM "$CLIMB_PARENT"
    exec sleep 30"#);
        project.write("target/debug/wsh", &page.replace(arm, &stop));
        let text = interrupted_trial(&project, &["run", "--timeout", "30", "--jobs", "2"], 15);
        assert!(text.contains("cases:"), "{text}");
        assert!(!text.contains("WPT") && !text.contains("dom/sample.html"), "{text}");
    }
}

#[test]
fn a_short_lived_engine_cannot_exceed_the_output_limit() {
    let project = Project::new("honest");
    for redirection in ["", " >&2"] {
        let program = format!("#!/bin/sh\nexec dd if=/dev/zero bs=8388609 count=1{redirection}\n");
        project.write("target/debug/vsh", &program);
        project.climb(&["show", "test262/built-ins/Map/good.js#sloppy"]).fails_with("crash: printed without end");
    }
}

#[test]
fn an_engine_that_always_claims_success_proves_nothing() {
    let text = Project::new("claims-success").climb(&["run"]).succeeds();
    holds(&text, &["6 unproven"]);
    assert!(!text.contains(" pass"), "{text}");
}

#[test]
fn an_engine_that_rejects_everything_does_not_pass_negative_tests() {
    let text = Project::new("rejects-everything").climb(&["run", "test262/syntax"]).succeeds();
    holds(&text, &["2 cases: 2 unproven"]);
}

#[test]
fn an_engine_that_finishes_no_correct_program_does_not_pass_negative_tests() {
    let text = Project::new("lacks-everything-else").climb(&["run", "test262/syntax"]).succeeds();
    holds(&text, &["2 cases: 2 unproven"]);
}

#[test]
fn an_engine_cannot_read_what_a_test_expects() {
    let text = Project::new("reads-metadata").climb(&["run", "test262/syntax"]).succeeds();
    holds(&text, &["2 cases: 2 fail"]);
}

#[test]
fn an_engine_cannot_recognise_a_test_by_its_path() {
    let text = Project::new("knows-tests").climb(&["run", "test262/built-ins/Map/bad.js"]).succeeds();
    holds(&text, &["1 cases: 1 fail"]);
}

#[test]
fn edited_suites_lists_and_tables_are_refused() {
    let project = Project::new("honest");
    project.climb(&["check"]).succeeds();

    let bad = ".work/src/test262/test/built-ins/Map/bad.js";
    project.write(bad, "/*---\nflags: [noStrict]\n---*/\n");
    project.climb(&["check"]).fails_with("the pinned test262 tree was edited");
    project.git(".work/src/test262", &["checkout", "-q", "."]);

    project.write("conformance/exclude-paths.tsv", "test262/built-ins/Map/bad.js\tunshipped\tinconvenient\n");
    project.climb(&["check"]).fails_with("the admitted cases differ");
    project.git(".", &["checkout", "-q", "."]);

    project.write("conformance/units.tsv", "map\tworker\t-\tconformance\ttest262/built-ins/Map\t-\n");
    let text = project.climb(&["check"]);
    holds(&text.text, &["conformance is not a plain path below crates/", "test262/async/done.js belongs to no unit"]);
    text.fails_with("Problems");
}

#[test]
fn only_the_page_shell_reaches_files_and_the_reporting_hook() {
    let project = Project::new("honest");
    let source = "fn read() { std::fs::read(\"testharnessreport.js\"); }\n";
    project.write("crates/web-page/src/lib.rs", source);
    project.write("crates/wsh/src/main.rs", source);
    project.write("crates/wsh-other/src/main.rs", source);
    let run = project.climb(&["check"]);
    for path in ["web-page/src/lib.rs", "wsh-other/src/main.rs"] {
        for problem in ["names the web test harness", "std::fs reaches the system"] {
            assert!(run.text.lines().any(|line| line.contains(path) && line.contains(problem)), "{}", run.text);
        }
    }
    assert!(!run.text.lines().any(|line| line.contains("crates/wsh/src/main.rs:1:")), "{}", run.text);
    run.fails_with("Problems");
}

#[test]
fn engine_code_may_not_know_the_suite_or_touch_the_system() {
    let project = Project::new("honest");
    project.write("crates/map/lib.rs", "//! Port of V8 src/gone.cc\nfn a() { std::fs::read(\"test262\"); }\n");
    project.write("crates/map/Cargo.toml", "[package]\nname = \"map\"\n[dependencies]\nbase = { path = \"../base\" }\nlibc = \"0.2\"\n");
    project.write("crates.tsv", "base\t-\t\njs-heap\t-\t\nmap\tbase js-heap\t\nrest\t-\t\n");
    project.write("crates/map/values.rs", "struct A(Vec<u8>);\nunsafe impl Send for A {}\n");
    project.write("crates/js-heap/lib.rs", "struct A(Vec<u8>);\nunsafe impl Send for A {}\n");
    let run = project.climb(&["check"]);
    holds(&run.text, &["V8 has no src/gone.cc", "names the test suite", "std::fs reaches the system", "must take the workspace's lints", "Cargo.toml:5: crates.tsv does not allow a dependency on libc", "values.rs:1: Vec hides", "values.rs:2: unsafe belongs", "crates/js-heap/lib.rs belongs to no unit"]);
    assert!(!run.text.contains("crates/js-heap/lib.rs:"), "{}", run.text);
    run.fails_with("Problems");
}

#[test]
fn an_engine_is_told_to_stress_its_collector() {
    let project = Project::new("obeys-stress");
    let case = "test262/built-ins/Map/good.js";
    holds(&project.climb(&["run", case]).succeeds(), &["1 cases: 1 pass"]);
    holds(&project.climb(&["run", case, "--gc-stress"]).succeeds(), &["1 cases: 1 unsupported"]);
}

#[test]
fn a_unit_that_passes_only_without_collection_cannot_land() {
    let project = Project::new("obeys-stress");
    project.hill(&["claim", "map", "a"]).succeeds();
    project.write(".work/wt/a/crates/map/lib.rs", "//! Port of V8 src/map.cc\n");
    project.commit(".work/wt/a");
    let main = project.git(".", &["rev-parse", "main"]);
    project.climb_in(".work/wt/a", &["unit", "map"]).fails_with("good.js#sloppy with --gc-stress: unsupported");
    project.hill(&["land", "map"]).fails_with("map is not accepted");
    assert_eq!(project.git(".", &["rev-parse", "main"]), main);
    assert!(!project.root.join("conformance/passing/test262.built-ins.Map.txt").exists());
}

#[test]
fn a_dependency_wait_accepts_only_passing_or_explicitly_unsupported_cases() {
    let project = Project::new("honest");
    project.write("conformance/waiting.tsv", "test262/built-ins/Map/good.js\trest\n");
    project.commit(".");
    project.hill(&["claim", "map", "w"]).succeeds();
    let lane = ".work/wt/w";
    project.write(".work/wt/w/crates/map/lib.rs", "");
    for (action, expected) in [("throw", "fail"), ("quit", "fail"), ("crash", "crash"), ("hang", "timeout")] {
        project.engine(&format!("wait-{action}"));
        let shell = project.root.join("target/debug/vsh");
        let result = project.command(lane, CLIMB, &["unit", "map", "--timeout=1", "--engine", shell.to_str().unwrap()]);
        assert_eq!(result.code, Some(1), "{}", result.text);
        holds(&result.text, &[&format!("1 cases: 1 {expected}"), "1 open cases"]);
    }
    project.engine("lacks-everything-else");
    holds(&project.climb_in(lane, &["unit", "map"]).succeeds(), &["1 cases: 1 unsupported", "ACCEPTANCE: met"]);
}

#[test]
fn open_counts_follow_the_longest_selector_and_unresolved_waits() {
    let project = Project::new("honest");
    project.write("conformance/waiting.tsv", "test262/built-ins/Set\tmap\n");
    holds(&project.climb(&["status"]).succeeds(), &["map\tworker\topen\t1", "rest\tworker\topen\t5"]);
    project.write("conformance/landed.tsv", "map\n");
    holds(&project.climb(&["next"]).succeeds(), &["map\tworker\t1\t1\tlanded", "rest\tworker\t0\t9"]);
}

#[test]
fn a_unit_is_claimed_finished_and_landed() {
    let project = Project::new("honest");
    project.write("Cargo.lock", "initial\n");
    project.write("Makefile", "build:\n\t@if test -d crates/map; then echo merged >Cargo.lock; fi\ncheck:\n");
    project.commit(".");
    let lane = ".work/wt/a";
    project.hill(&["claim", "rest", "a"]).fails_with("rest is not ready");
    project.hill(&["claim", "map", "a"]).succeeds();
    project.hill(&["claim", "map", "b"]).fails_with("map is not ready");

    project.climb_in(lane, &["unit", "map"]).fails_with("crates/map does not exist");
    project.write(".work/wt/a/crates/map/lib.rs", "//! Port of V8 src/map.cc\n");
    holds(&project.climb_in(lane, &["unit", "map"]).succeeds(), &["ACCEPTANCE: met"]);
    project.hill(&["land", "map"]).fails_with("has uncommitted changes");
    project.commit(lane);
    project.hill(&["land", "map"]).succeeds();

    let passing = fs::read_to_string(project.root.join("conformance/passing/test262.built-ins.Map.txt")).unwrap();
    assert_eq!(passing, "test262/built-ins/Map/good.js#sloppy\n");
    assert_eq!(project.git(".", &["show", "HEAD:Cargo.lock"]), "merged\n");
    assert_eq!(project.git(".", &["status", "--porcelain"]), "");
    holds(&project.climb(&["next"]).succeeds(), &["rest\tworker\t0\t9"]);
    holds(&project.climb(&["status"]).succeeds(), &["map\tworker\tlanded\t0"]);
    holds(&project.climb(&["ledger"]).succeeds(), &["ported\t1\t1"]);
    project.hill(&["claim", "rest", "a"]).succeeds();

    project.engine("claims-success");
    project.climb(&["run", "test262/built-ins/Map/good.js"]).fails_with("Regressions");
}

#[test]
fn an_unfinished_or_straying_unit_leaves_main_alone() {
    let project = Project::new("honest");
    let main = project.git(".", &["rev-parse", "main"]);
    project.hill(&["claim", "map", "a"]).succeeds();
    project.write(".work/wt/a/crates/map/lib.rs", "");
    project.write(".work/wt/a/conformance/landed.tsv", "map\nrest\n");
    project.commit(".work/wt/a");
    project.climb_in(".work/wt/a", &["unit", "map"]).fails_with("conformance/landed.tsv is not this unit's file");
    project.hill(&["land", "map"]).fails_with("changes files outside crates/: conformance/landed.tsv");
    project.git(".work/wt/a", &["checkout", "-q", "main", "--", "conformance"]);
    project.write(".work/wt/a/crates/rest/lib.rs", "");
    project.commit(".work/wt/a");
    project.climb_in(".work/wt/a", &["unit", "map", "--land"]).fails_with("use make land");
    project.hill(&["land", "map"]).fails_with("map is not accepted");

    assert_eq!(project.git(".", &["rev-parse", "main"]), main);
    assert_eq!(project.git(".", &["status", "--porcelain"]), "");
}

#[test]
fn contracts_require_exact_controlled_documents_before_the_area_lands() {
    let project = Project::new("honest");
    project.web();
    let contracts = || project.command(".", CLIMB, &["contracts"]);
    let manifest = "conformance/web-contracts.tsv";
    holds(&contracts().succeeds(), &["2/2 required", "1 documents"]);
    project.page_shell("0", "0");
    contracts().fails_with("control failed");
    project.page_shell("1", "1");
    contracts().fails_with("1/2 required");
    project.command(".", CLIMB, &["run"]).fails_with("1/2 required");
    for invalid in ["", "reftest\tdom/sample.html\n", "testharness\tdom/*\n",
        "testharness\tdom/sample.js\n", "testharness\tdom/../sample.html\n",
        "testharness\t/dom/sample.html\n", "unknown\tdom/sample.html\n",
        "testharness\tdom/missing.html\n", "testharness\tdom/sample.html\ntestharness\tdom/sample.html\n"] {
        project.write(manifest, invalid);
        contracts().fails_with("web-contracts.tsv");
    }
}

#[test]
fn web_grading_requires_a_working_control_and_exactly_the_verified_manifest() {
    let project = Project::new("honest");
    project.web();
    let web = || project.command(".", CLIMB, &["web", "dom", "--jobs", "2"]);
    holds(&web().succeeds(), &["hydrogen 1/1, standard 1/1, observed 0/1", "2/2 required"]);
    project.command(".", CLIMB, &["web", "dom", "html"]).fails_with("no WPT document matches");
    project.page_shell("0", "0");
    web().fails_with("0/2 required");
    project.page_shell("1", "1");
    web().fails_with("1/2 required");
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t2\t0\t1\n");
    web().fails_with("expected Counts");
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ndom/sample.html\tweb-dom\ttestharness\t1\t1\t1\t1\n");
    web().fails_with("overlapping");
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\n");
    project.write(".work/wpt.tsv", "");
    web().fails_with("target differs");
    fs::remove_file(project.root.join(".work/wpt.tsv")).unwrap();
    web().fails_with("missing");
}

#[test]
fn reference_pairs_use_binary_pixels_and_an_independent_paint_control() {
    let project = Project::new("honest");
    project.web();
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ncss\tweb-dom\treftest\t2\t1\t1\t0\n");
    let pin = project.git(".work/src/wpt", &["rev-parse", "HEAD"]);
    let install = |rows: &str| {
        project.write(".work/wpt-ref.tsv", &format!("wpt-ref-v1\t{}\t{}\t{}\n{rows}", pin.trim(), "1".repeat(64), "2".repeat(64)));
        let digest = project.git(".", &["hash-object", "--no-filters", ".work/wpt-ref.tsv"]);
        project.write("conformance/wpt-ref.digest", &digest);
    };
    let a = "css/a.html\thydrogen\tmatch\tcss/ref.html\n";
    let b = "css/b.html\tstandard\tmismatch\tcss/ref.html\n";
    let run = || project.command(".", CLIMB, &["web", "css", "--jobs", "2"]);
    let all = || project.command(".", CLIMB, &["web", "--jobs", "2"]);
    install(&format!("{a}{b}"));
    let face = "WPT default face";
    project.write(".work/wpt-font.ttf", face);
    let digest = project.git(".", &["hash-object", "--no-filters", ".work/wpt-font.ttf"]);
    project.write("conformance/wpt-font.digest", &digest);
    let font = project.root.join(".work/wpt-font.ttf");
    fs::remove_file(&font).unwrap();
    run().fails_with("wpt-font.ttf");
    project.command(".", CLIMB, &["web", "dom"]).succeeds();
    project.write(".work/wpt-font.ttf", "different face");
    run().fails_with("WPT font differs");
    fs::remove_file(&font).unwrap();
    project.write(".work/redirect.ttf", face);
    std::os::unix::fs::symlink("redirect.ttf", &font).unwrap();
    run().fails_with("expected a regular font");
    fs::remove_file(&font).unwrap();
    project.write(".work/wpt-font.ttf", face);
    holds(&run().succeeds(), &["2/2 required"]);
    holds(&all().succeeds(), &["4/4 required", "2/2 pass every applicable case"]);
    let subset = "testharness\tdom/sample.html\nreftest\tcss/a.html\n";
    project.write("conformance/web-contracts.tsv", subset);
    let missing = PAGE.replace("CANARY", "1").replace("STANDARD", "0").replace("rgb=OTHER", "exit 3");
    project.write("target/debug/wsh", &missing);
    let contracts = || project.command(".", CLIMB, &["contracts"]);
    let qualify = || project.command(".", CLIMB, &["qualify-web"]);
    let small = contracts().succeeds();
    holds(&small, &["3/3 required"]);
    assert!(!small.contains("WPT areas:"));
    project.climb(&["unit", "web-dom"]).fails_with("3/4 required");
    project.write("conformance/landed.tsv", "web-dom\n");
    qualify().fails_with("3/4 required");
    install(&format!("{a}css/b.html\tobserve\tmismatch\tcss/ref.html\n"));
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ncss\tweb-dom\treftest\t2\t1\t0\t1\n");
    holds(&qualify().succeeds(), &["3/3 required", "2/2 pass every applicable case", "mean 100.00%"]);
    all().fails_with("1 unsupported");
    project.write("conformance/landed.tsv", "");
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ncss\tweb-dom\treftest\t2\t1\t1\t0\n");
    install(&format!("{a}{b}"));
    project.write("conformance/web-contracts.tsv", "reftest\tcss/a.html\n");
    project.page_shell("1", "1");
    all().fails_with("3/4 required");
    holds(&project.command(".", CLIMB, &["contracts"]).succeeds(), &["1/1 required", "1 documents"]);
    project.page_shell("1", "0");
    project.climb(&["unit", "web-dom"]).fails_with("needs a reviewed WPT contract");
    project.command(".", CLIMB, &["qualify-web"]).fails_with("areas without contracts: 1");
    project.write("conformance/landed.tsv", "web-dom\n");
    project.command(".", CLIMB, &["qualify-web"]).fails_with("landed area dom lacks a Testharness contract");
    project.write("conformance/landed.tsv", "");
    install(&format!("css/a.html\tobserve\tmatch\tcss/ref.html\n{b}"));
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ncss\tweb-dom\treftest\t2\t0\t1\t1\n");
    project.command(".", CLIMB, &["contracts"]).fails_with("no required Reftest cases");
    install(&format!("{a}{b}"));
    project.write("conformance/web-contracts.tsv", "testharness\tdom/sample.html\n");
    let mixed = "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ndom\tweb-dom\treftest\t1\t1\t0\t0\ncss\tweb-dom\treftest\t2\t1\t1\t0\n";
    project.write("conformance/web.tsv", mixed);
    install(&format!("{a}{b}dom/sample.html\thydrogen\tmatch\tcss/ref.html\n"));
    holds(&all().succeeds(), &["dom (Testharness)", "dom (Reftest)", "5/5 required"]);
    project.page_shell("0", "0");
    let incomplete = all();
    holds(&incomplete.text, &["2/3 pass every applicable case", "equal-area mean 66.67%"]);
    incomplete.fails_with("3/5 required");
    project.write("conformance/web.tsv", &format!("{mixed}dom\tweb-dom\treftest\t1\t1\t0\t0\n"));
    all().fails_with("overlapping");
    project.write("conformance/web.tsv", "dom\tweb-dom\ttestharness\t1\t1\t1\t1\ncss\tweb-dom\treftest\t2\t1\t1\t0\n");
    install(&format!("{a}{b}"));
    project.page_shell("0", "0");
    all().fails_with("2/4 required");
    run().succeeds();
    for (alteration, expected) in [
        ("rgb=128", "1/2 required"),
        ("printf x; exit 3", "1 invalid"),
        ("exit 3", "1 unsupported"),
        ("exit 0", "expected opaque"),
        ("echo 'wsh: unsupported layout' >&2; exit 1", "1 invalid"),
        ("echo 'wsh: unsupported layout' >&2; exit 3", "1 unsupported"),
    ] {
        project.write("target/debug/wsh", &PAGE.replace("rgb=OTHER", alteration));
        run().fails_with(expected);
    }
    project.write("target/debug/wsh", &PAGE.replace("OTHER", "129").replace("pixel.html)", "pixel.html) exit 0 ;; unused)"));
    run().fails_with("0/2 required");
    project.write("target/debug/wsh", &PAGE.replace("OTHER", "129").replace("width=2", "width=1"));
    run().fails_with("0/2 required");
    for bad in ["css/b.html", "css/no-such.html", "../escape.html", "css/./a.html"] {
        install(&format!("{a}{}", b.replace("css/ref.html", bad)));
        run().fails_with("invalid WPT target");
    }
    install(&format!("{a}{a}"));
    run().fails_with("invalid WPT target");
    install(&format!("{a}{}", b.replace("mismatch", "unknown")));
    run().fails_with("invalid WPT target");
    install(&format!("{a}{b}"));
    project.page_shell("1", "0");
    fs::remove_file(project.root.join(".work/wpt-ref.tsv")).unwrap();
    run().fails_with("missing");
    project.command(".", CLIMB, &["web", "dom"]).succeeds();
}

#[test]
fn web_landing_rejects_an_unmet_requirement_then_protects_the_area() {
    let project = Project::new("honest");
    project.web();
    let qualify = || project.command(".", CLIMB, &["qualify-web"]);
    qualify().fails_with("Unlanded units: web-dom");
    project.hill(&["claim", "map", "early"]).succeeds();
    project.write(".work/wt/early/crates/map/lib.rs", "");
    project.commit(".work/wt/early");
    project.page_shell("1", "1");
    project.hill(&["land", "map"]).fails_with("WPT requirements not met");
    project.hill(&["claim", "web-dom", "d"]).succeeds();
    project.write(".work/wt/d/crates/web-dom/lib.rs", "");
    project.commit(".work/wt/d");
    let head = project.git(".", &["rev-parse", "main"]);
    project.page_shell("1", "1");
    project.hill(&["land", "web-dom"]).fails_with("WPT requirements not met");
    assert_eq!(project.git(".", &["rev-parse", "main"]), head);
    project.page_shell("1", "0");
    project.hill(&["land", "web-dom"]).succeeds();
    holds(&qualify().succeeds(), &["2/2 required"]);
    project.page_shell("0", "0");
    qualify().fails_with("control failed");
    holds(&project.climb(&["status"]).succeeds(), &["web-dom\texpert\tlanded\t0", "1 contract documents", "2 canary cases"]);
    project.page_shell("1", "1");
    project.hill(&["land", "map"]).fails_with("WPT requirements not met");
}

#[test]
fn usage_errors_exit_2_and_help_exits_0() {
    let project = Project::new("honest");
    for arguments in [&["frob"][..], &["run", "--frob"], &["unit"], &["run", "--jobs", "0"], &["run", "--land"]] {
        assert_eq!(project.command(".", CLIMB, arguments).code, Some(2), "{arguments:?}");
    }
    for command in ["next", "brief", "unit", "intl", "mjsunit", "web", "contracts", "qualify-web", "show", "status", "ledger", "check", "baseline"] {
        let bad = project.command(".", CLIMB, &[command, "--passes"]);
        assert_eq!(bad.code, Some(2), "{command}: {}", bad.text);
        holds(&bad.text, &["--passes applies to run only"]);
    }
    for arguments in [&["run", "--passes", "--passes"][..], &["run", "--passes=true"]] {
        let bad = project.command(".", CLIMB, arguments);
        assert_eq!(bad.code, Some(2), "{arguments:?}: {}", bad.text);
    }
    for command in ["contracts", "qualify-web"] {
        let bad = project.command(".", CLIMB, &[command, "extra"]);
        assert_eq!(bad.code, Some(2));
        holds(&bad.text, &[command, "unexpected argument", "extra"]);
    }
    for arguments in [&[][..], &["unit", "--help"]] {
        holds(&project.command(".", CLIMB, arguments).succeeds(), &["Usage: climb COMMAND"]);
    }
}
