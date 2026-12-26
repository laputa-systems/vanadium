use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use web_page::Request;

use crate::resources;

#[derive(Debug)]
pub struct Options {
    pub root: PathBuf,
    pub document: String,
    pub request: Request,
    pub font: Option<PathBuf>,
}

#[derive(Debug)]
pub enum Action { Help, Version, Page(Options) }

const ROOT: &str = "--root";
const DOCUMENT: &str = "--document";
const FONT: &str = "--font";
const DUMP: &str = "--dump";
const HELP: [&str; 2] = ["-h", "--help"];
const VERSION: [&str; 2] = ["-v", "--version"];

type Flag = (&'static str, &'static str, &'static str);

struct ValueFlags {
    required: [Flag; 3],
    optional: [Flag; 1],
}

const FLAGS: ValueFlags = ValueFlags {
    required: [
        (ROOT, "DIR", "Use DIR as the read-only root for the document and resources."),
        (DOCUMENT, "PATH", "Load one HTML document at a UTF-8 path relative to DIR."),
        (DUMP, "MODE", "Write one complete answer to standard output."),
    ],
    optional: [
        (FONT, "FILE", "Use face 0 of one local OpenType font for layout and pixels only.
                Supply a regular file up to 16 MiB with no symlinks.
                Relative paths use the working directory, independently of --root."),
    ],
};

const MODES: [(&str, Request, &str); 4] = [
    ("dom", Request::Dom, "UTF-8 HTML serialization"),
    ("layout", Request::Layout, "tree-order rows of node, x, y, width and height separated by tabs"),
    ("pixels", Request::Pixels, "800 by 600 straight RGBA pixels over white in row order"),
    ("tests", Request::Run, "tab-separated case and completion lines with UTF-16 names in hex"),
];

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Action, String> {
    let args: Vec<_> = args.into_iter().collect();
    if args.is_empty() || args.iter().take_while(|arg| *arg != "--").any(|arg| HELP.iter().any(|h| arg == h)) {
        return Ok(Action::Help);
    }
    if let [arg] = args.as_slice() && VERSION.iter().any(|v| arg == v) {
        return Ok(Action::Version);
    }
    let mut required = FLAGS.required.map(|(flag, _, _)| (flag, None));
    let mut optional = FLAGS.optional.map(|(flag, _, _)| (flag, None));
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--" {
            if let Some(extra) = args.next() { return Err(format!("unexpected argument {extra:?}")); }
            break;
        }
        let mut parts = arg.as_bytes().splitn(2, |b| *b == b'=');
        let name = OsStr::from_bytes(parts.next().unwrap_or_default());
        let (_, slot) = required.iter_mut().chain(&mut optional).find(|(flag, _)| name == *flag)
            .ok_or_else(|| format!("unknown argument {arg:?}"))?;
        if slot.is_some() { return Err(format!("repeated option {name:?}")); }
        let value = match parts.next() {
            Some(value) => OsStr::from_bytes(value),
            None => args.next().filter(|value| !value.as_bytes().starts_with(b"-"))
                .ok_or_else(|| format!("missing value for {name:?}"))?,
        };
        if value.is_empty() { return Err(format!("empty value for {name:?}")); }
        *slot = Some(value);
    }
    let [root, document, dump] = required.map(|(flag, value)| value.ok_or_else(|| format!("missing {flag}")));
    let [(_, font)] = optional;
    let root = PathBuf::from(root?);
    let document = document?;
    let document = document.to_str().and_then(resources::document)
        .ok_or_else(|| format!("invalid {DOCUMENT} path {document:?}"))?;
    let dump = dump?;
    let request = MODES.iter().find(|(name, _, _)| dump == *name)
        .map(|(_, request, _)| *request).ok_or_else(|| format!("invalid {DUMP} mode {dump:?}"))?;
    Ok(Action::Page(Options { root, document, request, font: font.map(PathBuf::from) }))
}

pub fn help() -> String {
    let mut text = String::from("wsh loads one local HTML document at 800 by 600 CSS pixels and scale one.\n\nUsage\n  wsh");
    for (flag, value, _) in FLAGS.required { text.push_str(&format!(" {flag}={value}")); }
    for (flag, value, _) in FLAGS.optional { text.push_str(&format!(" [{flag}={value}]")); }
    text.push('\n');
    for (heading, flags) in [
        ("Required exactly once", FLAGS.required.as_slice()),
        ("Optional, at most once", FLAGS.optional.as_slice()),
    ] {
        text.push_str(&format!("\n{heading}, with '=' or a space before the value\n"));
        for (flag, value, description) in flags {
            text.push_str(&format!("  {flag}={value}    {description}\n"));
        }
    }
    text.push_str("\nOutput modes\n");
    for (name, _, description) in MODES { text.push_str(&format!("  {name:<8} {description}\n")); }
    text.push_str(&format!("\nOffline commands\n  {}    Show this help. No arguments also shows help.\n  {}    Show the version and build revision.\n",
        HELP.join(", "), VERSION.join(", ")));
    text.push_str("\nExamples\n");
    for (mode, _, _) in MODES {
        let font = if mode == "pixels" { format!(" {FONT}=roman.ttf") } else { String::new() };
        text.push_str(&format!("  wsh {ROOT}=site {DOCUMENT}=index.html {DUMP}={mode}{font}\n"));
    }
    text.push_str("\nUse -- to end options. No positional arguments or runtime environment settings.\n\
        Exit status is 0 on success, 1 on load, evaluation or output failure,\n\
        2 for invalid arguments and 3 for an unsupported feature.\n\
        Host cancellation without a signal exits with status 130 and no answer.\n\
        Ctrl-C (SIGINT), SIGTERM, SIGHUP and SIGQUIT stop work at the next host checkpoint\n\
        or at an engine checkpoint during script execution.\n\
        The shell cleans up and re-raises the signal (shell status 130 for Ctrl-C).\n\
        A blocking read or write can delay cleanup. A second signal forces exit immediately.\n\
        Discard partial output and rerun.\n\
        This shell requires x86-64 Linux with /proc/self/fd.\n\n\
        Vanadium at https://github.com/laputa-systems/vanadium\n\
        See docs/page-shell.md for the formats and docs/roadmap.md for open work.\n");
    text
}

pub fn version() -> String {
    let package = env!("CARGO_PKG_VERSION");
    match option_env!("VANADIUM_REVISION").filter(|s| !s.is_empty()) {
        Some(revision) => format!("wsh {package} (git {revision})\n"),
        None => format!("wsh {package} (unversioned)\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn every_example_parses_with_unique_options_and_modes() {
        let mut names = HashSet::new();
        let flags = FLAGS.required.into_iter().chain(FLAGS.optional).map(|(flag, _, _)| flag);
        for name in flags.chain(HELP).chain(VERSION) {
            assert!(names.insert(name), "duplicate option {name}");
        }
        let help = help();
        let examples: Vec<_> = help.lines().skip_while(|line| *line != "Examples")
            .filter_map(|line| line.strip_prefix("  wsh ")).collect();
        assert_eq!(examples.len(), MODES.len());
        for ((mode, expected, _), example) in MODES.into_iter().zip(examples) {
            assert!(names.insert(mode), "duplicate mode {mode}");
            let Action::Page(options) = parse(example.split_whitespace().map(OsString::from)).unwrap()
                else { panic!("invalid example {example}") };
            assert_eq!(options.request, expected);
            assert_eq!(options.document, "/index.html");
            assert_eq!(options.font, (expected == Request::Pixels).then(|| PathBuf::from("roman.ttf")));
        }
    }

    #[test]
    fn value_flags_reject_duplicates_and_missing_values() {
        for (flag, _, _) in FLAGS.required.into_iter().chain(FLAGS.optional) {
            let duplicate = [format!("{flag}=one").into(), flag.into(), "two".into()];
            assert_eq!(parse(duplicate).unwrap_err(), format!("repeated option {flag:?}"));
            assert_eq!(parse([flag.into()]).unwrap_err(), format!("missing value for {flag:?}"));
            assert_eq!(parse([flag.into(), "--".into()]).unwrap_err(), format!("missing value for {flag:?}"));
            assert_eq!(parse([format!("{flag}=").into()]).unwrap_err(), format!("empty value for {flag:?}"));
        }
        for (args, message) in [
            (["--document=x", "--dump=dom"], "missing --root"),
            (["--root=site", "--dump=dom"], "missing --document"),
            (["--root=site", "--document=x"], "missing --dump"),
            (["--root=site", "--document=../x"], "invalid --document path \"../x\""),
        ] {
            assert_eq!(parse(args.map(OsString::from)).unwrap_err(), message);
        }
    }

    #[test]
    fn explicit_help_describes_each_value_flag_once() {
        for flag in ["-h", "--help"] {
            assert!(matches!(parse([flag.into()]), Ok(Action::Help)));
        }
        let text = help();
        assert!(text.contains("  wsh --root=DIR --document=PATH --dump=MODE [--font=FILE]\n"));
        assert!(text.contains("Optional, at most once"));
        for (flag, value, _) in FLAGS.required.into_iter().chain(FLAGS.optional) {
            let label = format!("  {flag}={value} ");
            assert_eq!(text.lines().filter(|line| line.starts_with(&label)).count(), 1, "{flag}");
        }
    }

    #[test]
    fn native_root_and_separate_arguments() {
        let root = OsString::from_vec(vec![0xfe, b'a']);
        let args = [ROOT.into(), root.clone(), DOCUMENT.into(), "p.html".into(), DUMP.into(), "dom".into(), "--".into()];
        let Action::Page(options) = parse(args).unwrap() else { panic!("expected page command") };
        assert_eq!(options.root, PathBuf::from(root));
        assert_eq!(options.request, Request::Dom);
    }
}
