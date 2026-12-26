//! Rules for engine code that the compiler cannot check.

use std::path::Path;

use crate::layout::{Layout, git, read};

/// Text that lets an engine recognise the suite or the harness instead of implementing the language.
const SUITE_WORDS: [&str; 7] =
    ["test262", "asynctestcomplete", "asynctestfailure", "doneprinthandle", "sta.js", "assert.js", "case.js"];

/// The engine reaches files, the network, processes, threads, the clock and the environment only
/// through its embedder.
/// This stands in for a capability system, so it covers every crate but the shells in `EMBEDDERS`.
const SYSTEM_MODULES: [&str; 7] = ["fs", "net", "process", "env", "os", "thread", "time"];

const EMBEDDERS: [&str; 1] = ["crates/vsh/"];

const PLACEHOLDERS: [&str; 2] = ["todo!(", "unimplemented!("];

pub fn problems(layout: &Layout) -> Result<Vec<String>, String> {
    let listed = git(&layout.root, &["ls-files", "--cached", "--others", "--exclude-standard", "--", "crates"])?;
    let mut problems = Vec::new();
    for path in listed.lines() {
        let file = layout.root.join(path);
        if !file.exists() {
            continue;
        }
        if Path::new(path).file_name().is_some_and(|name| name == "build.rs") {
            problems.push(format!("{path}: engine crates have no build scripts"));
        }
        if path.ends_with("Cargo.toml") && !read(&file)?.contains("[lints]\nworkspace = true\n") {
            problems.push(format!("{path}: the crate must take the workspace's lints"));
        }
        if path.ends_with(".rs") {
            let text = read(&file)?;
            let mut found = lines(&text);
            if !EMBEDDERS.iter().any(|embedder| path.starts_with(embedder)) {
                found.extend(system_access(&text));
            }
            problems.extend(found.into_iter().map(|(line, what)| format!("{path}:{line}: {what}")));
        }
    }
    Ok(problems)
}

fn lines(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        if let Some(word) = SUITE_WORDS.iter().find(|word| lower.contains(*word)) {
            found.push((index + 1, format!("engine code names the test suite ({word})")));
        }
        if let Some(word) = PLACEHOLDERS.iter().find(|word| line.contains(*word)) {
            found.push((index + 1, format!("{word}) panics; report the missing feature as unsupported")));
        }
    }
    found
}

/// Names of system modules after `std::`, also inside a braced import that spans lines.
fn system_access(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.contains("std as ") || line.contains("extern crate") {
            found.push((index + 1, "renaming std hides access to the system".to_owned()));
        }
    }
    for (start, _) in text.match_indices("std::") {
        let rest = &text[start + "std::".len()..];
        let names: Vec<&str> = match rest.strip_prefix('{') {
            Some(group) => group.split(';').next().unwrap_or_default().split([',', '{', '}']).collect(),
            None => vec![rest],
        };
        for name in names {
            let name = name.trim_start();
            let word = name.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
            let name = if name.starts_with('*') { "*" } else { word };
            if name == "self" || name == "*" || SYSTEM_MODULES.contains(&name) {
                let line = text[..start].matches('\n').count() + 1;
                found.push((line, format!("std::{name} reaches the system; ask the embedder instead")));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{lines, system_access};

    #[test]
    fn system_modules_are_found_in_every_import_form() {
        let hits = |text: &str| system_access(text).iter().map(|hit| hit.0).collect::<Vec<_>>();
        assert_eq!(hits("use std::fs;\nlet a = std::env::var(\"A\");\n"), [1, 2]);
        assert_eq!(hits("use std::{\n    fmt,\n    net::TcpStream,\n};\n"), [1]);
        assert_eq!(hits("use std::{self as s};\nuse std as t;\nuse std::*;\n"), [2, 1, 3]);
        assert!(hits("use std::fmt;\nuse std::collections::{BTreeMap, HashMap};\nlet os = 1;\n").is_empty());
    }

    #[test]
    fn suite_names_and_placeholders_are_found() {
        assert_eq!(lines("fn a() {}\nif name == \"Test262Error\" {\ntodo!()\n").iter().map(|l| l.0).collect::<Vec<_>>(), [2, 3]);
        assert!(lines("//! Port of V8 src/objects/map.cc\n").is_empty());
    }
}
