//! `climb` grades the engine against the pinned suites and hands out work.

mod commands;
mod layout;
mod ledger;
mod lint;
mod mjsunit;
mod runner;
mod score;
mod status_file;
mod suite;
mod units;
mod web;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

struct ScriptCommand {
    name: &'static str,
    parameter: &'static str,
    summary: &'static str,
    example: &'static str,
    execute: fn(&[String], &Options) -> Result<bool, String>,
}

const SCRIPTS: &[ScriptCommand] = &[
    ScriptCommand {
        name: "run", parameter: "SELECTOR",
        summary: "run the test262 cases below suite paths, or all admitted cases",
        example: "test262/built-ins/Map test262/language/statements/for-of",
        execute: commands::run,
    },
    ScriptCommand {
        name: "intl", parameter: "PATH",
        summary: "grade the deferred test262 Intl files separately from the language score",
        example: "test262/intl402/NumberFormat",
        execute: commands::intl,
    },
    ScriptCommand {
        name: "mjsunit", parameter: "PATH",
        summary: "grade synchronous V8 scripts and report deferred files",
        example: "mjsunit/es6/array-concat-arity.js",
        execute: commands::mjsunit,
    },
];

fn help() -> String {
    let scripts = SCRIPTS.iter().map(|command| {
        let usage = format!("{} [{}...]", command.name, command.parameter);
        format!("  {usage:19}{}", command.summary)
    }).collect::<Vec<_>>().join("\n");
    let examples = SCRIPTS.iter().map(|command| {
        format!("  climb {} {}", command.name, command.example)
    }).collect::<Vec<_>>().join("\n");
    format!("\
climb - grade the engine against the pinned suites and hand out work

Usage: climb COMMAND [ARGUMENTS] [OPTIONS]

Work:
  next               list the units that can be claimed now, best first
  brief UNIT         print everything a worker needs to start a unit
  unit UNIT          check a unit's files, lint and cases; ends with ACCEPTANCE
{scripts}
  web [PATH...]      grade WPT documents below each path, or the full recorded target
  contracts          grade the protected WPT documents
  qualify-web        require landed areas and regrade every applicable WPT case
  show CASE          run one case and print its source path and output
Project:
  status             print progress by unit and in total
  ledger [PREFIX]    print which V8 files are ported; with PREFIX, list open ones
  check              check the pins, the tables, the port headers and the lint rules
  baseline           record a new set of admitted cases (coordinator only)

Options:
  --engine PATH      shell (default: target/debug/wsh for WPT, target/debug/vsh for scripts)
  --jobs N           cases to run at once (default: CPU_SLOT_COUNT, else all cores)
  --timeout SECONDS  time limit of one case (default: 10)
  --failures N       failures to print in full (default: 20)
  --passes           print passing case IDs (run only)
  --gc-stress        collect at every allocation (run and show only). Raise --timeout too
  --land             with unit: also run every passing case, then record the unit (make land only)
  -h, --help         print this help

Examples:
  climb brief map-set
{examples}
  climb web dom/nodes --jobs 2
  climb contracts
  climb qualify-web --jobs 2
  climb show 'test262/built-ins/Map/length.js#strict'
  climb unit map-set --jobs 4
  climb ledger src/builtins/

A case is SUITE/PATH#MODE with mode sloppy, strict, module or raw.
Exit status: 0 success, 1 failure or unmet acceptance, 2 usage error.
In script batches Ctrl-C or SIGTERM stops dispatch, reaps active shells and
discards partial grades. A second signal forces exit. After Ctrl-C (130),
restart from the beginning. Only a complete unit --land records anything.
")
}

pub struct Options {
    pub engine: Option<PathBuf>,
    pub jobs: usize,
    pub timeout: Duration,
    pub failures: usize,
    pub passes: bool,
    pub gc_stress: bool,
    pub land: bool,
}

enum Request {
    Help,
    Command { name: String, arguments: Vec<String>, options: Options },
}

fn main() -> ExitCode {
    let request = match parse(std::env::args_os().skip(1)) {
        Ok(request) => request,
        Err(message) => return usage(&message),
    };
    let (name, arguments, options) = match request {
        Request::Help => {
            print!("{}", help());
            return ExitCode::SUCCESS;
        }
        Request::Command { name, arguments, options } => (name, arguments, options),
    };
    if let Some(command) = SCRIPTS.iter().find(|command| command.name == name) {
        return shell_interrupt::run(|| {
            let result = (command.execute)(&arguments, &options);
            if shell_interrupt::interrupted() { ExitCode::FAILURE } else { finish(result) }
        });
    }
    let result = match (name.as_str(), &arguments[..]) {
        ("next", []) => commands::next(),
        ("brief", [unit]) => commands::brief(unit),
        ("unit", [unit]) => commands::unit(unit, &options),
        ("web", selectors) => commands::web(web::Selection::Corpus(selectors), &options),
        ("contracts", []) => commands::web(web::Selection::Contracts, &options),
        ("qualify-web", []) => commands::web(web::Selection::Qualification, &options),
        ("contracts" | "qualify-web", [arg, ..]) => {
            return usage(&format!("{name}: unexpected argument {arg:?}"));
        }
        ("show", [case]) => commands::show(case, &options),
        ("status", []) => commands::status(),
        ("ledger", []) => commands::ledger(None),
        ("ledger", [prefix]) => commands::ledger(Some(prefix)),
        ("check", []) => commands::check(),
        ("baseline", []) => commands::baseline(),
        ("next" | "brief" | "unit" | "show" | "status" | "ledger" | "check" | "baseline", _) => {
            return usage(&format!("{name}: wrong number of arguments"));
        }
        _ => return usage(&format!("unknown command {name:?}")),
    };
    finish(result)
}

fn finish(result: Result<bool, String>) -> ExitCode {
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("climb: {message}");
            ExitCode::FAILURE
        }
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("climb: {message}; see climb --help");
    ExitCode::from(2)
}

fn parse(arguments: impl Iterator<Item = std::ffi::OsString>) -> Result<Request, String> {
    let mut words = Vec::new();
    for argument in arguments {
        words.push(argument.into_string().map_err(|argument| format!("{} is not UTF-8", argument.display()))?);
    }
    if words.is_empty() || words.iter().any(|word| word == "-h" || word == "--help") {
        return Ok(Request::Help);
    }
    let slots = std::env::var("CPU_SLOT_COUNT").ok().and_then(|count| count.parse().ok());
    let mut options = Options {
        engine: None,
        jobs: slots.or_else(|| std::thread::available_parallelism().ok().map(usize::from)).unwrap_or(1),
        timeout: Duration::from_secs(10),
        failures: 20,
        passes: false,
        gc_stress: false,
        land: false,
    };
    let mut positional = Vec::new();
    let mut seen = Vec::new();
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        let Some(option) = word.strip_prefix("--") else {
            positional.push(word);
            continue;
        };
        if option.is_empty() {
            positional.extend(words);
            break;
        }
        let flag = match option {
            "land" => Some(&mut options.land),
            "passes" => Some(&mut options.passes),
            "gc-stress" => Some(&mut options.gc_stress),
            _ => None,
        };
        if let Some(flag) = flag {
            if std::mem::replace(flag, true) {
                return Err(format!("--{option} is given twice"));
            }
            continue;
        }
        let (name, value) = match option.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (option.to_owned(), None),
        };
        if seen.contains(&name) {
            return Err(format!("--{name} is given twice"));
        }
        let mut value = || value.clone().or_else(|| words.next()).ok_or_else(|| format!("--{name} needs a value"));
        let number = |value: String, least: usize| {
            let number = value.parse().ok().filter(|number| *number >= least);
            number.ok_or_else(|| format!("--{name} needs a number of at least {least}, not {value:?}"))
        };
        match name.as_str() {
            "engine" => {
                let path = value()?;
                options.engine = Some(std::path::absolute(&path).map_err(|error| format!("--engine {path:?}: {error}"))?);
            }
            "jobs" => options.jobs = number(value()?, 1)?,
            "timeout" => options.timeout = Duration::from_secs(number(value()?, 1)? as u64),
            "failures" => options.failures = number(value()?, 0)?,
            _ => return Err(format!("unknown option --{name}")),
        }
        seen.push(name);
    }
    let mut positional = positional.into_iter();
    let name = positional.next().ok_or("no command")?;
    if options.land && name != "unit" {
        return Err("--land applies to unit only".into());
    }
    if options.passes && name != "run" {
        return Err("--passes applies to run only".into());
    }
    if options.gc_stress && !matches!(name.as_str(), "run" | "show") {
        return Err("--gc-stress applies to run and show only".into());
    }
    Ok(Request::Command { name, arguments: positional.collect(), options })
}

#[cfg(test)]
mod tests {
    use super::{Request, SCRIPTS, help, parse};

    #[test]
    fn every_example_in_the_help_parses() {
        let help = help();
        for script in SCRIPTS {
            assert!(help.contains(&format!("  climb {} {}\n", script.name, script.example)));
        }
        let examples: Vec<&str> = help.lines().filter_map(|line| line.strip_prefix("  climb ")).collect();
        assert!(examples.len() > 3);
        for example in examples {
            let words = example.split(' ').map(|word| word.trim_matches('\'').into());
            assert!(matches!(parse(words), Ok(Request::Command { .. })), "{example}");
        }
    }

    #[test]
    fn options_are_strict() {
        let refused = |words: &[&str]| parse(words.iter().map(Into::into)).err().unwrap_or_default();
        assert_eq!(refused(&["run", "--jobs", "1", "--jobs=2"]), "--jobs is given twice");
        assert_eq!(refused(&["run", "--gc-stress", "--gc-stress"]), "--gc-stress is given twice");
        assert_eq!(refused(&["run", "--jobs"]), "--jobs needs a value");
        assert_eq!(refused(&["run", "--frob"]), "unknown option --frob");
        assert_eq!(refused(&["unit", "map", "--gc-stress"]), "--gc-stress applies to run and show only");
        let after = parse(["show", "--", "--odd"].iter().map(Into::into));
        assert!(matches!(after, Ok(Request::Command { arguments, .. }) if arguments == ["--odd"]));
    }
}
