//! A single page receives its input and publishes one complete answer through the embedder.
//!
//! Pass decoded paths and raw document bytes to [`run`]. Keep resource resolution
//! and output policies in [`Host`]. A failure invalidates the entire answer.

use std::fmt;

/// Dimensions in CSS pixels and device pixels per CSS pixel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
}

/// Select a rendering answer or run scripts until completion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    Dom,
    Layout,
    Pixels,
    /// Complete with [`Answer::Completed`] after all host messages.
    Run,
}

/// The input remains borrowed for the duration of one evaluation.
#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    /// Decoded origin-relative path with a leading slash.
    pub path: &'a str,
    pub bytes: &'a [u8],
    pub viewport: Viewport,
    pub request: Request,
}

/// A resolved resource and its content, owned by the caller of [`Host::load`].
#[derive(Debug)]
pub struct Resource<T> {
    /// Use this decoded path as the base of nested requests.
    pub path: String,
    pub source: Source<T>,
}

/// A form navigation to a `text/plain; charset=UTF-8` document.
#[derive(Debug, PartialEq, Eq)]
pub struct FormResponse {
    /// Resolved, decoded origin-relative path of the navigation.
    pub path: String,
    /// Display verbatim as text, even when it contains markup.
    pub text: String,
}

/// Only the host can supply an injected script with a private binding.
#[derive(Debug)]
pub enum Source<T> {
    Bytes(T),
    /// Run with a private lexical `publish(label, number, text)` binding.
    /// Keep this binding off the page global.
    HostScript(&'static str),
}

/// One layout box in CSS pixels. Coordinates may be negative, dimensions may not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutBox {
    pub node: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One complete result matching the original [`Request`].
#[derive(Clone, Copy, Debug)]
pub enum Answer<'a> {
    /// Serialized HTML in UTF-8.
    Dom(&'a str),
    /// Viewport-relative CSS coordinates, in tree order.
    Layout(&'a [LayoutBox]),
    /// Straight RGBA over white at the requested dimensions, in row-major order.
    Pixels(&'a [u8]),
    /// All host messages have been delivered.
    Completed,
}

/// Page and host failures are distinct from missing engine features.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable(String),
    Failed(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(path) => write!(f, "unavailable resource {path:?}"),
            Self::Failed(reason) => f.write_str(reason),
            Self::Unsupported(name) => write!(f, "unsupported {name}"),
        }
    }
}

impl std::error::Error for Error {}

/// The embedder owns all resource bytes and result sinks.
pub trait Host {
    type Bytes: AsRef<[u8]>;

    /// Resolve a reference against the decoded path of its requesting resource.
    ///
    /// # Errors
    /// Returns an error for unavailable or denied resources.
    fn load(&mut self, base: &str, reference: &str) -> Result<Resource<Self::Bytes>, Error>;

    /// Resolve the form action against the decoded document path and POST
    /// the exact bytes serialized by the page, regardless of form encoding.
    ///
    /// # Errors
    /// Returns an error for unsupported submissions, unavailable destinations,
    /// invalid requests, resource limits and interrupted navigation.
    fn submit_form(&mut self, base: &str, action: &str, body: &[u8]) -> Result<FormResponse, Error>;

    /// Forward a host script message, preserving lone UTF-16 surrogates.
    /// The script binding rejects wrong types and numbers outside the exact u32 range.
    /// # Errors
    /// Returns an error if the host rejects the message.
    fn publish(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error>;

    /// Deliver the requested answer once, after evaluation is complete.
    /// # Errors
    /// The host can reject malformed, incomplete or oversized answers.
    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error>;
}

/// Evaluate one document, propagating any host failure.
///
/// # Errors
/// Returns [`Error::Unsupported`] until document rendering is available.
pub fn run(_document: Document<'_>, _host: &mut impl Host) -> Result<(), Error> {
    Err(Error::Unsupported("page rendering"))
}
