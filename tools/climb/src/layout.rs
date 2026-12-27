use std::io::Write as _;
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
        self.root.join("target/debug/vsh")
    }
}

/// Trimmed standard output of a Git command that must succeed.
pub fn git(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    if shell_interrupt::interrupted() {
        return Err("interrupted before invoking git".into());
    }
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
    let partial = stage(path, text)?;
    std::fs::rename(&partial, path).map_err(|error| {
        let _ = std::fs::remove_file(&partial);
        format!("{}: {error}", path.display())
    })
}

pub(crate) fn stage(path: &Path, text: &str) -> Result<PathBuf, String> {
    let describe = |error: std::io::Error| format!("{}: {error}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(describe)?;
    }
    let mut slot = 0u64;
    loop {
        let partial = path.with_extension(format!("partial-{}-{slot}", std::process::id()));
        match std::fs::File::create_new(&partial) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(text.as_bytes()) {
                    let _ = std::fs::remove_file(&partial);
                    return Err(describe(error));
                }
                return Ok(partial);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => slot += 1,
            Err(error) => return Err(describe(error)),
        }
    }
}

/// Every file below `root/inside`, as sorted paths relative to `root`.
pub fn files(root: &Path, inside: &str) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut open = vec![inside.to_owned()];
    while let Some(inside) = open.pop() {
        let directory = root.join(&inside);
        let describe = |error| format!("{}: {error}", directory.display());
        for entry in std::fs::read_dir(&directory).map_err(describe)? {
            let entry = entry.map_err(describe)?;
            let name = entry.file_name().into_string().map_err(|name| format!("{} is not UTF-8", name.display()))?;
            let path = if inside.is_empty() { name } else { format!("{inside}/{name}") };
            if entry.file_type().map_err(describe)?.is_dir() {
                open.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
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
    use super::{covers, stage, write};

    #[test]
    fn readers_and_publishers_keep_private_files_even_with_the_same_pid() {
        let path = std::env::temp_dir().join(format!("climb-stage-{}", crate::runner::nonce()));
        let pending = stage(&path, "reader").unwrap();
        write(&path, "publisher").unwrap();
        assert_eq!(std::fs::read_to_string(&pending).unwrap(), "reader");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "publisher");
        std::fs::remove_file(pending).unwrap();
        std::fs::remove_file(path).unwrap();
    }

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
