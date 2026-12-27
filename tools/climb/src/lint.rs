//! Rules for engine code that the compiler cannot check.

use std::collections::BTreeSet;
use std::path::Path;

use crate::layout::{Layout, covers, git, read, rows};

/// Text that lets an engine recognise the suite or the harness instead of implementing the language.
const SUITE_WORDS: [&str; 8] = [
    "test262", "mjsunit", "asynctestcomplete", "asynctestfailure", "doneprinthandle", "sta.js", "assert.js", "case.js",
];

/// The engine reaches files, the network, processes, threads, the clock and the environment only
/// through its embedder.
/// This stands in for a capability system, so it covers every crate but the shells in `EMBEDDERS`.
const SYSTEM_MODULES: [&str; 7] = ["fs", "net", "process", "env", "os", "thread", "time"];

const EMBEDDERS: [&str; 2] = ["crates/vsh/", "crates/wsh/"];

const PLACEHOLDERS: [&str; 2] = ["todo!(", "unimplemented!("];

/// The only crate with unsafe code.
const HEAP: &str = "js-heap";

/// The collector does not search these, so crates that handle its references use the heap's own.
const CONTAINERS: [&str; 13] = [
    "Vec", "vec", "to_vec", "VecDeque", "Box", "Rc", "Arc", "HashMap", "HashSet", "BTreeMap", "BTreeSet", "BinaryHeap",
    "thread_local",
];

pub fn problems(layout: &Layout) -> Result<Vec<String>, String> {
    let listed = git(&layout.root, &["ls-files", "--cached", "--others", "--exclude-standard", "--", "crates"])?;
    let table = rows::<3>(&layout.root.join("crates.tsv"))?;
    let above = above_heap(&table);
    let mut problems = Vec::new();
    for path in listed.lines() {
        let file = layout.root.join(path);
        if !file.exists() {
            continue;
        }
        let name = path.split('/').nth(1).unwrap_or_default();
        let row = table.iter().find(|[row, ..]| covers(row, name));
        if Path::new(path).file_name().is_some_and(|name| name == "build.rs") {
            problems.push(format!("{path}: engine crates have no build scripts"));
        }
        if path.ends_with("Cargo.toml") {
            let text = read(&file)?;
            if !text.contains("[lints]\nworkspace = true\n") {
                problems.push(format!("{path}: the crate must take the workspace's lints"));
            }
            match row {
                Some([_, allowed, _]) => {
                    let found = dependencies(&text, allowed).into_iter();
                    problems.extend(found.map(|(line, what)| format!("{path}:{line}: {what}")));
                }
                None => problems.push(format!("{path}: crates.tsv has no crate {name}")),
            }
        }
        if path.ends_with(".rs") {
            let text = read(&file)?;
            let mut found = lines(&text);
            if name != "wsh" {
                let words = ["testharness", "testharnessreport", "__wptresult"];
                found.extend(uses(&text.to_ascii_lowercase(), &words, "names the web test harness"));
            }
            if !EMBEDDERS.iter().any(|embedder| path.starts_with(embedder)) {
                found.extend(system_access(&text));
                if row.is_some_and(|[row, ..]| above.contains(row.as_str())) {
                    found.extend(uses(&text, &CONTAINERS, "hides values from the collector; use Buf, List or Slots"));
                }
            }
            if name != HEAP {
                found.extend(uses(&text, &["unsafe"], "belongs in js-heap"));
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

/// Dependencies of a manifest that its row in crates.tsv does not allow.
fn dependencies(manifest: &str, allowed: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut inside = false;
    for (index, line) in manifest.lines().map(str::trim).enumerate() {
        if let Some(section) = line.strip_prefix('[') {
            let section = section.split(']').next().unwrap_or_default().trim();
            inside = section.ends_with("dependencies");
            if section.contains("dependencies.") {
                found.push((index + 1, "write a dependency as one line below [dependencies]".to_owned()));
            }
        } else if inside && !line.is_empty() && !line.starts_with('#') {
            let name = line.split(['.', '=', ' ']).next().unwrap_or_default().trim_matches('"');
            if line.replace(' ', "").contains("package=") {
                found.push((index + 1, format!("{name}: a renamed dependency hides what it is")));
            } else if !allowed.split(' ').any(|selector| covers(selector, name)) {
                found.push((index + 1, format!("crates.tsv does not allow a dependency on {name}")));
            }
        }
    }
    found
}

/// The rows of crates.tsv that may depend on the heap, directly or not.
fn above_heap(table: &[[String; 3]]) -> BTreeSet<&str> {
    let mut found: BTreeSet<&str> = BTreeSet::new();
    loop {
        let before = found.len();
        for [name, allowed, _] in table {
            let reaches = |selector: &str| covers(selector, HEAP) || found.iter().any(|other| covers(selector, other));
            if name != HEAP && allowed.split(' ').any(reaches) {
                found.insert(name.as_str());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// Lines that contain one of these words, except comment lines. Strings and trailing comments count,
/// because telling them from code needs a parser.
fn uses(text: &str, words: &[&str], problem: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let mut present = line.split(|c: char| !c.is_alphanumeric() && c != '_');
        if let Some(word) = present.find(|word| words.contains(word)) {
            found.push((index + 1, format!("{word} {problem}")));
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
    use super::{CONTAINERS, above_heap, dependencies, lines, system_access, uses};

    #[test]
    fn system_modules_are_found_in_every_import_form() {
        let hits = |text: &str| system_access(text).iter().map(|hit| hit.0).collect::<Vec<_>>();
        assert_eq!(hits("use std::fs;\nlet a = std::env::var(\"A\");\n"), [1, 2]);
        assert_eq!(hits("use std::{\n    fmt,\n    net::TcpStream,\n};\n"), [1]);
        assert_eq!(hits("use std::{self as s};\nuse std as t;\nuse std::*;\n"), [2, 1, 3]);
        assert!(hits("use std::fmt;\nuse std::collections::{BTreeMap, HashMap};\nlet os = 1;\n").is_empty());
    }

    #[test]
    fn dependencies_follow_the_table() {
        let found = |text: &str| dependencies(text, "js-numbers web-*").iter().map(|hit| hit.0).collect::<Vec<_>>();
        assert!(found("[package]\nname = \"a\"\n[dependencies]\njs-numbers.workspace = true\nweb-dom = \"1\"\n").is_empty());
        assert_eq!(found("[dependencies] # ours\nlibc = \"0.2\"\n\n[dev-dependencies]\n\"rand\" = \"1\"\n"), [2, 5]);
        assert_eq!(found("[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n[dependencies.libc]\nversion = \"0.2\"\n"), [2, 3]);
        assert_eq!(found("[dependencies]\njs-numbers = { package = \"libc\", version = \"0.2\" }\n"), [2]);
        assert_eq!(dependencies("[dependencies]\na = \"1\"\n", "-").len(), 1);
    }

    #[test]
    fn words_are_found_outside_comment_lines() {
        let found = |text: &str| uses(text, &CONTAINERS, "").iter().map(|hit| hit.0).collect::<Vec<_>>();
        assert_eq!(found("let a = b.collect::<Vec<_>>();\nlet c = vec![1];\nlet d: Box<dyn Fn()> = e;\n"), [1, 2, 3]);
        assert!(found("// a Vec\nlet boxed: MyVec<Value> = vector;\n").is_empty());
        assert_eq!(found("let a = \"https://b\"; let c = Vec::new();\n"), [1]);
        assert!(uses("#![forbid(unsafe_code)]\n", &["unsafe"], "").is_empty());
    }

    #[test]
    fn crates_above_the_heap_are_found_through_others() {
        let row = |name: &str, allowed: &str| [name.to_owned(), allowed.to_owned(), String::new()];
        let table = [row("web-dom", "js-engine"), row("js-engine", "js-*"), row("js-heap", "-"), row("js-numbers", "-"), row("page", "web-*")];
        assert_eq!(Vec::from_iter(above_heap(&table)), ["js-engine", "page", "web-dom"]);
    }

    #[test]
    fn suite_names_and_placeholders_are_found() {
        assert_eq!(lines("fn a() {}\nif name == \"Test262Error\" {\ntodo!()\n").iter().map(|l| l.0).collect::<Vec<_>>(), [2, 3]);
        assert!(lines("//! Port of V8 src/objects/map.cc\n").is_empty());
    }
}
