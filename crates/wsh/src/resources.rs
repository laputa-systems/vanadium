use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, Mode, OFlags, openat};
use web_page::Error;

const MAX_PATH: usize = 4096;
const MAX_FILE: u64 = web_page::MAX_RESOURCE_BYTES as u64;

pub struct Files {
    root: File,
    bytes_left: u64,
    requests_left: usize,
}

impl Files {
    pub fn open(root: &Path) -> Result<Self, Error> {
        let root = open_path(CWD, &root.canonicalize().map_err(|_| Error::Failed("cannot resolve root"))?)
            .map_err(|_| Error::Failed("cannot open root"))?;
        if !root.metadata().is_ok_and(|m| m.is_dir()) { return Err(Error::Failed("root is not a directory")); }
        Ok(Self { root, bytes_left: web_page::MAX_PAGE_BYTES as u64, requests_left: web_page::MAX_REQUESTS })
    }

    pub fn request(&mut self) -> Result<(), Error> {
        self.requests_left = self.requests_left.checked_sub(1).ok_or(Error::Failed("resource count limit"))?;
        Ok(())
    }

    pub fn charge(&mut self, size: usize) -> Result<(), Error> {
        if size as u64 > MAX_FILE.min(self.bytes_left) { return Err(Error::Failed("resource size limit")); }
        self.bytes_left -= size as u64;
        Ok(())
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, Error> {
        crate::checkpoint()?;
        let file = self.regular_file(path).map_err(|_| Error::Unavailable(path.to_owned()))?;
        let limit = MAX_FILE.min(self.bytes_left);
        let bytes = bounded_read(file, limit, path, "resource size limit")?;
        self.charge(bytes.len())?;
        Ok(bytes)
    }

    fn regular_file(&self, path: &str) -> io::Result<File> {
        let root = descriptor(&self.root);
        let resolved = fs::canonicalize(root.join(path.trim_start_matches('/')))?;
        let relative = resolved.strip_prefix(root.canonicalize()?)
            .map_err(|_| io::ErrorKind::PermissionDenied)?;
        let mut current = self.root.try_clone()?;
        for component in relative.iter() {
            current = open_path(&current, Path::new(component))?;
            if current.metadata()?.is_symlink() { return Err(io::ErrorKind::PermissionDenied.into()); }
        }
        if !current.metadata()?.is_file() { return Err(io::ErrorKind::InvalidInput.into()); }
        File::open(descriptor(&current))
    }
}

fn bounded_read(file: File, limit: u64, label: &str, too_large: &'static str) -> Result<Vec<u8>, Error> {
    let mut input = file.take(limit + 1);
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        crate::checkpoint()?;
        let count = input.read(&mut chunk).map_err(|_| Error::Unavailable(label.to_owned()))?;
        if count == 0 { return Ok(bytes); }
        if input.limit() == 0 { return Err(Error::Failed(too_large)); }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

// This path comes only from the operator. Walk it independently of the
// resource root and reject symlinks before following any further components.
pub fn read_font(path: &Path) -> Result<Vec<u8>, Error> {
    const LIMIT: u64 = 16 << 20;
    const TOO_LARGE: &str = "--font exceeds 16 MiB";
    let unavailable = |_| Error::Unavailable(format!("--font={path:?}"));
    let raw = path.as_os_str().as_bytes();
    if raw.ends_with(b"/") || raw.ends_with(b"/.") {
        return Err(Error::Failed("--font requires a regular file"));
    }
    crate::checkpoint()?;
    let mut current = open_path(CWD, Path::new(".")).map_err(unavailable)?;
    for component in path.components() {
        crate::checkpoint()?;
        current = open_path(&current, component.as_ref()).map_err(unavailable)?;
        if current.metadata().map_err(unavailable)?.is_symlink() {
            return Err(Error::Failed("--font does not allow symlinks"));
        }
    }
    let metadata = current.metadata().map_err(unavailable)?;
    if !metadata.is_file() { return Err(Error::Failed("--font requires a regular file")); }
    if metadata.len() > LIMIT { return Err(Error::Failed(TOO_LARGE)); }
    let file = File::open(descriptor(&current)).map_err(unavailable)?;
    bounded_read(file, LIMIT, "--font", TOO_LARGE)
}

// Linux O_PATH | O_NOFOLLOW pins each component before inspecting it, without
// activating FIFOs or devices. Reopen only the pinned regular file for reading.
// OpenOptions::custom_flags masks O_ACCMODE, which includes O_PATH on musl.
fn open_path(dir: impl AsFd, path: &Path) -> io::Result<File> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(openat(dir, path, flags, Mode::empty())?))
}

fn descriptor(file: &File) -> PathBuf { PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd())) }

pub fn document(path: &str) -> Option<String> {
    if path.is_empty() || path.starts_with('/') || path.contains(['?', '#']) { return None; }
    resolve("/", path).ok()
}

pub fn resolve(base: &str, reference: &str) -> Result<String, Error> {
    let denied = Error::Failed("invalid resource path");
    if base.len() > MAX_PATH || reference.len() > MAX_PATH || !base.starts_with('/')
        || base.starts_with("//") || base.contains('\\') || base.chars().any(char::is_control)
        || base.split('/').any(|s| matches!(s, "." | "..")) {
        return Err(denied);
    }
    let path = reference.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("//") || path.split('/').next().is_some_and(|s| s.contains(':')) {
        return Err(denied);
    }
    if path.is_empty() { return Ok(base.to_owned()); }
    let mut resolved = if path.starts_with('/') { String::new() }
        else { base.rsplit_once('/').map_or(String::new(), |(parent, _)| parent.to_owned()) };
    let mut segments = path.split('/').peekable();
    while let Some(segment) = segments.next() {
        let mut bytes = segment.bytes();
        let mut decoded = Vec::new();
        while let Some(b) = bytes.next() {
            let byte = if b == b'%' {
                let mut digit = || bytes.next().and_then(|d| (d as char).to_digit(16)).ok_or_else(|| denied.clone());
                (digit()? * 16 + digit()?) as u8
            } else { b };
            if byte == b'/' || byte == b'\\' || byte.is_ascii_control() { return Err(denied); }
            decoded.push(byte);
        }
        match std::str::from_utf8(&decoded).map_err(|_| denied.clone())? {
            "" | "." | ".." if segments.peek().is_none() => return Err(denied),
            "" | "." => {}
            ".." => {
                let slash = resolved.rfind('/').ok_or_else(|| denied.clone())?;
                resolved.truncate(slash);
            }
            component => {
                resolved.push('/');
                resolved.push_str(component);
            }
        }
    }
    if resolved.is_empty() || resolved.len() > MAX_PATH { return Err(denied); }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspecting_a_path_does_not_open_it_for_reading() {
        let mut pinned = open_path(CWD, Path::new("Cargo.toml")).unwrap();
        assert!(pinned.metadata().unwrap().is_file());
        assert!(pinned.read(&mut [0]).is_err());
        assert_eq!(File::open(descriptor(&pinned)).unwrap().read(&mut [0]).unwrap(), 1);
    }

    #[test]
    fn cumulative_limits_apply_across_requests() {
        let mut files = Files::open(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        files.bytes_left = fs::metadata(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap().len();
        files.requests_left = 2;
        files.request().unwrap();
        assert!(!files.read("/Cargo.toml").unwrap().is_empty());
        files.request().unwrap();
        assert_eq!(files.read("/Cargo.toml"), Err(Error::Failed("resource size limit")));
        assert_eq!(files.request(), Err(Error::Failed("resource count limit")));
    }

    #[test]
    fn form_bytes_share_the_resource_budget_in_both_directions() {
        let mut files = Files::open(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        files.bytes_left = 9;
        assert_eq!(crate::form::echo(&mut files, &[0xff]).unwrap(), "\\xff");
        assert_eq!(files.bytes_left, 4);
        assert!(matches!(crate::form::echo(&mut files, &[0]), Err(Error::Failed(_))));
        assert_eq!(files.bytes_left, 3);
    }
}
