use js_engine::Goal;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[derive(Debug)]
pub struct Options {
    pub sources: Vec<(Goal, PathBuf)>,
    pub limit_mib: u32,
    pub stress: bool,
}

#[derive(Debug)]
pub enum Action { Help, Version, Run(Options) }

#[derive(Clone, Copy, Debug)]
enum Kind { Input(Goal), Limit, Stress, NoBlock }

impl Kind {
    fn value(self) -> Option<&'static str> {
        match self {
            Self::Input(_) => Some("PATH"),
            Self::Limit => Some("MIB"),
            Self::Stress | Self::NoBlock => None,
        }
    }
}

const DEFAULT_MIB: u32 = 1024;
const HELP: [&str; 2] = ["-h", "--help"];
const VERSION: [&str; 2] = ["-v", "--version"];
const OPTIONS: [(&str, Kind, &str); 6] = [
    ("--no-can-block", Kind::NoBlock, "Disallow blocking on this agent."),
    ("--gc-stress", Kind::Stress, "Collect on every allocation and overwrite freed cells."),
    ("--max-heap", Kind::Limit, "Set a positive heap limit in MiB."),
    ("--script", Kind::Input(Goal::Script), "Run a classic script."),
    ("--strict", Kind::Input(Goal::Strict), "Run a classic script in strict mode."),
    ("--module", Kind::Input(Goal::Module), "Run a module."),
];

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Action, String> {
    let args: Vec<_> = args.into_iter().collect();
    if args.iter().take_while(|arg| *arg != "--").any(|arg| HELP.iter().any(|flag| arg == flag)) {
        return Ok(Action::Help);
    }
    if let [arg] = args.as_slice() && VERSION.iter().any(|flag| arg == flag) {
        return Ok(Action::Version);
    }

    let mut options = Options { sources: Vec::new(), limit_mib: DEFAULT_MIB, stress: false };
    let mut seen = [false; OPTIONS.len()];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--" {
            if let Some(extra) = args.next() { return Err(format!("unexpected argument {extra:?}")); }
            break;
        }
        let mut parts = arg.as_bytes().splitn(2, |b| *b == b'=');
        let name = OsStr::from_bytes(parts.next().unwrap_or_default());
        let (index, &(_, kind, _)) = OPTIONS.iter().enumerate().find(|(_, (flag, _, _))| name == *flag)
            .ok_or_else(|| format!("unknown argument {arg:?}"))?;
        if seen[index] && !matches!(kind, Kind::Input(_)) { return Err(format!("repeated option {name:?}")); }
        seen[index] = true;
        let mut value = || {
            let value = match parts.next() {
                Some(bytes) => OsStr::from_bytes(bytes),
                None => args.next().filter(|s| !s.as_bytes().starts_with(b"-"))
                    .ok_or_else(|| format!("missing value for {name:?}"))?,
            };
            if value.is_empty() { return Err(format!("empty value for {name:?}")); }
            Ok(value)
        };
        match kind {
            Kind::Input(goal) => options.sources.push((goal, PathBuf::from(value()?))),
            Kind::Limit => {
                let size = value()?;
                options.limit_mib = size.to_str().and_then(|s| s.parse().ok()).filter(|n| *n > 0)
                    .ok_or_else(|| format!("invalid {name:?} size {size:?}"))?;
            }
            Kind::Stress | Kind::NoBlock => {
                if parts.next().is_some() { return Err(format!("unexpected value for {name:?}")); }
                if matches!(kind, Kind::Stress) { options.stress = true; }
            }
        }
    }
    Ok(Action::Run(options))
}

pub fn help() -> String {
    let mut text = String::from("Run UTF-8 JavaScript files in order in one realm. Drain jobs after each file.\n\nUsage\n  vsh");
    for (flag, kind, _) in OPTIONS {
        text.push_str(&format!(" [{flag}"));
        if let Some(value) = kind.value() { text.push_str(&format!("={value}")); }
        text.push(']');
        if matches!(kind, Kind::Input(_)) { text.push_str("..."); }
    }
    text.push_str("\n\nOptions (use '=' or a space before a value)\n");
    for (flag, kind, description) in OPTIONS {
        let label = kind.value().map_or_else(|| flag.to_owned(), |value| format!("{flag}={value}"));
        text.push_str(&format!("  {label:<20} {description}"));
        match kind {
            Kind::Limit => text.push_str(&format!(" Default {DEFAULT_MIB}.")),
            Kind::Input(_) => text.push_str(" Repeatable."),
            Kind::Stress | Kind::NoBlock => {}
        }
        text.push('\n');
    }
    text.push_str(&format!("  {:<20} Show this help.\n  {:<20} Show the build revision.\n",
        HELP.join(", "), VERSION.join(", ")));
    text.push_str("Use -- to end options. No positional arguments or runtime environment settings.\n\
        Without files, initialize the shell and exit silently.\n\nExamples\n");
    for (flag, kind, _) in OPTIONS {
        if let Kind::Input(goal) = kind {
            let path = if goal == Goal::Module { "main.mjs" } else { "example.js" };
            text.push_str(&format!("  vsh {flag}={path}\n"));
        }
    }
    text.push_str("\nExit status is 0 on success, 1 on an uncaught exception or shell failure,\n\
        2 for invalid arguments, 3 for unsupported features and 4 for heap exhaustion.\n\
        Ctrl-C (SIGINT), SIGTERM, SIGHUP and SIGQUIT stop scripts at the next engine\n\
        check. A blocking I/O operation may delay cleanup until it returns. After\n\
        cleanup vsh re-raises the signal (shell status 130 for SIGINT).\n\
        A second signal forces exit. Discard partial output and rerun from the start.\n\
        This shell requires Unix. Tested on Threadripper running Linux x86-64.\n\
        Script output goes to stdout and diagnostics go to stderr.\n\n\
        Vanadium at https://github.com/laputa-systems/vanadium\n\
        See docs/shell.md for the harness protocol and docs/roadmap.md for open work.\n");
    text
}

pub fn version() -> String {
    let package = env!("CARGO_PKG_VERSION");
    match option_env!("VANADIUM_REVISION").filter(|s| !s.is_empty()) {
        Some(revision) => format!("vsh {package} (git {revision})\n"),
        None => format!("vsh {package} (unversioned)\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn mixed_inputs_keep_order_and_raw_path_bytes() {
        let path = OsStr::from_bytes(b"example=\xff.js");
        let args = [
            OsString::from("--max-heap"), "32".into(), "--script=a".into(),
            "--strict".into(), path.to_owned(), "--script=b".into(), "--module=c".into(), "--".into(),
        ];
        let Ok(Action::Run(options)) = parse(args) else { panic!("valid script arguments"); };
        assert_eq!(options.limit_mib, 32);
        assert_eq!(options.sources, [
            (Goal::Script, "a".into()), (Goal::Strict, path.into()),
            (Goal::Script, "b".into()), (Goal::Module, "c".into()),
        ]);
    }

    #[test]
    fn options_are_unique_and_examples_parse() {
        let mut names = HashSet::new();
        let help = help();
        for flag in OPTIONS.map(|(flag, _, _)| flag).into_iter().chain(HELP).chain(VERSION) {
            assert!(names.insert(flag), "duplicate flag {flag}");
            assert!(help.contains(flag), "{flag}");
        }
        let mut examples = 0;
        for command in help.lines().skip_while(|line| *line != "Examples").skip(1).take_while(|line| !line.is_empty()) {
            let args = command.strip_prefix("  vsh ").unwrap().split_whitespace().map(OsString::from);
            let Ok(Action::Run(options)) = parse(args) else { panic!("{command}"); };
            assert_eq!(options.sources.len(), 1);
            examples += 1;
        }
        assert_eq!(examples, 3);
    }
}
