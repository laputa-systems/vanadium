//! The engine's shell. Its command line and reports are specified in docs/shell.md.

use std::process::ExitCode;

const COMPLETED: u8 = 0;
const USAGE: u8 = 2;
const UNSUPPORTED: u8 = 3;

fn main() -> ExitCode {
    let mut sources = 0;
    for argument in std::env::args_os().skip(1) {
        let Some(argument) = argument.to_str() else {
            eprintln!("vsh: an argument is not UTF-8");
            return ExitCode::from(USAGE);
        };
        match argument.split_once('=') {
            Some(("--script" | "--strict" | "--module", path)) if !path.is_empty() => sources += 1,
            Some(("--max-heap", size)) if size.parse::<u32>().is_ok_and(|size| size > 0) => {}
            _ if matches!(argument, "--no-can-block" | "--gc-stress") => {}
            _ => {
                eprintln!("vsh: unknown argument {argument}");
                return ExitCode::from(USAGE);
            }
        }
    }
    if sources == 0 {
        return ExitCode::from(COMPLETED);
    }
    eprintln!("vsh: unsupported evaluation");
    ExitCode::from(UNSUPPORTED)
}
