//! Workers have their own confined channel. Script URLs and
//! network policy come from the browser. Only peers of the same origin
//! may exchange the engine's opaque environment and structured clone data.

use std::num::NonZeroU32;
use crate::{Error, MAX_SCRIPT, WorldSlot, attachment, validate_relative_url};

/// The file name is a key in the installed package snapshot. A function
/// is JavaScript source supplied by that package's own worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionScript {
    /// Top frame, in the package's isolated world.
    File(String),
    /// All authorized frames, each in its own isolated world.
    AllFramesFile(String),
    /// Top frame, in the page's ordinary world.
    MainFile(String),
    /// Top frame, in the package's isolated world.
    Function(String),
}

/// An installed worker operation on one browser tab.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionAction {
    GetTab,
    GetTitle,
    SetTitle(String),
    GetBadgeText,
    SetBadgeText(String),
    GetBadgeBackground,
    SetBadgeBackground([u8; 4]),
}

/// A browser-issued document UUID. Reopening a document changes its ID.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientId(String);

impl ClientId {
    pub fn as_str(&self) -> &str { &self.0 }
}

impl TryFrom<String> for ClientId {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Error> {
        if value.len() != 36 || !value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }
        }) {
            return Err(Error::InvalidWorker);
        }
        Ok(Self(value))
    }
}

/// A live offscreen window exposed to its package's service worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OffscreenClient {
    pub document: ClientId,
    pub url: String,
}

pub(super) fn check_extension_address(url: &str) -> Result<(), Error> {
    let Some((package, path)) = url.strip_prefix("chrome-extension://").and_then(|s| s.split_once('/'))
        else { return Err(Error::InvalidWorker); };
    if url.len() > MAX_WORKER_MESSAGE || package.len() != 32 || !package.bytes().all(|b| (b'a'..=b'p').contains(&b))
        || path.is_empty() || path.contains(['#', '?', '\\']) || path.chars().any(char::is_control)
    {
        return Err(Error::InvalidWorker);
    }
    Ok(())
}

/// A single filename proposed by an extension, never a filesystem path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadName(String);

impl DownloadName {
    pub fn as_str(&self) -> &str { &self.0 }
    pub fn into_string(self) -> String { self.0 }
}

impl TryFrom<String> for DownloadName {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Error> {
        crate::validate_filename(&value)?;
        Ok(Self(value))
    }
}

/// A basic notification from an installed worker. The host checks that
/// the icon belongs to the caller's manifest before presenting the text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasicNotification {
    pub title: String,
    pub message: String,
    pub icon_url: String,
}

impl BasicNotification {
    pub(super) fn check(&self) -> Result<(), Error> {
        check_extension_address(&self.icon_url)?;
        for line in [&self.title, &self.message] {
            if line.trim().is_empty() || line.chars().any(char::is_control) {
                return Err(Error::InvalidWorker);
            }
        }
        if self.title.len() > 128 || self.message.len() > 1024
            || self.icon_url.len() + self.title.len() + self.message.len() + 2 > MAX_WORKER_MESSAGE
        {
            return Err(Error::PacketTooLarge);
        }
        Ok(())
    }
}

/// Commands from a service worker for its package's single offscreen document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OffscreenRequest {
    Contexts,
    Create(String),
    Close,
    Download { address: String, filename: DownloadName },
}

/// Maximum length in bytes of a browser-delivered extension command name.
pub const MAX_EXTENSION_COMMAND_NAME: usize = 64;

pub(super) fn check_extension_command_name(name: &str) -> Result<(), Error> {
    if name.len() > MAX_EXTENSION_COMMAND_NAME { return Err(Error::PacketTooLarge); }
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return Err(Error::InvalidWorker);
    }
    Ok(())
}

/// Operations on the browser's tab strip from a live installed worker.
/// Only the browser knows the worker's package and the tabs it can see.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionTabs {
    Query,
    OpenPage(String),
    Activate(NonZeroU32),
    FocusWindow(NonZeroU32),
}

/// Operation on one HTTPS match pattern declared optional by the package.
/// Only the browser can authorize a caller or change a grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtensionHostAction {
    Contains,
    Request,
    Remove,
}

/// A request or reply, or one step in a named port's lifetime. The browser
/// assigns the worker's serial and authenticates the document's world slot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionPayload {
    /// A single JSON value. An empty reply closes the request without a value.
    Message(String),
    /// Look up a browser-owned alarm by its nonempty UTF-8 name. Worker only.
    /// The browser must authenticate the worker channel; a zero slot alone
    /// also describes package pages and does not establish worker authority.
    AlarmGet(String),
    /// A package document or worker asks the browser about an optional host.
    /// A consent request requires a live package document and browser-owned input.
    HostPermission { action: ExtensionHostAction, pattern: String },
    /// Create or replace a browser-owned alarm. Worker only; zero period is one-shot.
    AlarmCreate { name: String, delay_ms: u32, period_ms: u32 },
    /// An isolated script asks the user to copy plain text in the active window.
    WriteClipboard(String),
    /// A worker asks the browser to contact this package's extension documents.
    Broadcast(String),
    /// The addressed document replies using its browser-supplied delivery number.
    DocumentReply(String),
    /// The worker dispatched the message but no listener supplied a response.
    Unanswered,
    /// A UTF-8 name, possibly empty.
    Connect(String),
    /// A single JSON value on an established port.
    Post(String),
    Disconnect,
}

impl ExtensionPayload {
    pub fn text(&self) -> &str {
        match self {
            Self::Message(text) | Self::Connect(text) | Self::Post(text)
                | Self::Broadcast(text) | Self::DocumentReply(text) | Self::WriteClipboard(text) => text,
            Self::AlarmGet(name) | Self::AlarmCreate { name, .. } => name,
            Self::HostPermission { pattern, .. } => pattern,
            Self::Disconnect | Self::Unanswered => "",
        }
    }

    pub(super) fn check(&self) -> Result<(), Error> {
        if self.text().len() > MAX_WORKER_MESSAGE { return Err(Error::PacketTooLarge); }
        if let Self::WriteClipboard(text) = self
            && (text.is_empty() || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
        {
            return Err(Error::InvalidWorker);
        }
        if matches!(self, Self::Post(text) | Self::Broadcast(text) if text.is_empty()) { return Err(Error::InvalidWorker); }
        match self {
            Self::HostPermission { pattern, .. } => {
                let host = pattern.strip_prefix("https://").and_then(|s| s.strip_suffix("/*")).ok_or(Error::InvalidWorker)?;
                if host != "*" && (host.len() > 253 || host.split('.').any(|label|
                    label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
                        || !label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')))
                {
                    return Err(Error::InvalidWorker);
                }
            }
            Self::AlarmGet(name) => check_alarm_name(name)?,
            Self::AlarmCreate { name, delay_ms, period_ms } => {
                check_alarm_name(name)?;
                if *delay_ms < MIN_ALARM_DELAY_MS { return Err(Error::InvalidWorker); }
                check_alarm_period(*period_ms)?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Browser-owned identity of a top-level website calling an installed worker.
/// This pair comes from the committed tab, separately from the caller's payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebsiteSender {
    pub tab: NonZeroU32,
    pub url: String,
}

impl WebsiteSender {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.tab.get() > i32::MAX as u32 || self.url.chars().any(char::is_control)
            || !(self.url.starts_with("http://") || self.url.starts_with("https://"))
        {
            return Err(Error::InvalidWorker);
        }
        if self.url.len() > crate::MAX_EXTENSION_URL { return Err(Error::PacketTooLarge); }
        Ok(())
    }
}

/// Serial numbers are local to one slot and cannot be reused for a second port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionMessage {
    pub slot: Option<WorldSlot>,
    pub serial: NonZeroU32,
    pub payload: ExtensionPayload,
}

/// Leave room for six-byte JSON escapes in the 4096-byte event record.
pub const MAX_ALARM_NAME: usize = 512;
/// Minimum alarm delay and repeating period, in milliseconds.
pub const MIN_ALARM_DELAY_MS: u32 = 30_000;

pub(super) fn check_alarm_name(name: &str) -> Result<(), Error> {
    if name.is_empty() { return Err(Error::InvalidWorker); }
    if name.len() > MAX_ALARM_NAME { return Err(Error::PacketTooLarge); }
    Ok(())
}

pub(super) fn check_alarm_period(period_ms: u32) -> Result<(), Error> {
    if period_ms != 0 && period_ms < MIN_ALARM_DELAY_MS { return Err(Error::InvalidWorker); }
    Ok(())
}

/// Maximum UTF-8 bytes of an installed worker's serialized function and arguments.
pub const MAX_EXTENSION_FUNCTION: usize = 8192;

/// Maximum inline bytes of one structured clone, without descriptors.
pub const MAX_WORKER_MESSAGE: usize = 4096;

/// The role is fixed before the process receives any input from the document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerKind {
    /// A classic dedicated worker with a script-visible name.
    Dedicated(String),
    /// A dedicated worker that links and executes a module graph.
    DedicatedModule(String),
    /// A classic service worker registered for the script directory.
    Service,
    /// A service worker whose initial module graph must be synchronous.
    ServiceModule,
}

impl WorkerKind {
    /// Both types of service worker need registration and scope checks.
    pub fn is_service(&self) -> bool {
        matches!(self, Self::Service | Self::ServiceModule)
    }

    /// Only module entries may fetch a static import graph.
    pub fn is_module(&self) -> bool {
        matches!(self, Self::DedicatedModule(_) | Self::ServiceModule)
    }

    fn extra(&self) -> usize {
        match self {
            Self::Dedicated(name) | Self::DedicatedModule(name) => 2 + name.len(),
            Self::Service | Self::ServiceModule => 0,
        }
    }
}

/// State reported by the service worker to its one client.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceState {
    /// The script loaded. The client can now see the installing worker.
    Installing,
    /// Both lifecycle events finished.
    Active {
        /// Whether the worker claimed the client during activation.
        claimed: bool,
    },
}

/// The document asks its browser to start or stop a worker. Messages can
/// originate in either the document or its worker. Serial numbers are
/// unique within a document, independent of command and request IDs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerAction {
    /// Resolve a path and query against the committed document. The
    /// environment snapshot is for the worker and grants no authority.
    Start {
        /// Absolute path with optional query.
        reference: String,
        /// The requested role.
        kind: WorkerKind,
        /// Engine snapshot without descriptors.
        environment: Vec<u8>,
    },
    /// A registration transition from a service worker.
    Registration(ServiceState),
    /// One complete serialized message.
    Message(Vec<u8>),
    /// Discard this worker and its queued work.
    Terminate,
}

/// How the browser ended a worker. The client maps script type rejection
/// to SecurityError for a pending service worker registration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerExit {
    /// The worker has closed.
    Closed,
    /// The worker could not be started or stopped unexpectedly.
    Failed,
    /// The script response lacked a JavaScript media type.
    InvalidScriptType,
}

/// Browser commands for a document or its worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerEvent {
    /// First command after identity setup on a new worker channel. The only attachment is
    /// the browser-fetched script. A document must reject this command.
    Run {
        /// Browser-approved address, verified by the worker against its environment.
        address: String,
        /// Role chosen by the browser.
        kind: WorkerKind,
        /// Snapshot supplied by the creating document.
        environment: Vec<u8>,
        /// Length of the sealed UTF-8 source in bytes.
        bytes: u32,
    },
    /// Browser-only module worker bootstrap. The sealed attachment contains
    /// the private API preload followed by the installed entry module.
    RunExtension { address: String, preload_bytes: u32, bytes: u32, allow_wasm: bool },
    /// A registration transition for the client.
    Registration(ServiceState),
    /// A structured clone for this endpoint's implicit message port.
    Message(Vec<u8>),
    /// Terminal event for this serial.
    Exit(WorkerExit),
}

fn check_setup(url: &str, environment: &[u8], extra: usize) -> Result<(), Error> {
    if url.is_empty() || url.chars().any(char::is_control) || environment.is_empty() {
        return Err(Error::InvalidWorker);
    }
    if url.len() + environment.len() + extra > MAX_WORKER_MESSAGE {
        return Err(Error::PacketTooLarge);
    }
    Ok(())
}

fn check_message(bytes: &[u8]) -> Result<(), Error> {
    if bytes.is_empty() || bytes.len() > MAX_WORKER_MESSAGE { return Err(Error::InvalidWorker); }
    Ok(())
}

impl WorkerAction {
    pub(super) fn check(&self) -> Result<(), Error> {
        match self {
            Self::Start { reference, kind, environment } => {
                validate_relative_url(reference)?;
                check_setup(reference, environment, kind.extra() + 2)
            }
            Self::Message(bytes) => check_message(bytes),
            Self::Terminate | Self::Registration(_) => Ok(()),
        }
    }
}

impl WorkerEvent {
    pub(super) fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Run { address, kind, environment, bytes } => {
                check_setup(address, environment, kind.extra() + 6)?;
                attachment(*bytes, MAX_SCRIPT)
            }
            Self::RunExtension { address, preload_bytes, bytes, .. } => {
                if !address.starts_with("chrome-extension://") || address.chars().any(char::is_control)
                    || address.len() + 10 > MAX_WORKER_MESSAGE || *preload_bytes == 0 || preload_bytes >= bytes
                {
                    return Err(Error::InvalidWorker);
                }
                attachment(*bytes, MAX_SCRIPT)
            }
            Self::Message(bytes) => check_message(bytes).map(|()| None),
            Self::Registration(_) | Self::Exit(_) => Ok(None),
        }
    }
}
