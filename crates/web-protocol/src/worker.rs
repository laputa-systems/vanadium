//! Dedicated workers have their own confined channel. Script URLs and
//! network policy come from the browser. Only peers of the same origin
//! may exchange the engine's opaque environment and structured clone data.

use crate::{Error, MAX_SCRIPT, attachment, validate_relative_url};

/// Maximum inline bytes of one structured clone, without descriptors.
pub const MAX_WORKER_MESSAGE: usize = 4096;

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
        /// Script-visible worker name, also used as the inspector title.
        name: String,
        /// Engine snapshot without descriptors.
        environment: Vec<u8>,
    },
    /// One complete serialized message.
    Message(Vec<u8>),
    /// Discard this worker and its queued work.
    Terminate,
}

/// Browser commands for a document or its dedicated worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerEvent {
    /// First command after identity setup on a new worker channel. The only attachment is
    /// the browser-fetched script. A document must reject this command.
    Run {
        /// Browser-approved address, verified by the worker against its environment.
        address: String,
        /// Script-visible name from the owning document.
        name: String,
        /// Snapshot supplied by the creating document.
        environment: Vec<u8>,
        /// Length of the sealed UTF-8 source in bytes.
        bytes: u32,
    },
    /// A structured clone for this endpoint's implicit message port.
    Message(Vec<u8>),
    /// The worker has closed.
    Closed,
    /// The worker could not be started or stopped unexpectedly.
    Failed,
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
            Self::Start { reference, name, environment } => {
                validate_relative_url(reference)?;
                check_setup(reference, environment, name.len() + 4)
            }
            Self::Message(bytes) => check_message(bytes),
            Self::Terminate => Ok(()),
        }
    }
}

impl WorkerEvent {
    pub(super) fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Run { address, name, environment, bytes } => {
                check_setup(address, environment, name.len() + 8)?;
                attachment(*bytes, MAX_SCRIPT)
            }
            Self::Message(bytes) => check_message(bytes).map(|()| None),
            Self::Closed | Self::Failed => Ok(None),
        }
    }
}
