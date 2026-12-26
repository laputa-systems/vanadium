//! Grades named results from local WPT documents against the verified Hydrogen export.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::Options;
use crate::layout::{Layout, covers, read, rows};
use crate::runner::{End, Place, nonce, parallel};
use crate::suite::hash_text;
use crate::units::Units;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Basis { Hydrogen, Standard, Observe }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Pass, Fail, Timeout, NotRun, PreconditionFailed }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Counts {
    documents: usize,
    hydrogen: usize,
    standard: usize,
    observe: usize,
}

impl Counts {
    fn record(&mut self, basis: Basis) {
        match basis {
            Basis::Hydrogen => self.hydrogen += 1,
            Basis::Standard => self.standard += 1,
            Basis::Observe => self.observe += 1,
        }
    }

    fn required(&self) -> usize { self.hydrogen + self.standard }
}

pub struct Area {
    pub path: String,
    pub unit: String,
    counts: Counts,
}

impl Area {
    pub fn required(&self) -> usize { self.counts.required() }
}

fn hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_name(text: &str) -> bool {
    !text.is_empty() && text.len().is_multiple_of(4) && hex(text)
}

fn relative(path: &str) -> bool {
    !path.chars().any(char::is_control) && !path.contains(['%', '\\', ':', '?', '#', '*'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

pub fn areas(layout: &Layout, units: &Units) -> Result<Vec<Area>, String> {
    let mut areas: Vec<Area> = Vec::new();
    for [path, unit, documents, hydrogen, standard, observe] in rows(&layout.table("web.tsv"))? {
        units.get(&unit)?;
        let invalid = || format!("invalid or overlapping WPT area in web.tsv: {path}");
        if !relative(&path) || !unit.starts_with("web-")
            || areas.iter().any(|a| covers(&a.path, &path) || covers(&path, &a.path)) {
            return Err(invalid());
        }
        let count = |s: String| s.parse::<u32>().map(|n| n as usize).map_err(|_| invalid());
        let counts = Counts {
            documents: count(documents)?, hydrogen: count(hydrogen)?,
            standard: count(standard)?, observe: count(observe)?,
        };
        if counts.documents == 0 || counts.required() == 0 {
            return Err(invalid());
        }
        areas.push(Area { path, unit, counts });
    }
    if areas.is_empty() && units.all.keys().any(|name| name.starts_with("web-")) {
        return Err("web.tsv has no WPT areas".into());
    }
    Ok(areas)
}

type Cases<'a> = BTreeMap<&'a str, Basis>;
type Documents<'a> = BTreeMap<&'a str, Cases<'a>>;

fn documents<'a>(text: &'a str, root: &Path, revision: &str, areas: &[Area]) -> Result<Documents<'a>, String> {
    let mut lines = text.split_terminator('\n');
    let mut header = lines.next().unwrap_or_default().split('\t');
    let digest = |value: &str| value.len() == 64 && hex(value);
    if header.next() != Some("wpt-v1") || header.next() != Some(revision)
        || !header.next().is_some_and(digest) || !header.next().is_some_and(digest) || header.next().is_some() {
        return Err("missing or incompatible WPT header or revision".into());
    }
    let mut docs = Documents::new();
    for (index, line) in lines.enumerate() {
        let mut fields = line.split('\t');
        let invalid = || format!("invalid WPT target at row {}", index + 2);
        let path = fields.next().ok_or_else(invalid)?;
        let basis = match fields.next() {
            Some("hydrogen") => Basis::Hydrogen,
            Some("standard") => Basis::Standard,
            Some("observe") => Basis::Observe,
            _ => return Err(invalid()),
        };
        let name = fields.next().ok_or_else(invalid)?;
        if !valid_name(name) || fields.next().is_some() || docs.entry(path).or_default().insert(name, basis).is_some() {
            return Err(invalid());
        }
    }
    let mut actual = vec![Counts::default(); areas.len()];
    for (path, cases) in &docs {
        let Some(index) = areas.iter().position(|area| covers(&area.path, path)) else {
            return Err(format!("{path} belongs to no WPT area"));
        };
        if !relative(path) || !path.ends_with(".html") || !root.join(path).is_file() {
            return Err(format!("invalid or missing WPT document {path:?}"));
        }
        actual[index].documents += 1;
        for basis in cases.values() {
            actual[index].record(*basis);
        }
    }
    for (area, count) in areas.iter().zip(actual) {
        if count != area.counts {
            return Err(format!("{}: expected {:?}, found {count:?}", area.path, area.counts));
        }
    }
    Ok(docs)
}

fn target(layout: &Layout) -> Result<String, String> {
    let path = layout.shared.join("wpt.tsv");
    if !path.is_file() {
        return Err(format!("missing {}, see docs/page-shell.md", path.display()));
    }
    let text = read(&path)?;
    let expected = read(&layout.table("wpt.digest"))?;
    if expected.trim_end() != hash_text(layout, &text)? {
        return Err("WPT target differs from conformance/wpt.digest".into());
    }
    Ok(text)
}

fn revision(layout: &Layout) -> Result<String, String> {
    let mut pins = rows::<4>(&layout.root.join("sources.tsv"))?.into_iter().filter(|row| row[0] == "wpt");
    let pin = pins.next().ok_or("missing WPT pin in sources.tsv")?;
    if pins.next().is_some() || pin[2].len() != 40 || !hex(&pin[2]) {
        return Err("ambiguous or invalid WPT pin in sources.tsv".into());
    }
    Ok(pin[2].clone())
}

pub fn check(layout: &Layout, areas: &[Area]) -> Result<(), String> {
    if areas.is_empty() { return Ok(()); }
    let revision = revision(layout)?;
    let digest = read(&layout.table("wpt.digest"))?;
    if digest.trim_end().len() != 40 || !hex(digest.trim_end()) {
        return Err("invalid conformance/wpt.digest".into());
    }
    if layout.shared.join("wpt.tsv").try_exists().map_err(|error| error.to_string())? {
        documents(&target(layout)?, &layout.source("wpt"), &revision, areas)?;
    }
    Ok(())
}

type Report = BTreeMap<String, Status>;

fn report(output: &str) -> Result<Report, String> {
    let body = output.strip_suffix("done\t0\n").ok_or("incomplete or failed harness")?;
    if !body.ends_with('\n') {
        return Err("missing subtests or incomplete line".into());
    }
    let mut results = Report::new();
    for line in body.split_terminator('\n') {
        let mut fields = line.strip_prefix("case\t").ok_or("invalid report row")?.split('\t');
        let status = match fields.next() {
            Some("0") => Status::Pass,
            Some("1") => Status::Fail,
            Some("2") => Status::Timeout,
            Some("3") => Status::NotRun,
            Some("4") => Status::PreconditionFailed,
            _ => return Err("invalid testharness status".into()),
        };
        let name = fields.next().ok_or("missing subtest name")?;
        if !valid_name(name) || fields.next().is_some() || results.insert(name.to_owned(), status).is_some() {
            return Err("invalid or duplicate subtest name".into());
        }
    }
    Ok(results)
}

enum Page {
    Complete(Report),
    Unsupported(String),
    Failed(String),
}

struct Shell<'a> {
    engine: &'a Path,
    timeout: Duration,
}

impl Shell<'_> {
    fn page(&self, place: &Place, root: &Path, path: &str) -> Result<Page, String> {
        let mut directory = std::ffi::OsString::from("--root=");
        directory.push(root);
        let args = vec![directory, format!("--document={path}").into(), "--dump=tests".into()];
        let (end, out, err) = place.capture(self.engine, self.timeout, args)?;
        Ok(match end {
            End::Exit(status) if status.success() => match report(&out) {
                Ok(results) => Page::Complete(results),
                Err(reason) => Page::Failed(reason),
            },
            End::Exit(status) if status.code() == Some(3) && out.is_empty() => {
                match err.lines().last().and_then(|s| s.strip_prefix("wsh: unsupported ")) {
                    Some(name) if !name.is_empty() => Page::Unsupported(name.chars().take(160).collect()),
                    _ => Page::Failed("invalid unsupported report".into()),
                }
            }
            End::Exit(status) => Page::Failed(format!("{status}, stderr {:?}", err.chars().take(160).collect::<String>())),
            End::TimedOut => Page::Failed("timeout".into()),
            End::Flooded => Page::Failed("excessive output".into()),
        })
    }

    fn control(&self, layout: &Layout) -> Result<bool, String> {
        let place = Place::new(&layout.scratch())?;
        let root = place.directory.join("origin");
        let scripts = root.join("resources");
        let describe = |error| format!("WPT control: {error}");
        fs::create_dir_all(&scripts).map_err(describe)?;
        for script in ["testharness.js", "testharnessreport.js"] {
            fs::copy(layout.source("wpt").join("resources").join(script), scripts.join(script)).map_err(describe)?;
        }
        let (pass, fail) = (nonce(), nonce());
        let source = format!(r#"<!doctype html><meta charset="utf-8">
<script src="/resources/testharness.js"></script>
<script src="/resources/testharnessreport.js"></script>
<script>
test(function() {{ assert_equals(1 + 1, 2); }}, "{pass}");
test(function() {{ assert_equals(1 + 1, 3); }}, "{fail}");
</script>"#);
        fs::write(root.join("page.html"), source).map_err(describe)?;
        let encode = |name: &str| name.encode_utf16().map(|unit| format!("{unit:04x}")).collect::<String>();
        let expected = Report::from([(encode(&pass), Status::Pass), (encode(&fail), Status::Fail)]);
        Ok(matches!(self.page(&place, &root, "page.html")?, Page::Complete(actual) if actual == expected))
    }
}

#[derive(Default)]
struct Score {
    total: Counts,
    passed: Counts,
    unsupported: usize,
    failed: usize,
}

impl Score {
    fn record(&mut self, cases: &Cases<'_>, page: Page, trusted: bool) -> Option<String> {
        self.total.documents += 1;
        for &basis in cases.values() { self.total.record(basis); }
        let results = match page {
            Page::Unsupported(name) => {
                self.unsupported += 1;
                return Some(format!("unsupported: {name:?}"));
            }
            Page::Failed(reason) => {
                self.failed += 1;
                return Some(reason);
            }
            Page::Complete(values) if values.keys().map(String::as_str).eq(cases.keys().copied()) => values,
            Page::Complete(_) => {
                self.failed += 1;
                return Some("missing or unexpected subtest name".into());
            }
        };
        if !trusted {
            self.failed += 1;
            return Some("unproven result".into());
        }
        self.passed.documents += 1;
        let mut first = None;
        for ((name, basis), status) in cases.iter().zip(results.values()) {
            if *status == Status::Pass {
                self.passed.record(*basis);
            } else if *basis != Basis::Observe && first.is_none() {
                first = Some(format!("{status:?}, {basis:?} requirement, UTF-16 {name}"));
            }
        }
        first
    }

    fn print(&self, area: &str) {
        let (p, t) = (&self.passed, &self.total);
        println!(
            "{area}: {}/{} documents reported, {} unsupported, {} invalid or unproven; \
             hydrogen {}/{}, standard {}/{}, observed {}/{}",
            p.documents, t.documents, self.unsupported, self.failed, p.hydrogen, t.hydrogen,
            p.standard, t.standard, p.observe, t.observe,
        );
    }
}

pub fn grade(
    layout: &Layout, areas: &[Area], selectors: &[&str], engine: &Path, options: &Options,
) -> Result<bool, String> {
    let root = layout.source("wpt");
    let text = target(layout)?;
    let docs = documents(&text, &root, &revision(layout)?, areas)?;
    for &selector in selectors {
        if !docs.keys().any(|path| covers(selector, path)) {
            return Err(format!("no WPT document matches {selector:?}"));
        }
    }
    let selected: Vec<_> = docs.keys().copied()
        .filter(|path| selectors.is_empty() || selectors.iter().any(|s| covers(s, path))).collect();
    if selected.is_empty() { return Err("no WPT documents".into()); }
    if !engine.is_file() {
        return Err(format!("{} is missing; run make build", engine.display()));
    }
    let shell = Shell { engine, timeout: options.timeout };
    let trusted = shell.control(layout)?;
    if !trusted { println!("WPT control failed: no passes can be credited"); }
    let mut results = parallel(&layout.scratch(), options.jobs, &selected, |place, &path| {
        Ok((path, shell.page(place, &root, path)?))
    })?;
    results.sort_by_key(|entry| entry.0);
    let mut scores = BTreeMap::<&str, Score>::new();
    let mut shown = 0;
    for (path, page) in results {
        let area = areas.iter().find(|area| covers(&area.path, path)).ok_or("missing WPT area")?;
        let score = scores.entry(&area.path).or_default();
        if let Some(reason) = score.record(&docs[path], page, trusted) && shown < options.failures {
            println!("{path}: {reason}");
            shown += 1;
        }
    }
    let (mut passed, mut total) = (0, 0);
    for (path, score) in &scores {
        score.print(path);
        passed += score.passed.required();
        total += score.total.required();
    }
    println!("WPT: {passed}/{total} required subtests passed in {} documents", selected.len());
    Ok(trusted && passed == total && scores.values().all(|s| s.passed.documents == s.total.documents))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_require_complete_lines_unique_names_and_one_successful_completion() {
        let first = "case\t0\td800\n";
        for tail in [
            "", "done\t0", "done\t1\n", "done\t0\n\n", "done\t0\ndone\t0\n", "done\t0\ncase\t0\t0041\n",
            "case\t0\td800\ndone\t0\n", "case\t0\t\ndone\t0\n", "case\t5\t0041\ndone\t0\n",
            "case\t0\td81\ndone\t0\n", "case\t1\tD801\ndone\t0\n", "case\t0\t0041\tX\ndone\t0\n",
        ] {
            assert!(report(&format!("{first}{tail}")).is_err(), "{tail:?}");
        }
        assert!(report("done\t0\n").is_err());
        let values = report("case\t0\td800\ncase\t2\t000a\ncase\t3\t0009\ncase\t4\td83dde00\ndone\t0\n").unwrap();
        assert_eq!(values["d800"], Status::Pass);
        assert_eq!(values["000a"], Status::Timeout);
        assert_eq!(values["0009"], Status::NotRun);
        assert_eq!(values["d83dde00"], Status::PreconditionFailed);
    }

    #[test]
    fn missing_extra_or_substituted_names_invalidate_the_whole_page() {
        let cases = Cases::from([("0041", Basis::Hydrogen), ("d800", Basis::Observe)]);
        for names in [&["0041"][..], &["0041", "d800", "0042"], &["0041", "d801"]] {
            let values = names.iter().map(|&name| (name.to_owned(), Status::Pass)).collect();
            let mut score = Score::default();
            assert!(score.record(&cases, Page::Complete(values), true).is_some());
            assert_eq!(score.passed, Counts::default());
            assert_eq!(score.failed, 1);
        }
    }
}
