//! Which V8 files are ported. Derived from the header of every engine file, so nothing is kept twice:
//! `//! Port of V8 src/a/b.cc` or `//! Partial port of V8 src/a/b.cc: what is missing`.

use std::collections::BTreeMap;
use std::path::Path;

use crate::layout::{Layout, covers, read, rows};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Ported,
    Partial(String),
    NotNeeded(String),
    Open,
}

pub struct Ledger {
    pub files: BTreeMap<String, State>,
    pub problems: Vec<String>,
}

impl Ledger {
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let tree = layout.source("v8");
        let mut files = BTreeMap::new();
        let mut paths = Vec::new();
        walk(&tree, "src", &mut paths)?;
        let excluded = rows::<2>(&layout.table("not-needed.tsv"))?;
        let mut problems = Vec::new();
        for [selector, _] in &excluded {
            if !paths.iter().any(|path| covers(selector, path)) {
                problems.push(format!("not-needed.tsv: {selector} selects no V8 file"));
            }
        }
        for path in paths {
            let reason = excluded.iter().find(|[selector, _]| covers(selector, &path));
            let state = reason.map_or(State::Open, |[_, reason]| State::NotNeeded(reason.clone()));
            files.insert(path, state);
        }
        let mut sources = Vec::new();
        walk(&layout.root, "crates", &mut sources)?;
        for source in sources.iter().filter(|path| path.ends_with(".rs")) {
            for (path, state) in ports(&read(&layout.root.join(source))?) {
                match files.get_mut(&path) {
                    None => problems.push(format!("{source}: V8 has no {path}")),
                    Some(current @ (State::Open | State::NotNeeded(_))) => *current = state,
                    Some(current) if *current != state => problems.push(format!("{source}: {path} is also claimed as {current:?}")),
                    Some(_) => {}
                }
            }
        }
        Ok(Self { files, problems })
    }
}

fn ports(text: &str) -> Vec<(String, State)> {
    let header = text.lines().take_while(|line| line.starts_with("//")).filter_map(|line| line.strip_prefix("//! "));
    header
        .filter_map(|line| {
            if let Some(path) = line.strip_prefix("Port of V8 ") {
                return Some((path.trim().to_owned(), State::Ported));
            }
            let (path, missing) = line.strip_prefix("Partial port of V8 ")?.split_once(':')?;
            Some((path.trim().to_owned(), State::Partial(missing.trim().to_owned())))
        })
        .collect()
}

fn walk(root: &Path, inside: &str, found: &mut Vec<String>) -> Result<(), String> {
    let directory = root.join(inside);
    let describe = |error| format!("{}: {error}", directory.display());
    for entry in std::fs::read_dir(&directory).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        let path = format!("{inside}/{}", entry.file_name().to_string_lossy());
        if entry.file_type().map_err(describe)?.is_dir() {
            walk(root, &path, found)?;
        } else if [".cc", ".h", ".tq", ".rs", ".S"].iter().any(|end| path.ends_with(end)) {
            found.push(path);
        }
    }
    found.sort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_header_of_a_file_claims_ports() {
        let text = "//! Port of V8 src/a.cc\n//! Partial port of V8 src/b.h: no simd\n\nfn a() {}\n//! Port of V8 src/c.cc\n";
        let expected = [("src/a.cc".to_owned(), State::Ported), ("src/b.h".to_owned(), State::Partial("no simd".to_owned()))];
        assert_eq!(ports(text), expected);
    }
}
