use std::path::{Path, PathBuf};
use std::process::Command;

/// Paths of one checkout. `shared` is the scratch directory of the primary checkout, which holds
/// the pinned sources for every worktree.
pub struct Layout {
    pub root: PathBuf,
    pub shared: PathBuf,
}

impl Layout {
    pub fn discover() -> Result<Self, String> {
        let here = Path::new(".");
        let root = PathBuf::from(git(here, &["rev-parse", "--show-toplevel"])?);
        let common = PathBuf::from(git(here, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?);
        let primary = common.parent().ok_or("the Git directory has no parent")?;
        Ok(Self { shared: primary.join(".work"), root })
    }

    pub fn table(&self, name: &str) -> PathBuf {
        self.root.join("conformance").join(name)
    }

    pub fn source(&self, name: &str) -> PathBuf {
        self.shared.join("src").join(name)
    }

    pub fn scratch(&self) -> PathBuf {
        self.root.join(".work/tmp")
    }

    pub fn engine(&self) -> PathBuf {
        let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| self.root.join("target"), PathBuf::from);
        target.join("debug/vsh")
    }
}

/// Trimmed standard output of a Git command that must succeed.
pub fn git(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("git").arg("-C").arg(directory).args(arguments).output();
    let output = output.map_err(|error| format!("git: {error}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git {}: {}", arguments.join(" "), message.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
}

pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let describe = |error| format!("{}: {error}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(describe)?;
    }
    let partial = path.with_extension(format!("partial-{}", std::process::id()));
    std::fs::write(&partial, text).map_err(describe)?;
    std::fs::rename(&partial, path).map_err(describe)
}

/// The rows of a tab-separated table with exactly `N` columns. Lines that start with `#` are comments.
pub fn rows<const N: usize>(path: &Path) -> Result<Vec<[String; N]>, String> {
    let text = read(path)?;
    let mut rows = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
        let row = cells.try_into().map_err(|cells: Vec<String>| {
            format!("{}:{}: {} columns, expected {N}", path.display(), index + 1, cells.len())
        })?;
        rows.push(row);
    }
    Ok(rows)
}

/// Whether `path` is `selector` or lies in the directory `selector`. A selector that ends with `*`
/// covers every path that starts with the rest.
pub fn covers(selector: &str, path: &str) -> bool {
    if let Some(prefix) = selector.strip_suffix('*') {
        return path.starts_with(prefix);
    }
    let selector = selector.trim_end_matches('/');
    path.strip_prefix(selector).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Compares every pinned tree with its row in sources.tsv, including edited and added files.
pub fn verify_sources(layout: &Layout) -> Result<(), String> {
    for [name, _, commit, _] in rows::<4>(&layout.root.join("sources.tsv"))? {
        let tree = layout.source(&name);
        if !tree.join(".git").exists() {
            return Err(format!("{name} is missing; run make sources"));
        }
        if git(&tree, &["rev-parse", "HEAD"])? != commit {
            return Err(format!("{name} is not at its pin; run make sources"));
        }
        let changes = git(&tree, &["status", "--porcelain", "--ignored"])?;
        if let Some(first) = changes.lines().next() {
            return Err(format!("the pinned {name} tree was edited ({}); run make sources-reset", first.trim()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::covers;

    #[test]
    fn a_selector_covers_whole_path_components_only() {
        assert!(covers("built-ins/Map", "built-ins/Map/length.js"));
        assert!(covers("built-ins/Map/", "built-ins/Map/length.js"));
        assert!(covers("a.rs", "a.rs"));
        assert!(!covers("built-ins/Map", "built-ins/MapIteratorPrototype/next.js"));
        assert!(!covers("a.rs", "a.rs.orig"));
        assert!(covers("src/array-*", "src/array-map.tq"));
        assert!(!covers("src/array-*", "src/array.tq"));
    }
}
