//! Grades testharness reports and reftests against the verified Hydrogen exports.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::Options;
use crate::layout::{Layout, covers, git, read, rows};
use crate::runner::{End, Place, nonce, parallel};
use crate::suite::hash_text;
use crate::units::Units;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Basis { Hydrogen, Standard, Observe }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Pass, Fail, Timeout, NotRun, PreconditionFailed }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Protocol { Testharness, Reftest }

impl Protocol {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "testharness" => Some(Self::Testharness),
            "reftest" => Some(Self::Reftest),
            _ => None,
        }
    }

    fn stem(self) -> &'static str {
        match self { Self::Testharness => "wpt", Self::Reftest => "wpt-ref" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation { Match, Mismatch }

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

#[derive(Debug)]
pub struct Area {
    pub path: String,
    pub unit: String,
    protocol: Protocol,
    counts: Counts,
    contracts: BTreeSet<String>,
}

impl Area {
    pub fn contracts(&self) -> usize { self.contracts.len() }

    pub fn required(&self) -> usize { self.counts.required() }

    pub fn kind(&self) -> &'static str {
        match self.protocol { Protocol::Testharness => "subtests", Protocol::Reftest => "reference pairs" }
    }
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
    for [path, unit, kind, documents, hydrogen, standard, observe] in rows(&layout.table("web.tsv"))? {
        units.get(&unit)?;
        let invalid = || format!("invalid or overlapping WPT area in web.tsv: {path}");
        let protocol = Protocol::parse(&kind).ok_or_else(invalid)?;
        let overlaps = |a: &Area| {
            if a.path == path { a.protocol == protocol || a.unit != unit }
            else { covers(&a.path, &path) || covers(&path, &a.path) }
        };
        if !relative(&path) || !unit.starts_with("web-") || areas.iter().any(overlaps) {
            return Err(invalid());
        }
        let count = |s: String| s.parse::<u32>().map(|n| n as usize).map_err(|_| invalid());
        let counts = Counts {
            documents: count(documents)?, hydrogen: count(hydrogen)?,
            standard: count(standard)?, observe: count(observe)?,
        };
        if counts.documents == 0 || counts.required() == 0 ||
            protocol == Protocol::Reftest && counts.documents != counts.required() + counts.observe {
            return Err(invalid());
        }
        areas.push(Area { path, unit, protocol, counts, contracts: BTreeSet::new() });
    }
    if areas.is_empty() && units.all.keys().any(|name| name.starts_with("web-")) {
        return Err("web.tsv has no WPT areas".into());
    }
    if !areas.is_empty() {
        let contracts = rows(&layout.table("web-contracts.tsv"))?;
        if contracts.is_empty() { return Err("web-contracts.tsv is empty".into()); }
        for [kind, path] in contracts {
            let invalid = || format!("invalid or duplicate web-contracts.tsv entry: {kind} {path}");
            let protocol = Protocol::parse(&kind).ok_or_else(invalid)?;
            let area = areas.iter_mut().find(|a| a.protocol == protocol && covers(&a.path, &path))
                .ok_or_else(invalid)?;
            if !relative(&path) || !path.ends_with(".html") || !area.contracts.insert(path.clone()) {
                return Err(invalid());
            }
        }
        for area in &areas {
            if units.landed.contains(&area.unit) && area.contracts.is_empty() {
                return Err(format!("landed area {} lacks a {:?} contract", area.path, area.protocol));
            }
        }
    }
    Ok(areas)
}

type Cases<'a> = BTreeMap<&'a str, Basis>;
enum Expected<'a> {
    Tests(Cases<'a>),
    Reference { basis: Basis, relation: Relation, path: &'a str },
}

impl Expected<'_> {
    fn applicable(&self) -> bool {
        match self {
            Self::Tests(cases) => cases.values().any(|&basis| basis != Basis::Observe),
            Self::Reference { basis, .. } => *basis != Basis::Observe,
        }
    }

    fn count(&self, total: &mut Counts) {
        total.documents += 1;
        match self {
            Self::Tests(cases) => cases.values().for_each(|&b| total.record(b)),
            Self::Reference { basis, .. } => total.record(*basis),
        }
    }
}

type Documents<'a> = BTreeMap<&'a str, Expected<'a>>;

fn documents<'a>(
    text: &'a str, protocol: Protocol, root: &Path, revision: &str, areas: &[Area],
) -> Result<Documents<'a>, String> {
    let mut lines = text.split_terminator('\n');
    let mut header = lines.next().unwrap_or_default().split('\t');
    let digest = |value: &str| value.len() == 64 && hex(value);
    let version = format!("{}-v1", protocol.stem());
    if header.next() != Some(version.as_str()) || header.next() != Some(revision)
        || !header.next().is_some_and(digest) || !header.next().is_some_and(digest) || header.next().is_some() {
        return Err("missing or incompatible WPT header or revision".into());
    }
    let exists = |path: &str| relative(path) && path.ends_with(".html") && root.join(path).is_file();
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
        match protocol {
            Protocol::Testharness => {
                let name = fields.next().ok_or_else(invalid)?;
                let entry = docs.entry(path).or_insert_with(|| Expected::Tests(Cases::new()));
                let Expected::Tests(cases) = entry else { return Err(invalid()) };
                if !valid_name(name) || cases.insert(name, basis).is_some() { return Err(invalid()); }
            }
            Protocol::Reftest => {
                let relation = match fields.next() {
                    Some("match") => Relation::Match,
                    Some("mismatch") => Relation::Mismatch,
                    _ => return Err(invalid()),
                };
                let reference = fields.next().ok_or_else(invalid)?;
                let item = Expected::Reference { basis, relation, path: reference };
                if reference == path || !exists(reference) || docs.insert(path, item).is_some() {
                    return Err(invalid());
                }
            }
        }
        if fields.next().is_some() { return Err(invalid()); }
    }
    let mut actual = vec![Counts::default(); areas.len()];
    for (path, expected) in &docs {
        let Some(index) = areas.iter().position(|area| area.protocol == protocol && covers(&area.path, path)) else {
            return Err(format!("{path} belongs to no {protocol:?} WPT area"));
        };
        if !exists(path) { return Err(format!("invalid or missing WPT document {path:?}")); }
        expected.count(&mut actual[index]);
    }
    for (area, count) in areas.iter().zip(actual) {
        if area.protocol != protocol { continue; }
        if count != area.counts {
            return Err(format!("{}: expected {:?}, found {count:?}", area.path, area.counts));
        }
        for path in &area.contracts {
            let mut cases = Counts::default();
            if let Some(expected) = docs.get(path.as_str()) { expected.count(&mut cases); }
            if cases.required() == 0 {
                return Err(format!("web-contracts.tsv: no required {protocol:?} cases in {path}"));
            }
        }
    }
    Ok(docs)
}

fn target(layout: &Layout, protocol: Protocol, required: bool) -> Result<Option<String>, String> {
    let stem = protocol.stem();
    let path = layout.shared.join(format!("{stem}.tsv"));
    let digest = format!("{stem}.digest");
    let expected = read(&layout.table(&digest))?;
    if expected.trim_end().len() != 40 || !hex(expected.trim_end()) {
        return Err(format!("invalid conformance/{digest}"));
    }
    if !path.try_exists().map_err(|error| error.to_string())? {
        if required { return Err(format!("missing {}, see docs/page-shell.md", path.display())); }
        return Ok(None);
    }
    let text = read(&path)?;
    if expected.trim_end() != hash_text(layout, &text)? {
        return Err(format!("WPT target differs from conformance/{digest}"));
    }
    Ok(Some(text))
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
    let font = layout.shared.join("wpt-font.ttf");
    if areas.iter().any(|area| area.protocol == Protocol::Reftest)
        && font.try_exists().map_err(|error| format!("{}: {error}", font.display()))? {
        verify_font(layout, &font)?;
    }
    let revision = revision(layout)?;
    for protocol in [Protocol::Testharness, Protocol::Reftest] {
        if areas.iter().any(|area| area.protocol == protocol)
            && let Some(text) = target(layout, protocol, false)? {
            documents(&text, protocol, &layout.source("wpt"), &revision, areas)?;
        }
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

enum Failure {
    Unsupported(String),
    Invalid(String),
}

enum Answer {
    Tests(Report),
    Comparison(bool),
}

fn verify_font(layout: &Layout, font: &Path) -> Result<(), String> {
    let expected = read(&layout.table("wpt-font.digest"))?;
    let digest = expected.trim_end();
    if digest.len() != 40 || !hex(digest) { return Err("invalid conformance/wpt-font.digest".into()); }
    let metadata = font.symlink_metadata().map_err(|e| format!("{}: {e}, see docs/page-shell.md", font.display()))?;
    if !metadata.is_file() || !(1..=16 << 20).contains(&metadata.len()) {
        return Err(format!("{}: expected a regular font up to 16 MiB", font.display()));
    }
    let path = font.to_str().ok_or("font path is not UTF-8")?;
    if git(&layout.root, &["hash-object", "--no-filters", path])? != digest {
        return Err("WPT font differs from conformance/wpt-font.digest".into());
    }
    Ok(())
}

struct Shell<'a> {
    engine: &'a Path,
    font: &'a Path,
    timeout: Duration,
}

impl Shell<'_> {
    fn read(&self, place: &Place, root: &Path, path: &str, protocol: Protocol) -> Result<Vec<u8>, Failure> {
        let mut directory = std::ffi::OsString::from("--root=");
        directory.push(root);
        let dump = match protocol { Protocol::Testharness => "--dump=tests", Protocol::Reftest => "--dump=pixels" };
        let mut args = vec![directory, format!("--document={path}").into(), dump.into()];
        if protocol == Protocol::Reftest {
            let mut font = std::ffi::OsString::from("--font=");
            font.push(self.font);
            args.push(font);
        }
        let (end, out, err) = place.capture(self.engine, self.timeout, args).map_err(Failure::Invalid)?;
        match end {
            End::Exit(status) if status.success() => Ok(out),
            End::Exit(status) if status.code() == Some(3) && out.is_empty() => {
                Err(Failure::Unsupported(err.chars().take(160).collect()))
            }
            End::Exit(status) => Err(Failure::Invalid(format!("{status}, stderr {:?}", err.chars().take(160).collect::<String>()))),
            End::TimedOut => Err(Failure::Invalid("timeout".into())),
            End::Flooded => Err(Failure::Invalid("excessive output".into())),
        }
    }

    fn tests(&self, place: &Place, root: &Path, path: &str) -> Result<Report, Failure> {
        let output = self.read(place, root, path, Protocol::Testharness)?;
        let text = std::str::from_utf8(&output).map_err(|_| Failure::Invalid("report is not UTF-8".into()))?;
        report(text).map_err(Failure::Invalid)
    }

    fn pixels(&self, place: &Place, root: &Path, path: &str) -> Result<Vec<u8>, Failure> {
        let rgba = self.read(place, root, path, Protocol::Reftest)?;
        if rgba.len() != 800 * 600 * 4 || rgba.iter().skip(3).step_by(4).any(|a| *a != 255) {
            return Err(Failure::Invalid(format!("{path}: expected opaque 800 by 600 RGBA")));
        }
        Ok(rgba)
    }

    fn run(&self, place: &Place, root: &Path, path: &str, expected: &Expected<'_>) -> Result<Answer, Failure> {
        match expected {
            Expected::Tests(_) => self.tests(place, root, path).map(Answer::Tests),
            Expected::Reference { path: reference, relation, .. } => {
                let test = self.pixels(place, root, path)?;
                let other = self.pixels(place, root, reference)?;
                Ok(Answer::Comparison((test == other) == (*relation == Relation::Match)))
            }
        }
    }

    fn paint_control(&self, layout: &Layout) -> Result<bool, String> {
        let place = Place::new(&layout.scratch())?;
        let root = place.directory.join("origin");
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        let color = &nonce()[..6];
        let value = u32::from_str_radix(color, 16).map_err(|e| e.to_string())? & 0x7fffff;
        for (file, width, rgb) in [("pixel.html", 1, value), ("strip.html", 2, value ^ 0x400000)] {
            let source = format!("<!doctype html><body style=\"margin:0\"><div style=\"width:{width}px;height:1px;background:#{rgb:06x}\"></div>");
            fs::write(root.join(file), source).map_err(|e| e.to_string())?;
            let color = ((rgb << 8) | 255).to_be_bytes();
            let Ok(rgba) = self.pixels(&place, &root, file) else { return Ok(false) };
            let (box_pixels, canvas) = rgba.split_at(width * 4);
            if box_pixels.chunks_exact(4).any(|p| p != color) || canvas.iter().any(|b| *b != 255) {
                return Ok(false);
            }
        }
        Ok(true)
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
        Ok(matches!(self.tests(&place, &root, "page.html"), Ok(actual) if actual == expected))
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
    fn record(&mut self, expected: &Expected<'_>, result: Result<Answer, Failure>, trusted: bool) -> Option<String> {
        expected.count(&mut self.total);
        match (expected, result) {
            (_, Err(Failure::Unsupported(diagnostic))) => {
                self.unsupported += 1;
                Some(format!("unsupported, stderr {diagnostic:?}"))
            }
            (_, Err(Failure::Invalid(reason))) => {
                self.failed += 1;
                Some(reason)
            }
            (_, Ok(_)) if !trusted => {
                self.failed += 1;
                Some("unproven result".into())
            }
            (Expected::Reference { basis, relation, path }, Ok(Answer::Comparison(pass))) => {
                self.passed.documents += 1;
                if pass { self.passed.record(*basis); }
                (!pass && *basis != Basis::Observe).then(|| format!("expected {relation:?} with {path} ({basis:?})"))
            }
            (Expected::Tests(cases), Ok(Answer::Tests(results))) => {
                if !results.keys().map(String::as_str).eq(cases.keys().copied()) {
                    self.failed += 1;
                    return Some("missing or unexpected subtest name".into());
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
            _ => {
                self.failed += 1;
                Some("wrong WPT protocol".into())
            }
        }
    }

    fn print(&self, area: &str) {
        let (p, t) = (&self.passed, &self.total);
        println!(
            "{area}: {}/{} documents reported, {} unsupported, {} invalid or unproven; \
             hydrogen {}/{}, standard {}/{}, observed {}/{}, applicable {}/{}",
            p.documents, t.documents, self.unsupported, self.failed, p.hydrogen, t.hydrogen,
            p.standard, t.standard, p.observe, t.observe, p.required(), t.required(),
        );
    }
}

pub enum Selection<'a> {
    Corpus(&'a [String]),
    Contracts,
    Closing(&'a str),
    Qualification,
}

pub fn grade(
    layout: &Layout, areas: &[Area], selection: Selection<'_>, engine: &Path, options: &Options,
) -> Result<bool, String> {
    let selectors: &[_] = match selection {
        Selection::Corpus(paths) => paths,
        Selection::Contracts | Selection::Closing(_) | Selection::Qualification => &[],
    };
    let root = layout.source("wpt");
    let revision = revision(layout)?;
    let mut targets = Vec::new();
    for protocol in [Protocol::Testharness, Protocol::Reftest] {
        let relevant = |area: &Area| area.protocol == protocol && match selection {
            Selection::Qualification => true,
            Selection::Contracts => !area.contracts.is_empty(),
            Selection::Closing(unit) => unit == area.unit || !area.contracts.is_empty(),
            Selection::Corpus(paths) => paths.is_empty()
                || paths.iter().any(|s| covers(s, &area.path) || covers(&area.path, s)),
        };
        if areas.iter().any(relevant) && let Some(text) = target(layout, protocol, true)? {
            targets.push((protocol, text));
        }
    }
    let mut docs = BTreeMap::new();
    for (protocol, text) in &targets {
        for (path, expected) in documents(text, *protocol, &root, &revision, areas)? {
            let keep = match selection {
                Selection::Corpus(_) => true,
                Selection::Qualification => expected.applicable(),
                Selection::Closing(_) | Selection::Contracts => areas.iter().any(|area| {
                    if area.protocol != *protocol || !covers(&area.path, path) { return false; }
                    area.contracts.contains(path)
                        || matches!(selection, Selection::Closing(unit) if unit == area.unit && expected.applicable())
                }),
            };
            if keep { docs.insert((path, *protocol), expected); }
        }
    }
    for selector in selectors {
        if !docs.keys().any(|(path, _)| covers(selector, path)) {
            return Err(format!("no WPT document matches {selector:?}"));
        }
    }
    let selected: Vec<_> = docs.keys().copied()
        .filter(|(path, _)| selectors.is_empty() || selectors.iter().any(|s| covers(s, path))).collect();
    if selected.is_empty() { return Err("no WPT documents".into()); }
    if !engine.is_file() {
        return Err(format!("{} is missing; run make build", engine.display()));
    }
    let font = layout.shared.join("wpt-font.ttf");
    if selected.iter().any(|(_, kind)| *kind == Protocol::Reftest) { verify_font(layout, &font)?; }
    let shell = Shell { engine, font: &font, timeout: options.timeout };
    let mut unproven = Vec::new();
    for &(protocol, _) in &targets {
        if !selected.iter().any(|(_, kind)| *kind == protocol) { continue; }
        let ok = match protocol {
            Protocol::Testharness => shell.control(layout)?,
            Protocol::Reftest => shell.paint_control(layout)?,
        };
        if shell_interrupt::interrupted() {
            return Err("interrupted during the WPT control".into());
        }
        if !ok {
            println!("WPT {protocol:?} control failed: no {protocol:?} passes can be credited");
            unproven.push(protocol);
        }
    }
    let mut results = parallel(&layout.scratch(), options.jobs, &selected, |place, &key| {
        Ok((key, shell.run(place, &root, key.0, &docs[&key])))
    })?;
    results.sort_by_key(|entry| entry.0);
    let mut scores = BTreeMap::<(&str, Protocol), Score>::new();
    let mut shown = 0;
    for ((path, protocol), page) in results {
        let area = areas.iter().find(|area| area.protocol == protocol && covers(&area.path, path))
            .ok_or("missing WPT area")?;
        let score = scores.entry((&area.path, protocol)).or_default();
        let trusted = !unproven.contains(&protocol);
        if let Some(reason) = score.record(&docs[&(path, protocol)], page, trusted) && shown < options.failures {
            println!("{path} ({protocol:?}): {reason}");
            shown += 1;
        }
    }
    let (mut passed, mut total) = (0, 0);
    for ((path, protocol), score) in &scores {
        score.print(&format!("{path} ({protocol:?})"));
        passed += score.passed.required();
        total += score.total.required();
    }
    if matches!(selection, Selection::Corpus([]) | Selection::Qualification) {
        let mut full = 0;
        let mut sum = 0.;
        for area in areas {
            let score = scores.get(&(area.path.as_str(), area.protocol)).ok_or("missing WPT area result")?;
            let required = area.required();
            if score.total.required() != required {
                return Err(format!("{}: incomplete WPT denominator", area.path));
            }
            let passes = score.passed.required();
            if passes == required { full += 1; }
            sum += passes as f64 / required as f64;
        }
        let count = areas.len();
        let mean = sum * 100. / count as f64;
        let display = if full < count && mean >= 99.995 { "<100".into() } else { format!("{mean:.2}") };
        println!("WPT areas: {full}/{count} pass every applicable case, equal-area mean {display}%");
    }
    println!("WPT: {passed}/{total} required cases passed in {} documents", selected.len());
    Ok(unproven.is_empty() && passed == total && scores.values().all(|s| s.passed.documents == s.total.documents))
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
        let cases = Expected::Tests(Cases::from([("0041", Basis::Hydrogen), ("d800", Basis::Observe)]));
        for names in [&["0041"][..], &["0041", "d800", "0042"], &["0041", "d801"]] {
            let values = names.iter().map(|&name| (name.to_owned(), Status::Pass)).collect();
            let mut score = Score::default();
            assert!(score.record(&cases, Ok(Answer::Tests(values)), true).is_some());
            assert_eq!(score.passed, Counts::default());
            assert_eq!(score.failed, 1);
        }
    }
}
