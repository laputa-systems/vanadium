//! The work units of conformance/units.tsv.

use std::collections::{BTreeMap, BTreeSet};

use crate::layout::{Layout, covers, rows};
use crate::suite::{Suite, Test};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Worker,
    Expert,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::Expert => "expert",
        }
    }
}

pub struct Unit {
    pub tier: Tier,
    pub needs: Vec<String>,
    /// Files and directories that only this unit may write.
    pub owns: Vec<String>,
    /// test262 paths that specify the unit. The longest selector owns a test.
    pub cases: Vec<String>,
    /// V8 files and directories to port.
    pub upstream: Vec<String>,
}

pub struct Units {
    pub all: BTreeMap<String, Unit>,
    /// Test selectors and the unit each waits for. A wait ends when that unit lands.
    pub waiting: Vec<(String, String)>,
    pub landed: BTreeSet<String>,
}

/// A unit may own files only here. Everything else belongs to the coordinator.
const WRITABLE: &str = "crates";

impl Units {
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let mut all = BTreeMap::new();
        for [name, tier, needs, owns, cases, upstream] in rows::<6>(&layout.table("units.tsv"))? {
            let split = |cell: &str| cell.split(' ').filter(|item| !item.is_empty() && *item != "-").map(str::to_owned).collect();
            let tier = match tier.as_str() {
                "worker" => Tier::Worker,
                "expert" => Tier::Expert,
                other => return Err(format!("units.tsv: {name}: unknown tier {other:?}")),
            };
            let unit = Unit { tier, needs: split(&needs), owns: split(&owns), cases: split(&cases), upstream: split(&upstream) };
            if all.insert(name.clone(), unit).is_some() {
                return Err(format!("units.tsv: {name} is listed twice"));
            }
        }
        let waiting = rows::<2>(&layout.table("waiting.tsv"))?.into_iter().map(|[selector, on]| (selector, on)).collect();
        let landed = rows::<1>(&layout.table("landed.tsv"))?.into_iter().map(|[name]| name).collect();
        Ok(Self { all, waiting, landed })
    }

    pub fn get(&self, name: &str) -> Result<&Unit, String> {
        self.all.get(name).ok_or_else(|| format!("no unit {name:?} in conformance/units.tsv"))
    }

    pub fn owner(&self, path: &str) -> Option<&str> {
        let selectors = self.all.iter().flat_map(|(name, unit)| unit.cases.iter().map(move |case| (case, name)));
        let owner = selectors.filter(|(case, _)| covers(case, path)).max_by_key(|(case, _)| case.len());
        owner.map(|(_, name)| name.as_str())
    }

    pub fn closing<'a>(&self, suite: &'a Suite, name: &str) -> Vec<&'a Test> {
        suite.tests.iter().filter(|test| self.owner(&test.path) == Some(name)).collect()
    }

    pub fn waits(&self, path: &str) -> bool {
        self.waiting.iter().any(|(selector, on)| covers(selector, path) && !self.landed.contains(on))
    }

    /// `name` and everything it needs, directly or not.
    pub fn closure<'a>(&'a self, name: &'a str) -> BTreeSet<&'a str> {
        let mut found = BTreeSet::new();
        let mut open = vec![name];
        while let Some(name) = open.pop() {
            if found.insert(name) {
                open.extend(self.all.get(name).into_iter().flat_map(|unit| unit.needs.iter().map(String::as_str)));
            }
        }
        found
    }

    pub fn conflict(&self, one: &str, other: &str) -> Option<&str> {
        let (one, other) = (self.all.get(one)?, self.all.get(other)?);
        one.owns.iter().find(|path| other.owns.iter().any(|o| covers(path, o) || covers(o, path))).map(String::as_str)
    }

    pub fn problems(&self, suite: &Suite) -> Vec<String> {
        let mut problems = Vec::new();
        let mut selectors = BTreeMap::new();
        for (name, unit) in &self.all {
            if !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
                problems.push(format!("{name}: a unit name has lowercase letters, digits and dashes"));
            }
            for need in &unit.needs {
                if !self.all.contains_key(need) {
                    problems.push(format!("{name}: needs unknown unit {need}"));
                } else if self.closure(need).contains(name.as_str()) {
                    problems.push(format!("{name}: needs itself through {need}"));
                }
            }
            if unit.owns.is_empty() {
                problems.push(format!("{name}: owns no files"));
            }
            for path in &unit.owns {
                if !covers(WRITABLE, path) || path.contains('*') || path.split('/').any(|part| part == "..") {
                    problems.push(format!("{name}: {path} is not a plain path below {WRITABLE}/"));
                }
            }
            for case in &unit.cases {
                if let Some(other) = selectors.insert(case, name) {
                    problems.push(format!("{case} belongs to {other} and {name}"));
                }
                if !suite.tests.iter().any(|test| covers(case, &test.path)) {
                    problems.push(format!("{name}: {case} selects no admitted test"));
                }
            }
        }
        for test in &suite.tests {
            if self.owner(&test.path).is_none() {
                problems.push(format!("{} belongs to no unit", test.path));
            }
        }
        for (selector, on) in &self.waiting {
            if !self.all.contains_key(on) {
                problems.push(format!("waiting.tsv: {selector} waits for unknown unit {on}"));
            }
            if !suite.tests.iter().any(|test| covers(selector, &test.path)) {
                problems.push(format!("waiting.tsv: {selector} selects no admitted test"));
            }
        }
        problems.extend(self.landed.iter().filter(|name| !self.all.contains_key(*name)).map(|name| format!("landed.tsv: no unit {name}")));
        problems
    }
}
