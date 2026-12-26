//! Reads V8's `test262.status`. The file is a Python literal; this accepts the subset it uses and
//! refuses anything else, so a new form cannot be skipped by accident.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Expectation {
    Fails,
    Skipped,
    Flaky,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// Test path without `.js`; with `prefix`, everything that starts with it.
    pub name: String,
    pub prefix: bool,
    pub expectation: Expectation,
}

impl Entry {
    pub fn names(&self, test: &str) -> bool {
        if self.prefix { test.starts_with(&self.name) } else { test == self.name }
    }
}

/// Conditions that do not hold for a release build on x86-64 Linux with Intl.
const FALSE_CONDITIONS: [&str; 11] = [
    "not i18n",
    "system == android",
    "arch == arm or arch == arm64 or arch == mips64 or arch == mips64el",
    "byteorder == big",
    "asan == True or msan == True or tsan == True",
    "msan == True",
    "variant == jitless",
    "variant == no_wasm_traps",
    "variant != default or arch == arm or arch == arm64 or arch == mips64 or arch == mips64el",
    "system == windows",
    "variant == stress_snapshot",
];

pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let mut active = None;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split_once('#').map_or(raw, |(code, _)| code).trim();
        let fail = |what: &str| format!("test262.status:{}: {what}: {line}", index + 1);
        match line {
            "" | "[" | "]" => continue,
            "[ALWAYS, {" => {
                active = Some(true);
                continue;
            }
            "}]," | "}]" => {
                active = None;
                continue;
            }
            _ => {}
        }
        if let Some(condition) = line.strip_prefix("['").and_then(|rest| rest.strip_suffix("', {")) {
            if !FALSE_CONDITIONS.contains(&condition) {
                return Err(fail("unknown condition"));
            }
            active = Some(false);
            continue;
        }
        let applies = active.ok_or_else(|| fail("entry outside a section"))?;
        let (name, outcomes) = line
            .strip_prefix('\'')
            .and_then(|rest| rest.split_once("': ["))
            .and_then(|(name, rest)| Some((name, rest.trim_end_matches(',').strip_suffix(']')?)))
            .ok_or_else(|| fail("unreadable entry"))?;
        let expectation = expectation(outcomes).map_err(|what| fail(&what))?;
        let (name, prefix) = name.strip_suffix('*').map_or((name, false), |name| (name, true));
        if name.contains('*') {
            return Err(fail("wildcard inside a name"));
        }
        if let (true, Some(expectation)) = (applies, expectation) {
            entries.push(Entry { name: name.to_owned(), prefix, expectation });
        }
    }
    Ok(entries)
}

/// `None` when V8 passes the test.
fn expectation(outcomes: &str) -> Result<Option<Expectation>, String> {
    let (mut passes, mut fails, mut skipped) = (false, false, false);
    for outcome in outcomes.split(',').map(str::trim) {
        match outcome {
            "PASS" => passes = true,
            "FAIL" | "FAIL_OK" => fails = true,
            "SKIP" => skipped = true,
            "SLOW" | "HEAVY" => {}
            other => return Err(format!("unknown outcome {other}")),
        }
    }
    Ok(match (skipped, fails, passes) {
        (true, _, _) => Some(Expectation::Skipped),
        (_, true, true) => Some(Expectation::Flaky),
        (_, true, false) => Some(Expectation::Fails),
        (_, false, _) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_wildcards_and_outcomes_are_read() {
        let text = "[\n[ALWAYS, {\n  # note\n  'a/b': [FAIL],\n  'a/c*': [SKIP],\n  'd': [PASS, SLOW],\n  'e': [PASS, FAIL_OK],\n}],  # ALWAYS\n['not i18n', {\n  'f': [FAIL],\n}],\n]\n";
        let entries = parse(text).unwrap();
        let entry = |name: &str, prefix, expectation| Entry { name: name.to_owned(), prefix, expectation };
        assert_eq!(
            entries,
            [
                entry("a/b", false, Expectation::Fails),
                entry("a/c", true, Expectation::Skipped),
                entry("e", false, Expectation::Flaky),
            ]
        );
    }

    #[test]
    fn unknown_forms_are_refused() {
        assert!(parse("['system == plan9', {").is_err());
        assert!(parse("[ALWAYS, {\n'a': [MAYBE],").is_err());
        assert!(parse("[ALWAYS, {\n'a*b': [FAIL],").is_err());
        assert!(parse("'a': [FAIL],").is_err());
        assert!(parse("[ALWAYS, {\nsomething else").is_err());
    }
}
