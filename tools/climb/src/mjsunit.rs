//! Inventory V8 scripts separately from the admitted test262 cases.

use std::path::Path;

use crate::layout::{covers, files, read};
use crate::suite::{Mode, Test};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Deferred {
    OtherDirectory,
    Status,
    Module,
    EngineFlags,
    CustomSetup,
    AsyncHost,
    SharedMemory,
    Shell,
}

impl std::fmt::Display for Deferred {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OtherDirectory => "other V8 directories",
            Self::Status => "V8 status entry",
            Self::Module => "module",
            Self::EngineFlags => "engine flags",
            Self::CustomSetup => "custom setup",
            Self::AsyncHost => "asynchronous host",
            Self::SharedMemory => "agents or shared memory",
            Self::Shell => "d8 host",
        })
    }
}

#[derive(Debug)]
pub struct Batch {
    pub tests: Vec<Test>,
    pub deferred: Vec<(String, Deferred)>,
}

pub fn select(v8: &Path, selectors: &[String]) -> Result<Batch, String> {
    let root = v8.join("test");
    let status = read(&root.join("mjsunit/mjsunit.status"))?;
    let listed = status_names(&status)?;
    let mut batch = Batch { tests: Vec::new(), deferred: Vec::new() };
    let mut matched = vec![false; selectors.len()];
    for path in files(&root, "mjsunit")? {
        if shell_interrupt::interrupted() {
            return Err("interrupted during V8 inventory".into());
        }
        if matches!(path.as_str(), "mjsunit/mjsunit.js" | "mjsunit/mjsunit_numfuzz.js") {
            continue;
        }
        if !path.ends_with(".js") && !path.ends_with(".mjs") {
            continue;
        }
        let mut selected = selectors.is_empty();
        for (selector, seen) in selectors.iter().zip(&mut matched) {
            if covers(selector, &path) {
                *seen = true;
                selected = true;
            }
        }
        if !selected {
            continue;
        }
        let name = path.strip_prefix("mjsunit/").ok_or("unknown V8 script root")?;
        let reason = if name.contains('/') && !name.starts_with("es6/") {
            Some(Deferred::OtherDirectory)
        } else if let Some(stem) = name.strip_suffix(".js") {
            if listed.iter().any(|pattern| covers(pattern, stem)) {
                Some(Deferred::Status)
            } else {
                requirements(&read(&root.join(&path))?)
            }
        } else {
            Some(Deferred::Module)
        };
        if let Some(reason) = reason {
            batch.deferred.push((path, reason));
        } else {
            batch.tests.push(Test {
                path,
                modes: vec![Mode::Sloppy],
                asynchronous: false,
                cannot_block: false,
                in_place: false,
                negative: None,
                includes: Vec::new(),
            });
        }
    }
    if let Some(index) = matched.iter().position(|seen| !seen) {
        return Err(format!("no mjsunit file matches {}", selectors[index]));
    }
    Ok(batch)
}

/// The no-trap Wasm and non-x64 snapshot variants skip entire directories or the entire suite.
/// Neither applies to ordinary x64 scripts. Hold other named entries pending a variant review.
fn status_names(text: &str) -> Result<Vec<&str>, String> {
    let mut names = Vec::new();
    let mut excluded_variant = false;
    for (index, line) in text.lines().enumerate() {
        let code = line.split('#').next().unwrap_or_default().trim();
        if code.starts_with('[') && code.ends_with('{') {
            excluded_variant = matches!(code,
                "['variant == no_wasm_traps', {" | "['variant == stress_snapshot and arch != x64', {"
            );
            continue;
        }
        if excluded_variant || !code.contains(':') {
            continue;
        }
        let name = code.split_once(':').and_then(|(key, _)| key.trim().strip_prefix('\'')?.strip_suffix('\''))
            .filter(|name| !name.is_empty() && !name.trim_end_matches('*').contains(['*', '\'']));
        names.push(name.ok_or_else(|| format!("unknown mjsunit.status entry at line {}", index + 1))?);
    }
    Ok(names)
}

fn requirements(text: &str) -> Option<Deferred> {
    for line in text.lines() {
        if let Some((_, directive)) = line.split_once("//") {
            let directive = directive.trim();
            if directive.starts_with("Flags:") {
                return Some(Deferred::EngineFlags);
            }
            if directive.starts_with("Files:") || directive.starts_with("Environment Variables:")
                || directive == "NO HARNESS"
            {
                return Some(Deferred::CustomSetup);
            }
        }
    }
    if text.contains("Promise") || text.contains("async") || text.contains("setTimeout") || text.contains("import(") {
        return Some(Deferred::AsyncHost);
    }
    if text.contains("SharedArrayBuffer") || text.contains("Atomics.") || text.contains("Worker(") {
        return Some(Deferred::SharedMemory);
    }
    if ["d8.", "Realm.", "readbuffer(", "readline(", "load(\"", "load('", "quit(", "gc("]
        .iter().any(|pattern| text.contains(pattern))
    {
        return Some(Deferred::Shell);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Deferred, requirements, status_names};

    #[test]
    fn named_flags_and_wildcards_are_held_without_applying_other_suites_skips() {
        let names = status_names("[ALWAYS, {\n 'first': [PASS], # note: slow\n}],\n['arch == arm', {\n 'es6/heavy*' : [SKIP],\n}]").unwrap();
        assert_eq!(names, ["first", "es6/heavy*"]);
        let named = status_names(
            "['variant == no_wasm_traps', {\n 'es6/*': [SKIP],\n}],\n\
             ['variant == stress_snapshot and arch != x64', {\n '*': [SKIP],\n}],\n\
             [ALWAYS, {\n 'es6/one': [SKIP],\n}]",
        ).unwrap();
        assert_eq!(named, ["es6/one"]);
        assert!(status_names("'new*form': [SKIP]").is_err());
        assert!(status_names("unquoted: [SKIP]").is_err());
    }

    #[test]
    fn d8_directives_and_pending_callbacks_are_not_synchronous_passes() {
        assert_eq!(requirements("assertEquals(1, 1)"), None);
        assert_eq!(requirements("function load(o) { return o.x } load(value)"), None);
        assert_eq!(requirements(r#"load("test/mjsunit/helper.js")"#), Some(Deferred::Shell));
        for code in ["// Flags: --expose-gc", "// Files: setup.js", "// NO HARNESS", "// Environment Variables: TZ=test",
            "assertPromiseResult(p)", "async function f() {}", "d8.file.execute('test.js')", "new SharedArrayBuffer(1)",
            "load('test/mjsunit/external.js')", "readline()"]
        {
            assert!(requirements(code).is_some(), "{code}");
        }
    }
}
