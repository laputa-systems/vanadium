//! One function per command. Each returns whether the command's condition holds.

use std::collections::{BTreeMap, BTreeSet};

use crate::Options;
use crate::layout::{self, Layout, covers, git, read, verify_sources};
use crate::ledger::{Ledger, State};
use crate::lint;
use crate::runner::{Harness, Outcome, Runner};
use crate::score::Score;
use crate::suite::{self, Batch, CaseId, Mode, Suite, Test};
use crate::units::{Tier, Unit, Units};
use crate::web::{self, Area, Selection};

type Done = Result<bool, String>;
type Results = Vec<(CaseId, Outcome)>;

/// A unit's branch is its claim.
const CLAIMS: &str = "refs/heads/hill/";

/// Without `--land`, a unit check runs one in so many of the other passing cases.
const SAMPLE_STEP: usize = 50;

struct Project {
    layout: Layout,
    suite: Suite,
    units: Units,
    score: Score,
    areas: Vec<Area>,
}

impl Project {
    fn load() -> Result<Self, String> {
        let layout = Layout::discover()?;
        let units = Units::load(&layout)?;
        let areas = web::areas(&layout, &units)?;
        Ok(Self { suite: Suite::load(&layout)?, units, score: Score::load(&layout)?, areas, layout })
    }

    fn claimed(&self) -> Result<BTreeSet<String>, String> {
        let refs = git(&self.layout.root, &["for-each-ref", "--format=%(refname)", CLAIMS])?;
        Ok(refs.lines().filter_map(|name| name.strip_prefix(CLAIMS)).map(str::to_owned).collect())
    }

    fn cases<'a>(&'a self, tests: impl IntoIterator<Item = &'a Test>) -> Vec<(&'a Test, Mode)> {
        tests.into_iter().flat_map(Test::cases).collect()
    }

    /// Cases of a unit that must pass now: not yet passing and not waiting for another unit.
    fn owed(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for test in &self.suite.tests {
            if self.units.waits(&test.path) {
                continue;
            }
            if let Some(owner) = self.units.owner(&test.path) {
                let unpaid = test.modes.iter().filter(|mode| !self.score.passing.contains(&CaseId::new(test, **mode)));
                *counts.entry(owner).or_default() += unpaid.count();
            }
        }
        for area in &self.areas {
            if !self.units.landed.contains(&area.unit) {
                *counts.entry(&area.unit).or_default() += area.contracts();
            }
        }
        counts
    }

    fn runner(&self, options: &Options) -> Runner {
        script_runner(&self.layout, options, Harness::Test262(self.layout.source("test262")))
    }

    /// Passing cases that no longer pass. Timeouts are run again alone, because a busy host causes them too.
    fn regressions(&self, runner: &Runner, results: &mut Results, owned: &BTreeSet<CaseId>) -> Result<Results, String> {
        let slow: BTreeSet<CaseId> = results.iter()
            .filter(|(id, outcome)| *outcome == Outcome::Timeout && (owned.contains(id) || self.score.passing.contains(id)))
            .map(|(id, _)| id.clone())
            .collect();
        for (test, mode) in self.suite.cases().filter(|(test, mode)| slow.contains(&CaseId::new(test, *mode))) {
            let (id, outcome) = runner.run(&[(test, mode)])?.pop().ok_or("missing retry result")?;
            println!("{id}: timeout, retry alone: {}", outcome.describe());
            let original = results.iter_mut().find(|(other, _)| *other == id).ok_or("missing timed-out case")?;
            original.1 = outcome;
        }
        Ok(self.score.regressions(results).into_iter().cloned().collect())
    }
}

pub fn next() -> Done {
    let project = Project::load()?;
    let claimed = project.claimed()?;
    let units = &project.units;
    let mut ready = Vec::new();
    let counts = project.owed();
    for (name, unit) in &units.all {
        let owed = counts.get(name.as_str()).copied().unwrap_or(0);
        let landed = units.landed.contains(name);
        let open = unit.needs.iter().all(|need| units.landed.contains(need));
        let free = !claimed.contains(name) && claimed.iter().all(|other| units.conflict(name, other).is_none());
        if free && if landed { owed > 0 } else { open } {
            let unblocks = units.all.keys().filter(|other| *other != name && units.closure(other).contains(name.as_str()));
            ready.push((landed, unblocks.count(), owed, name, unit.tier));
        }
    }
    ready.sort_by(|a, b| (b.0, b.1, b.2, a.3).cmp(&(a.0, a.1, a.2, b.3)));
    println!("unit\ttier\tunblocks\topen cases");
    for (landed, unblocks, owed, name, tier) in ready {
        println!("{name}\t{}\t{unblocks}\t{owed}{}", tier.name(), if landed { "\tlanded, but owes these" } else { "" });
    }
    Ok(true)
}

pub fn brief(name: &str) -> Done {
    let project = Project::load()?;
    let unit = project.units.get(name)?;
    let claimed = project.claimed()?.contains(name);
    let state = if project.units.landed.contains(name) { "landed" } else if claimed { "claimed" } else { "open" };
    println!("Unit {name} ({}, {state})", unit.tier.name());
    let missing: Vec<&str> = unit.needs.iter().filter(|need| !project.units.landed.contains(*need)).map(String::as_str).collect();
    if !missing.is_empty() {
        println!("\nBlocked until these land: {}", missing.join(", "));
    }
    println!("\nWrite only these paths:");
    unit.owns.iter().for_each(|path| println!("  {path}"));
    if name.starts_with("web-") {
        println!("\nRead docs/page-shell.md. WPT root: {}", project.layout.source("wpt").display());
        let mut assigned = false;
        for area in project.areas.iter().filter(|a| a.unit == name) {
            println!("WPT {}: {} contract documents. To close: {} applicable {}. Run make web T={}",
                area.path, area.contracts(), area.required(), area.kind(), area.path);
            assigned = true;
        }
        if !assigned {
            println!("No standalone WPT area. Exercise the shell and the affected crates.");
        }
        println!("\nAcceptance: make unit U={name}\nRules: docs/worker.md");
        return Ok(true);
    }
    if !unit.upstream.is_empty() {
        println!("\nPort these V8 files, below {}:", project.layout.source("v8").display());
    }
    let ledger = Ledger::load(&project.layout)?;
    for (path, state) in ledger.files.iter().filter(|(path, _)| unit.upstream.iter().any(|selector| covers(selector, path))) {
        let lines = read(&project.layout.source("v8").join(path))?.lines().count();
        println!("  {path}\t{lines} lines\t{}", describe(state));
    }
    let closing = project.units.closing(&project.suite, name);
    let (waiting, due): (Vec<&Test>, Vec<&Test>) = closing.into_iter().partition(|test| project.units.waits(&test.path));
    println!("\nCases: {} must pass, {} wait for other units", project.cases(due).len(), project.cases(waiting).len());
    unit.cases.iter().for_each(|selector| println!("  {selector}"));
    println!("  sources: test262/PATH is {}/PATH", project.layout.source("test262").join("test").display());
    println!("\nLoop:  make run T=SELECTOR   run some cases\n       make show C=CASE       see one case in full\n       make unit U={name}   the acceptance check\nRules: docs/worker.md");
    Ok(true)
}

pub fn web(selected: Selection<'_>, options: &Options) -> Done {
    let layout = Layout::discover()?;
    verify_sources(&layout)?;
    let units = Units::load(&layout)?;
    let areas = web::areas(&layout, &units)?;
    if matches!(selected, Selection::Qualification) {
        if areas.is_empty() { return Err("no WPT areas to qualify".into()); }
        let open: BTreeSet<_> = areas.iter().map(|a| a.unit.as_str())
            .filter(|name| !units.landed.contains(*name)).collect();
        if !open.is_empty() {
            let missing = areas.iter().filter(|a| a.contracts() == 0).count();
            let names = open.into_iter().collect::<Vec<_>>().join(", ");
            return Err(format!("qualify-web: areas without contracts: {missing}. Unlanded units: {names}"));
        }
    }
    let engine = options.engine.clone().unwrap_or_else(|| layout.root.join("target/debug/wsh"));
    web::grade(&layout, &areas, selected, &engine, options)
}

fn script_runner(layout: &Layout, options: &Options, harness: Harness) -> Runner {
    Runner {
        engine: options.engine.clone().unwrap_or_else(|| layout.engine()),
        harness,
        scratch: layout.scratch(),
        timeout: options.timeout,
        jobs: options.jobs,
        gc_stress: options.gc_stress,
    }
}

pub fn mjsunit(selectors: &[String], options: &Options) -> Done {
    let layout = Layout::discover()?;
    verify_sources(&layout)?;
    let root = layout.source("v8");
    let batch = crate::mjsunit::select(&root, selectors)?;
    let runner = script_runner(&layout, options, Harness::Mjsunit(root));
    grade_scripts("mjsunit", batch, &runner, options.failures)
}

pub fn intl(selectors: &[String], options: &Options) -> Done {
    let layout = Layout::discover()?;
    verify_sources(&layout)?;
    let batch = suite::intl(&layout, selectors)?;
    let runner = script_runner(&layout, options, Harness::Test262(layout.source("test262")));
    grade_scripts("intl", batch, &runner, options.failures)
}

fn grade_scripts<R: std::fmt::Display + Ord>(name: &str, batch: Batch<R>, runner: &Runner, failures: usize) -> Done {
    println!("{name}: {} scripts ready, {} files deferred", batch.tests.len(), batch.deferred.len());
    let mut counts = BTreeMap::new();
    for (_, reason) in &batch.deferred {
        *counts.entry(reason).or_insert(0) += 1;
    }
    for (reason, n) in counts {
        println!("deferred {reason}: {n}");
    }
    for (path, reason) in batch.deferred.iter().take(failures) {
        println!("{path}: deferred: {reason}");
    }
    if batch.tests.is_empty() {
        return Err(format!("no runnable {name} script selected"));
    }
    let cases: Vec<_> = batch.tests.iter().flat_map(Test::cases).collect();
    let results = runner.run(&cases)?;
    print_results(&results, failures);
    Ok(batch.deferred.is_empty() && results.iter().all(|(_, outcome)| outcome == &Outcome::Pass))
}

pub fn run(selectors: &[String], options: &Options) -> Done {
    let project = Project::load()?;
    let runner = project.runner(options);
    let selected = |id: &CaseId| selectors.is_empty() || selectors.iter().any(|s| *s == id.0 || covers(s, id.path()));
    let cases: Vec<_> = project.suite.cases().filter(|(test, mode)| selected(&CaseId::new(test, *mode))).collect();
    if cases.is_empty() {
        return Err(format!("no admitted case matches {}", selectors.join(" ")));
    }
    let mut results = runner.run(&cases)?;
    let regressions = project.regressions(&runner, &mut results, &BTreeSet::new())?;
    if options.passes {
        for (id, _) in results.iter().filter(|(_, outcome)| *outcome == Outcome::Pass) {
            println!("{id}: pass");
        }
    }
    print_results(&results, options.failures);
    print_problems("Regressions", &regressions.iter().map(|(id, outcome)| format!("{id}: {}", outcome.describe())).collect::<Vec<_>>());
    if selectors.is_empty() && options.engine.is_none() && !project.areas.is_empty() {
        verify_sources(&project.layout)?;
        let shell = project.layout.root.join("target/debug/wsh");
        if !web::grade(&project.layout, &project.areas, Selection::Contracts, &shell, options)? {
            return Ok(false);
        }
    }
    Ok(regressions.is_empty())
}

pub fn show(case: &str, options: &Options) -> Done {
    let project = Project::load()?;
    let runner = project.runner(options);
    let found = project.suite.cases().find(|(test, mode)| CaseId::new(test, *mode).0 == case);
    let (test, mode) = found.ok_or_else(|| format!("no admitted case {case:?}; a case is PATH#MODE"))?;
    let report = runner.report(test, mode)?;
    println!("{case}\nsource: {}", runner.path(test).display());
    if !test.includes.is_empty() {
        println!("harness files: {}", test.includes.join(", "));
    }
    if let Some(negative) = &test.negative {
        println!("expects: {} {}", negative.phase.name(), negative.error);
    }
    println!("--- stdout\n{}--- stderr\n{}---\n{}", report.stdout, report.stderr, report.outcome.describe());
    Ok(report.outcome == Outcome::Pass)
}

pub fn unit(name: &str, options: &Options) -> Done {
    let mut project = Project::load()?;
    verify_sources(&project.layout)?;
    if options.land && git(&project.layout.root, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_err() {
        return Err("--land records a merge in progress; use make land".into());
    }
    let unit = project.units.get(name)?;
    let mut problems = strays(&project.layout, unit)?;
    problems.extend(lint::problems(&project.layout)?);
    problems.extend(Ledger::load(&project.layout)?.problems);

    let absent = unit.owns.iter().filter(|path| !project.layout.root.join(path).exists());
    problems.extend(absent.map(|path| format!("{path} does not exist")));
    let missing = unit.needs.iter().filter(|need| !project.units.landed.contains(*need));
    problems.extend(missing.map(|need| format!("{need} must land first")));
    let runner = project.runner(options);
    let owned = project.cases(project.units.closing(&project.suite, name));
    let due: BTreeSet<CaseId> = owned
        .iter()
        .filter(|(test, _)| !project.units.waits(&test.path))
        .map(|(test, mode)| CaseId::new(test, *mode))
        .collect();
    let closing: BTreeSet<CaseId> = owned.iter().map(|(test, mode)| CaseId::new(test, *mode)).collect();
    let step = if options.land { 1 } else { SAMPLE_STEP };
    let others: BTreeSet<&CaseId> = project.score.passing.iter().step_by(step).collect();
    let wanted = |id: &CaseId| closing.contains(id) || others.contains(id);
    let cases: Vec<_> = project.suite.cases().filter(|(test, mode)| wanted(&CaseId::new(test, *mode))).collect();
    let mut results = runner.run(&cases)?;
    let regressions = project.regressions(&runner, &mut results, &closing)?;
    print_results(&results, options.failures);
    let open = results.iter().filter(|(id, outcome)| match outcome {
        Outcome::Pass => false,
        Outcome::Unsupported(_) => due.contains(id),
        _ => closing.contains(id),
    }).count();
    let regressions: Vec<String> = regressions.iter().map(|(id, outcome)| format!("{id}: {}", outcome.describe())).collect();
    print_problems("Regressions", &regressions);
    for area in project.areas.iter().filter(|a| a.unit == name && a.contracts() == 0) {
        problems.push(format!("{} needs a reviewed WPT contract for {}", area.path, area.kind()));
    }
    let closing_area = project.areas.iter().any(|a| a.unit == name);
    if !project.areas.is_empty() && (options.land || closing_area) {
        let shell = project.layout.root.join("target/debug/wsh");
        let selection = if closing_area { Selection::Closing(name) } else { Selection::Contracts };
        if !web::grade(&project.layout, &project.areas, selection, &shell, options)? {
            problems.push("WPT requirements not met".into());
        }
    }
    if open == 0 && regressions.is_empty() && problems.is_empty() {
        let passing: BTreeSet<_> = results.iter().filter(|(_, outcome)| *outcome == Outcome::Pass).map(|(id, _)| id).collect();
        let sample = stress_sample(owned, &passing);
        if !sample.is_empty() {
            println!("\nCollection stress:");
            let stressed = Runner { gc_stress: true, ..runner }.run(&sample)?;
            print_results(&stressed, options.failures);
            for (id, outcome) in stressed {
                if outcome != Outcome::Pass {
                    problems.push(format!("{id} with --gc-stress: {}", outcome.describe()));
                }
            }
        }
    }
    print_problems("Problems", &problems);

    let met = open == 0 && regressions.is_empty() && problems.is_empty();
    if met && options.land {
        let gained = project.score.accept(&project.layout, &results)?;
        project.units.landed.insert(name.to_owned());
        let landed: String = project.units.landed.iter().map(|name| format!("{name}\n")).collect();
        layout::write(&project.layout.table("landed.tsv"), &landed)?;
        println!("\nrecorded {gained} new passing cases");
    }
    if due.is_empty() && !project.areas.iter().any(|area| area.unit == name) {
        println!("\nNo case specifies this unit alone. Its crate tests and the review decide.");
    }
    println!(
        "\nACCEPTANCE: {} ({open} open cases, {} regressions, {} problems)",
        if met { "met" } else { "not met" },
        regressions.len(),
        problems.len()
    );
    Ok(met)
}

fn stress_sample<'a>(
    mut cases: Vec<(&'a Test, Mode)>, passing: &BTreeSet<&CaseId>,
) -> Vec<(&'a Test, Mode)> {
    cases.retain(|(test, mode)| passing.contains(&CaseId::new(test, *mode)));
    if cases.iter().any(|(test, _)| test.negative.is_none()) {
        cases.retain(|(test, _)| test.negative.is_none());
    }
    if cases.len() <= 3 {
        return cases;
    }
    vec![cases[0], cases[cases.len() / 2], cases[cases.len() - 1]]
}

/// Changes since the unit's branch left `main` that lie outside its files. Cargo.lock follows the
/// manifests, which crates.tsv governs.
fn strays(layout: &Layout, unit: &Unit) -> Result<Vec<String>, String> {
    let base = git(&layout.root, &["merge-base", "main", "HEAD"])?;
    let changed = git(&layout.root, &["diff", "--name-only", "--no-renames", &base])?;
    let added = git(&layout.root, &["ls-files", "--others", "--exclude-standard"])?;
    let strays = changed.lines().chain(added.lines()).filter(|path| {
        *path != "Cargo.lock" && (!covers("crates", path) || !unit.owns.iter().any(|owned| covers(owned, path)))
    });
    Ok(strays.map(|path| format!("{path} is not this unit's file; undo the change")).collect())
}

pub fn status() -> Done {
    let project = Project::load()?;
    let claimed = project.claimed()?;
    println!("unit\ttier\tstate\topen cases");
    let mut tiers: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let counts = project.owed();
    for (name, unit) in &project.units.all {
        let landed = project.units.landed.contains(name);
        let state = if claimed.contains(name) { "claimed" } else if landed { "landed" } else { "open" };
        println!("{name}\t{}\t{state}\t{}", unit.tier.name(), counts.get(name.as_str()).copied().unwrap_or(0));
        let tier = tiers.entry(unit.tier.name()).or_default();
        tier.0 += usize::from(landed);
        tier.1 += 1;
    }
    let admitted = project.suite.ids();
    println!();
    for tier in [Tier::Expert, Tier::Worker] {
        let (landed, all) = tiers.get(tier.name()).copied().unwrap_or_default();
        println!("{} units landed: {landed}/{all}", tier.name());
    }
    println!("cases passing: {}/{}", project.score.passing.intersection(&admitted).count(), admitted.len());
    if !project.areas.is_empty() {
        let total: usize = project.areas.iter().map(Area::required).sum();
        let protected: usize = project.areas.iter().map(Area::contracts).sum();
        let open = project.areas.iter().filter(|area| area.contracts() == 0).count();
        println!("WPT: {protected} contract documents, {open} areas awaiting contracts, {total} canary cases");
    }
    Ok(true)
}

pub fn ledger(prefix: Option<&str>) -> Done {
    let layout = Layout::discover()?;
    let ledger = Ledger::load(&layout)?;
    if let Some(prefix) = prefix {
        for (path, state) in ledger.files.iter().filter(|(path, state)| path.starts_with(prefix) && **state != State::Ported) {
            println!("{path}\t{}", describe(state));
        }
        return Ok(true);
    }
    let mut totals: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (path, state) in &ledger.files {
        let lines = std::fs::read(layout.source("v8").join(path)).map_err(|error| format!("{path}: {error}"))?;
        let total = totals.entry(kind(state)).or_default();
        total.0 += 1;
        total.1 += lines.iter().filter(|byte| **byte == b'\n').count();
    }
    println!("state\tfiles\tlines");
    totals.iter().for_each(|(kind, (files, lines))| println!("{kind}\t{files}\t{lines}"));
    print_problems("Problems", &ledger.problems);
    Ok(ledger.problems.is_empty())
}

fn kind(state: &State) -> &'static str {
    match state {
        State::Ported => "ported",
        State::Partial(_) => "partial",
        State::NotNeeded(_) => "not needed",
        State::Open => "open",
    }
}

fn describe(state: &State) -> String {
    match state {
        State::Partial(detail) | State::NotNeeded(detail) => format!("{}: {detail}", kind(state)),
        State::Ported | State::Open => kind(state).to_owned(),
    }
}

pub fn check() -> Done {
    let project = Project::load()?;
    verify_sources(&project.layout)?;
    web::check(&project.layout, &project.areas)?;
    let mut problems = project.units.problems(&project.suite);
    let ledger = Ledger::load(&project.layout)?;
    for (name, unit) in &project.units.all {
        let unknown = unit.upstream.iter().filter(|selector| !ledger.files.keys().any(|path| covers(selector, path)));
        problems.extend(unknown.map(|selector| format!("{name}: V8 has no {selector}")));
    }
    problems.extend(ledger.problems);
    problems.extend(lint::problems(&project.layout)?);
    let tracked = git(&project.layout.root, &["ls-files", "--cached", "--others", "--exclude-standard", "--", "crates"])?;
    let owned = |path: &&str| project.units.all.values().any(|unit| unit.owns.iter().any(|owned| covers(owned, path)));
    problems.extend(tracked.lines().filter(|path| !owned(path)).map(|path| format!("{path} belongs to no unit")));
    let admitted = project.suite.ids();
    problems.extend(project.score.passing.difference(&admitted).map(|id| format!("{id} is recorded as passing but not admitted")));
    let shown = 40;
    print_problems("Problems", &problems[..problems.len().min(shown)]);
    if problems.len() > shown {
        println!("  and {} more", problems.len() - shown);
    }
    if problems.is_empty() {
        println!("check: ok ({} units, {} admitted cases)", project.units.all.len(), admitted.len());
    }
    Ok(problems.is_empty())
}

pub fn baseline() -> Done {
    let layout = Layout::discover()?;
    verify_sources(&layout)?;
    let suite = Suite::build(&layout)?;
    layout::write(&layout.table("suite.tsv"), &suite.summary)?;
    print!("{}", suite.summary);
    Ok(true)
}

fn print_results(results: &Results, failures: usize) {
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut unsupported: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, outcome) in results {
        let kind = match outcome {
            Outcome::Pass => "pass",
            Outcome::Unproven => "unproven",
            Outcome::Fail(_) => "fail",
            Outcome::Unsupported(what) => {
                *unsupported.entry(what).or_default() += 1;
                "unsupported"
            }
            Outcome::Crash(_) => "crash",
            Outcome::Timeout => "timeout",
        };
        *kinds.entry(kind).or_default() += 1;
    }
    let shown = |outcome: &Outcome| !matches!(outcome, Outcome::Pass | Outcome::Unsupported(_));
    let errors = results.iter().filter(|(_, outcome)| shown(outcome));
    let gaps = results.iter().filter(|(_, outcome)| matches!(outcome, Outcome::Unsupported(_)));
    for (id, outcome) in errors.chain(gaps).take(failures) {
        println!("{id}: {}", outcome.describe());
    }
    let mut unsupported: Vec<_> = unsupported.into_iter().collect();
    unsupported.sort_by_key(|(what, count)| (std::cmp::Reverse(*count), *what));
    unsupported.iter().take(failures).for_each(|(what, count)| println!("unsupported {what}: {count} cases"));
    let counts: Vec<String> = kinds.iter().map(|(kind, count)| format!("{count} {kind}")).collect();
    println!("{} cases: {}", results.len(), counts.join(", "));
}

fn print_problems(title: &str, problems: &[String]) {
    if !problems.is_empty() {
        println!("\n{title}:");
        problems.iter().for_each(|problem| println!("  {problem}"));
    }
}
