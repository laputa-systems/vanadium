//! The admitted test262 cases: what the pinned suite holds, minus what the engine need not pass.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use crate::layout::{self, Layout, covers, git, read, rows};
use crate::status_file::{self, Expectation};

/// The first component of every test262 path. Another suite gets a name of its own.
const TEST262: &str = "test262/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    Sloppy,
    Strict,
    Module,
    Raw,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Sloppy, Self::Strict, Self::Module, Self::Raw];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sloppy => "sloppy",
            Self::Strict => "strict",
            Self::Module => "module",
            Self::Raw => "raw",
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        Self::ALL.into_iter().find(|mode| mode.name() == text).ok_or_else(|| format!("unknown mode {text:?}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Parse,
    Resolution,
    Runtime,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Parse => "parse",
            Self::Resolution => "resolution",
            Self::Runtime => "runtime",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Parse, Self::Resolution, Self::Runtime].into_iter().find(|phase| phase.name() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Negative {
    pub phase: Phase,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    /// Starts with the name of the suite: `test262/built-ins/Map/length.js`.
    pub path: String,
    pub modes: Vec<Mode>,
    pub asynchronous: bool,
    pub cannot_block: bool,
    /// The test names other files relative to itself, so it must run from its own place.
    pub in_place: bool,
    pub negative: Option<Negative>,
    pub includes: Vec<String>,
}

impl Test {
    pub fn cases(&self) -> impl Iterator<Item = (&Self, Mode)> {
        self.modes.iter().map(move |mode| (self, *mode))
    }

    /// The path below the `test` directory of the test262 checkout.
    pub fn file(&self) -> &str {
        self.path.strip_prefix(TEST262).unwrap_or(&self.path)
    }
}

/// `suite/path#mode`, the identity that scores are kept by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CaseId(pub String);

impl CaseId {
    pub fn new(test: &Test, mode: Mode) -> Self {
        Self(format!("{}#{}", test.path, mode.name()))
    }

    pub fn path(&self) -> &str {
        self.0.rsplit_once('#').map_or(&self.0, |(path, _)| path)
    }
}

impl fmt::Display for CaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    V8Fails,
    V8Skips,
    V8Flaky,
    Unshipped,
    Threads,
    IntlLater,
}

impl Reason {
    const ALL: [Self; 6] =
        [Self::V8Fails, Self::V8Skips, Self::V8Flaky, Self::Unshipped, Self::Threads, Self::IntlLater];

    fn name(self) -> &'static str {
        match self {
            Self::V8Fails => "v8-fails",
            Self::V8Skips => "v8-skips",
            Self::V8Flaky => "v8-flaky",
            Self::Unshipped => "unshipped",
            Self::Threads => "threads",
            Self::IntlLater => "intl-later",
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        Self::ALL.into_iter().find(|reason| reason.name() == text).ok_or_else(|| format!("unknown reason {text:?}"))
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug)]
pub struct Batch<R> {
    pub tests: Vec<Test>,
    pub deferred: Vec<(String, R)>,
}

pub fn selected_paths(
    name: &str, paths: impl Iterator<Item = String>, selectors: &[String],
) -> Result<Vec<String>, String> {
    let mut matched = vec![false; selectors.len()];
    let mut selected = Vec::new();
    for path in paths {
        if shell_interrupt::interrupted() {
            return Err(format!("interrupted during {name} inventory"));
        }
        let mut keep = selectors.is_empty();
        for (selector, seen) in selectors.iter().zip(&mut matched) {
            if covers(selector, &path) {
                *seen = true;
                keep = true;
            }
        }
        if keep { selected.push(path); }
    }
    if let Some(index) = matched.iter().position(|seen| !seen) {
        return Err(format!("no {name} file matches {}", selectors[index]));
    }
    Ok(selected)
}

fn test_paths(root: &Path, directory: &str) -> Result<Vec<String>, String> {
    let mut paths = layout::files(root, directory)?;
    paths.retain(|path| path.ends_with(".js") && !path.contains("_FIXTURE"));
    Ok(paths)
}

pub fn intl(layout: &Layout, selectors: &[String]) -> Result<Batch<Reason>, String> {
    let root = layout.source("test262").join("test");
    let mut rules = Rules::load(layout)?;
    let paths = test_paths(&root, "intl402")?;
    let summary = Suite::load(layout)?.summary;
    let expected = format!("excluded {}\t{}", Reason::IntlLater, paths.len());
    if !summary.lines().any(|line| line == expected) {
        return Err("the Intl file count differs from the recorded exclusion".into());
    }
    let index = rules.paths.iter().position(|(path, reason)| path == "test262/intl402" && *reason == Reason::IntlLater)
        .ok_or("missing test262/intl402 exclusion")?;
    rules.paths.remove(index);
    let paths = paths.into_iter().map(|path| format!("{TEST262}{path}"));
    let mut batch = Batch { tests: Vec::new(), deferred: Vec::new() };
    for path in selected_paths("intl", paths, selectors)? {
        if shell_interrupt::interrupted() {
            return Err("interrupted while reading Intl tests".into());
        }
        let (test, _, exclusion) = rules.classify(&root, &path)?;
        match exclusion {
            Some(reason) => batch.deferred.push((test.path, reason)),
            None => batch.tests.push(test),
        }
    }
    Ok(batch)
}

pub struct Suite {
    pub tests: Vec<Test>,
    pub summary: String,
}

impl Suite {
    /// Reads the cached case list, or builds it. The digest in `suite.tsv` covers the list, so a
    /// changed cache, rule or pin is refused either way.
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let suite = Self::build_or_cached(layout)?;
        let recorded = read(&layout.table("suite.tsv"))?;
        if recorded != suite.summary {
            return Err("the admitted cases differ from conformance/suite.tsv; a new epoch needs climb baseline".into());
        }
        Ok(suite)
    }

    fn build_or_cached(layout: &Layout) -> Result<Self, String> {
        let mut key = read(&layout.root.join("sources.tsv"))?;
        for table in ["exclude-features.tsv", "exclude-paths.tsv"] {
            key += &read(&layout.table(table))?;
        }
        key += &hash_text(layout, include_str!("suite.rs"))?;
        key += &hash_text(layout, include_str!("status_file.rs"))?;
        let cache = layout.shared.join("cache").join(format!("cases-{}.txt", hash_text(layout, &key)?));
        if let Ok(text) = std::fs::read_to_string(&cache)
            && let Some((summary, list)) = text.split_once("\n\n")
        {
            let summary = format!("{summary}\n");
            if summary.contains(&format!("digest\t{}\n", hash_text(layout, list)?)) {
                let tests = list.lines().map(decode).collect::<Result<_, _>>()?;
                return Ok(Self { tests, summary });
            }
        }
        let suite = Self::build(layout)?;
        let list: String = suite.tests.iter().map(encode).collect();
        layout::write(&cache, &format!("{}\n{list}", suite.summary))?;
        Ok(suite)
    }

    pub fn build(layout: &Layout) -> Result<Self, String> {
        let root = layout.source("test262").join("test");
        let paths = test_paths(&root, "")?;
        let rules = Rules::load(layout)?;
        let mut tests = Vec::new();
        let mut excluded: BTreeMap<Reason, usize> = BTreeMap::new();
        let mut idle: BTreeSet<&str> = rules.features.iter().chain(&rules.paths).map(|(key, _)| key.as_str()).collect();
        let mut unused: BTreeSet<usize> = (0..rules.status.len()).collect();
        for path in paths {
            unused.retain(|index| !rules.status[*index].names(path.trim_end_matches(".js")));
            let (test, features, exclusion) = rules.classify(&root, &format!("{TEST262}{path}"))?;
            idle.retain(|key| !covers(key, &test.path) && !features.iter().any(|feature| feature == key));
            match exclusion {
                Some(reason) => *excluded.entry(reason).or_default() += 1,
                None => tests.push(test),
            }
        }
        if !idle.is_empty() {
            let idle: Vec<&str> = idle.into_iter().collect();
            return Err(format!("these exclusions match no test: {}", idle.join(", ")));
        }
        let list: String = tests.iter().map(encode).collect();
        let cases: usize = tests.iter().map(|test| test.modes.len()).sum();
        let mut summary = format!("tests\t{}\ncases\t{cases}\n", tests.len());
        for (reason, count) in excluded {
            summary += &format!("excluded {}\t{count}\n", reason.name());
        }
        for index in unused {
            summary += &format!("V8 status entry without a test\t{}\n", rules.status[index].name);
        }
        summary += &format!("digest\t{}\n", hash_text(layout, &list)?);
        Ok(Self { tests, summary })
    }

    pub fn cases(&self) -> impl Iterator<Item = (&Test, Mode)> {
        self.tests.iter().flat_map(Test::cases)
    }

    pub fn ids(&self) -> BTreeSet<CaseId> {
        self.cases().map(|(test, mode)| CaseId::new(test, mode)).collect()
    }
}

struct Rules {
    status: Vec<status_file::Entry>,
    features: Vec<(String, Reason)>,
    paths: Vec<(String, Reason)>,
}

impl Rules {
    fn load(layout: &Layout) -> Result<Self, String> {
        let table = |name: &str| -> Result<Vec<(String, Reason)>, String> {
            let rows = rows::<3>(&layout.table(name))?;
            rows.into_iter().map(|[key, reason, _]| Ok((key, Reason::parse(&reason)?))).collect()
        };
        let status = read(&layout.source("v8").join("test/test262/test262.status"))?;
        Ok(Self {
            status: status_file::parse(&status)?,
            features: table("exclude-features.tsv")?,
            paths: table("exclude-paths.tsv")?,
        })
    }

    fn classify(&self, root: &Path, path: &str) -> Result<(Test, Vec<String>, Option<Reason>), String> {
        let file = path.strip_prefix(TEST262).ok_or("expected a test262 path")?;
        let bytes = std::fs::read(root.join(file)).map_err(|error| format!("{file}: {error}"))?;
        let source = String::from_utf8_lossy(&bytes);
        let (test, features) = parse_test(path, &source).map_err(|error| format!("{file}: {error}"))?;
        let reason = self.reason(&test, &features, &source);
        Ok((test, features, reason))
    }

    fn reason(&self, test: &Test, features: &[String], source: &str) -> Option<Reason> {
        let by_path = self.paths.iter().find(|(selector, _)| covers(selector, &test.path));
        let by_feature = self.features.iter().find(|(feature, _)| features.contains(feature));
        if let Some((_, reason)) = by_path.or(by_feature) {
            return Some(*reason);
        }
        if source.contains("$262.agent") {
            return Some(Reason::Threads);
        }
        let name = test.file().trim_end_matches(".js");
        let listed = self.status.iter().filter(|entry| entry.names(name));
        listed.map(|entry| entry.expectation).max().map(|expectation| match expectation {
            Expectation::Fails => Reason::V8Fails,
            Expectation::Skipped => Reason::V8Skips,
            Expectation::Flaky => Reason::V8Flaky,
        })
    }
}

pub(crate) fn hash_text(layout: &Layout, text: &str) -> Result<String, String> {
    let path = layout::stage(&layout.scratch().join("hash"), text)?;
    let digest = path.to_str().ok_or_else(|| "scratch path is not UTF-8".to_owned())
        .and_then(|argument| git(&layout.root, &["hash-object", "--no-filters", argument]));
    std::fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    digest
}

fn parse_test(path: &str, source: &str) -> Result<(Test, Vec<String>), String> {
    let block = source
        .split_once("/*---")
        .and_then(|(_, rest)| rest.split_once("---*/"))
        .map(|(block, _)| block.replace("\r\n", "\n").replace('\r', "\n"))
        .ok_or("no metadata")?;
    let (mut raw, mut module, mut only, mut never) = (false, false, false, false);
    let (mut asynchronous, mut cannot_block) = (false, false);
    for flag in list(&block, "flags")? {
        match flag.as_str() {
            "raw" => raw = true,
            "module" => module = true,
            "onlyStrict" => only = true,
            "noStrict" => never = true,
            "async" => asynchronous = true,
            "CanBlockIsFalse" => cannot_block = true,
            "CanBlockIsTrue" | "generated" | "non-deterministic" | "explicit-resource-management" => {}
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let modes = match (module, raw, only, never) {
        (true, ..) => vec![Mode::Module],
        (_, true, ..) => vec![Mode::Raw],
        (.., true, false) => vec![Mode::Strict],
        (.., false, true) => vec![Mode::Sloppy],
        (.., false, false) => vec![Mode::Sloppy, Mode::Strict],
        (.., true, true) => return Err("both onlyStrict and noStrict".into()),
    };
    let includes = if raw { Vec::new() } else { list(&block, "includes")? };
    let test = Test {
        path: path.to_owned(),
        modes,
        asynchronous,
        cannot_block,
        in_place: module || ["import(", "import (", "import."].iter().any(|text| source.contains(text)),
        negative: negative(&block)?,
        includes,
    };
    Ok((test, list(&block, "features")?))
}

/// The items of a top-level YAML list, written inline or one per line.
fn list(block: &str, key: &str) -> Result<Vec<String>, String> {
    let mut lines = block.lines();
    let Some(first) = lines.by_ref().find_map(|line| line.strip_prefix(key)?.strip_prefix(':')) else {
        return Ok(Vec::new());
    };
    let clean = |item: &str| {
        let item = item.split_once(" #").map_or(item, |(item, _)| item);
        item.trim().trim_matches(['"', '\'']).to_owned()
    };
    let first = first.trim();
    let items: Vec<String> = if let Some(opened) = first.strip_prefix('[') {
        let mut text = opened.to_owned();
        while !text.contains(']') {
            text.push(' ');
            text += lines.next().ok_or_else(|| format!("{key} has no closing bracket"))?;
        }
        text.split(']').next().unwrap_or_default().split(',').map(clean).collect()
    } else if first.is_empty() || first.starts_with('#') {
        let items = lines.map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        items.map_while(|line| line.strip_prefix('-')).map(clean).collect()
    } else {
        return Err(format!("{key} is not a list: {first}"));
    };
    Ok(items.into_iter().filter(|item| !item.is_empty()).collect())
}

fn negative(block: &str) -> Result<Option<Negative>, String> {
    let mut lines = block.lines();
    if !lines.by_ref().any(|line| line.starts_with("negative:")) {
        return Ok(None);
    }
    let (mut phase, mut error) = (None, None);
    for line in lines.take_while(|line| line.starts_with(' ')) {
        match line.trim().split_once(':') {
            Some(("phase", value)) => phase = Phase::parse(value.trim()),
            Some(("type", value)) => error = Some(value.trim().to_owned()),
            _ => return Err(format!("unreadable negative entry {line:?}")),
        }
    }
    match (phase, error) {
        (Some(phase), Some(error)) => Ok(Some(Negative { phase, error })),
        _ => Err("negative needs a known phase and a type".into()),
    }
}

fn encode(test: &Test) -> String {
    let modes: Vec<&str> = test.modes.iter().map(|mode| mode.name()).collect();
    let mut traits = Vec::new();
    for (set, name) in [(test.asynchronous, "async"), (test.cannot_block, "cannot-block"), (test.in_place, "in-place")] {
        if set {
            traits.push(name);
        }
    }
    let negative = test.negative.as_ref().map(|n| format!("{}:{}", n.phase.name(), n.error)).unwrap_or_default();
    format!("{}\t{}\t{}\t{negative}\t{}\n", test.path, modes.join(","), traits.join(","), test.includes.join(","))
}

fn decode(line: &str) -> Result<Test, String> {
    let cells: Vec<&str> = line.split('\t').collect();
    let [path, modes, traits, negative, includes] = cells[..] else {
        return Err(format!("unreadable case {line:?}"));
    };
    let split = |text: &str| text.split(',').filter(|item| !item.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let traits = split(traits);
    let has = |name: &str| traits.iter().any(|item| item == name);
    let negative = match negative.split_once(':') {
        Some((phase, error)) => {
            let phase = Phase::parse(phase).ok_or_else(|| format!("unknown phase {phase:?}"))?;
            Some(Negative { phase, error: error.to_owned() })
        }
        None => None,
    };
    Ok(Test {
        path: path.to_owned(),
        modes: split(modes).iter().map(|mode| Mode::parse(mode)).collect::<Result<_, _>>()?,
        asynchronous: has("async"),
        cannot_block: has("cannot-block"),
        in_place: has("in-place"),
        negative,
        includes: split(includes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> (Test, Vec<String>) {
        parse_test("a/b.js", source).unwrap()
    }

    #[test]
    fn metadata_decides_the_modes() {
        assert_eq!(parsed("/*---\n---*/").0.modes, [Mode::Sloppy, Mode::Strict]);
        assert_eq!(parsed("/*---\nflags: [onlyStrict]\n---*/").0.modes, [Mode::Strict]);
        assert_eq!(parsed("/*---\nflags: [module, async]\n---*/").0.modes, [Mode::Module]);
        assert_eq!(parsed("/*---\nflags:\n  - raw\n---*/").0.modes, [Mode::Raw]);
    }

    #[test]
    fn both_list_forms_and_line_endings_are_read() {
        let (test, features) = parsed("/*---\r\nincludes: [a.js,\r\n  b.js]\r\nfeatures:\r\n  - X\r\n  - Y\r\nflags: []\r\n---*/");
        assert_eq!(test.includes, ["a.js", "b.js"]);
        assert_eq!(features, ["X", "Y"]);
    }

    #[test]
    fn an_unknown_flag_or_phase_is_refused() {
        assert!(parse_test("a.js", "/*---\nflags: [sometimes]\n---*/").is_err());
        assert!(parse_test("a.js", "/*---\nnegative:\n  phase: early\n  type: SyntaxError\n---*/").is_err());
        assert!(parse_test("a.js", "var a;").is_err());
    }

    #[test]
    fn a_case_survives_the_cache() {
        let (test, _) = parsed("/*---\nnegative:\n  phase: parse\n  type: SyntaxError\nincludes: [x.js]\nflags: [async]\n---*/\nimport('./y.js')");
        assert!(test.in_place);
        assert_eq!(decode(encode(&test).trim_end()).unwrap(), test);
    }
}
