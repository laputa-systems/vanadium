use std::process::{Command, Output};

fn shell(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wsh")).args(args).output().unwrap()
}

#[test]
fn offline_help_and_version() {
    let help = shell(&[]);
    assert!(help.status.success());
    assert!(help.stderr.is_empty());
    let text = std::str::from_utf8(&help.stdout).unwrap();
    for term in ["--font=FILE", "16 MiB", "no symlinks", "SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT", "next host checkpoint", "engine checkpoint", "re-raises the signal",
                 "Host cancellation without a signal exits with status 130 and no answer",
                 "blocking read or write can delay cleanup", "second signal forces exit", "Discard partial output"] {
        assert!(text.contains(term), "{term} missing in {text}");
    }
    let mut lines = text.lines();
    for section in ["Usage", "Required exactly once", "Output modes", "Offline commands", "Examples", "Exit status"] {
        assert!(lines.any(|line| line.starts_with(section)), "{section} in {text}");
    }
    for args in [&["-h"][..], &["--help"], &["--root=absent", "-h"]] {
        assert_eq!(shell(args), help);
    }
    let version = shell(&["--version"]);
    assert!(version.status.success());
    assert!(version.stderr.is_empty());
    let revision = match option_env!("VANADIUM_REVISION").filter(|s| !s.is_empty()) {
        Some(s) => format!("git {s}"),
        None => "unversioned".into(),
    };
    assert_eq!(version.stdout, format!("wsh {} ({revision})\n", env!("CARGO_PKG_VERSION")).as_bytes());
    assert_eq!(shell(&["-v"]), version);
}

#[test]
fn invalid_arguments_name_the_problem() {
    for (args, offending) in [
        (&["--root=a", "--dump=dom"][..], "--document"),
        (&["--root=a", "--root=b"], "--root"),
        (&["--root=a", "--document=x", "--dump=bad"], "bad"),
        (&["--root=a", "--document=../evil", "--dump=dom"], "../evil"),
        (&["--script=extra"], "--script"),
        (&["--", "extra"], "extra"),
        (&["--root"], "--root"),
        (&["--font"], "--font"),
        (&["--font="], "--font"),
        (&["--font=one", "--font", "two"], "--font"),
    ] {
        let output = shell(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(message.starts_with("wsh: ") && message.contains(offending) && message.contains("wsh -h"), "{message}");
    }
}

#[test]
fn document_without_a_report_never_produces_a_passing_result() {
    let output = shell(&["--root=tests", "--document=no-report.html", "--dump=tests"]);
    assert!(output.stdout.is_empty());
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    match output.status.code() {
        Some(3) => assert!(diagnostic.trim_end().starts_with("wsh: unsupported "), "{diagnostic}"),
        Some(1) => assert_eq!(diagnostic, "wsh: missing or incomplete test report\n"),
        status => panic!("unexpected status {status:?} with {diagnostic:?}"),
    }
}

#[test]
fn font_is_checked_for_geometry_and_pixels_only() {
    let base = ["--root=tests", "--document=no-report.html"];
    for dump in ["--dump=layout", "--dump=pixels"] {
        let run = |font| shell(&[base[0], base[1], dump, "--font", font]);
        let unsupported = run("tests/no-report.html");
        assert_eq!(unsupported.status.code(), Some(3));
        assert!(unsupported.stdout.is_empty());
        assert_eq!(unsupported.stderr, b"wsh: unsupported invalid default font\n");
        for path in ["tests", "/dev/null", "tests/absent.ttf"] {
            let output = run(path);
            assert_eq!(output.status.code(), Some(1), "{path}");
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8(output.stderr).unwrap().contains("--font"));
        }
        let no_face = shell(&[base[0], base[1], dump]);
        assert_eq!(no_face.status.code(), Some(3));
        assert!(no_face.stdout.is_empty());
        assert_eq!(no_face.stderr, b"wsh: unsupported text layout\n");
    }
    for dump in ["--dump=dom", "--dump=tests"] {
        let ordinary = shell(&[base[0], base[1], dump]);
        assert_eq!(shell(&[base[0], base[1], dump, "--font=absent.ttf"]), ordinary);
    }
}
