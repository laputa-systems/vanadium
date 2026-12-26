//! The committed list of passing cases. It only grows, and only `--accept` writes it.

use std::collections::{BTreeMap, BTreeSet};

use crate::layout::{self, Layout, read};
use crate::runner::Outcome;
use crate::suite::CaseId;

pub struct Score {
    pub passing: BTreeSet<CaseId>,
}

impl Score {
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let directory = layout.table("passing");
        let mut passing = BTreeSet::new();
        if !directory.exists() {
            return Ok(Self { passing });
        }
        let describe = |error| format!("{}: {error}", directory.display());
        for entry in std::fs::read_dir(&directory).map_err(describe)? {
            let path = entry.map_err(describe)?.path();
            passing.extend(read(&path)?.lines().map(|line| CaseId(line.to_owned())));
        }
        Ok(Self { passing })
    }

    pub fn regressions<'a>(&self, results: &'a [(CaseId, Outcome)]) -> Vec<&'a (CaseId, Outcome)> {
        results.iter().filter(|(id, outcome)| *outcome != Outcome::Pass && self.passing.contains(id)).collect()
    }

    pub fn accept(&mut self, layout: &Layout, results: &[(CaseId, Outcome)]) -> Result<usize, String> {
        let before = self.passing.len();
        self.passing.extend(results.iter().filter(|(_, outcome)| *outcome == Outcome::Pass).map(|(id, _)| id.clone()));
        let mut shards: BTreeMap<String, String> = BTreeMap::new();
        for id in &self.passing {
            let text = shards.entry(shard(id.path())).or_default();
            *text += &id.0;
            text.push('\n');
        }
        for (name, text) in shards {
            layout::write(&layout.table("passing").join(format!("{name}.txt")), &text)?;
        }
        Ok(self.passing.len() - before)
    }
}

/// The suite and the first two directories below it, so two units rarely write the same file.
fn shard(path: &str) -> String {
    let directories: Vec<&str> = path.split('/').collect();
    let directories = &directories[..directories.len().saturating_sub(1)];
    directories[..directories.len().min(3)].join(".")
}

#[cfg(test)]
mod tests {
    use super::shard;

    #[test]
    fn shards_follow_the_first_directories() {
        assert_eq!(shard("test262/built-ins/Map/groupBy/length.js"), "test262.built-ins.Map");
        assert_eq!(shard("test262/staging/set-methods.js"), "test262.staging");
    }
}
