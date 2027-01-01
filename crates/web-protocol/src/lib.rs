//! Page lifecycle and parser resource messages on a one-packet-per-message transport.
//!
//! Both VP peers run the same executable and upgrade in lockstep. The version
//! byte identifies the packet layout. There is no feature negotiation or
//! support for mixed builds. Unknown tags and failure codes are errors.
//!
//! The transport must reject truncated packets and unexpected ancillary data.
//! An attachment length of `Some(n)` requires exactly one sealed attachment
//! of that size, including when n is zero. The transport verifies the seals,
//! length and contents separately. Packets contain no handles or inline attachment bytes.
//! The browser retains outstanding requests and consumes each exactly once.
//!
//! ```
//! use std::num::NonZeroU64;
//! use web_protocol::{FromPage, ToPage};
//!
//! let request = ToPage::Render { id: NonZeroU64::MIN, width: 800, height: 600 };
//! let received = ToPage::decode(&request.encode()?)?;
//! let reply = FromPage::Frame { id: received.id(), width: 800, height: 600 };
//! let decoded = FromPage::decode(&reply.encode()?)?;
//! decoded.validate_reply(&request)?;
//! assert_eq!(decoded.attachment_len()?, Some(1_920_000));
//! # Ok::<(), web_protocol::Error>(())
//! ```
//!
//! # Installation before commit
//!
//! The browser may send [ToPage::Preload] before [ToPage::Commit]. The
//! receiver must reject installation once commit starts. It enforces at
//! most [MAX_PRELOADS] scripts and [MAX_SCRIPT] bytes in total, counting
//! empty scripts toward the script limit. Each request supplies one sealed
//! [Utf16::Script] attachment. [FromPage::Prepared] acknowledges installation
//! only. The page runs accepted scripts in order on the empty document at
//! commit. The codec checks each packet independently of this phase and budget.
//!
//! [ToPage::SetAddress] supplies the browser's serialized URL for scripts.
//! [ToPage::SetRelayedAddress] carries the HTTP origin accepted through the browser's relay.
//! [ToPage::SetAddressWithReferrer] also installs the browser's filtered
//! referrer for a script navigation, before any document-start script.
//! The receiver must reject it once commit starts. The browser retains
//! authority over resource requests and cookies. The [ToPage::Commit] path
//! remains origin-relative and independent of this address.
//!
//! # DOM observation
//!
//! [ToPage::ObserveChanges] starts or resets one stream for the live
//! document. Its snapshot replaces the previous baseline. A plain
//! [ToPage::Snapshot] leaves observation unchanged. Drain after each
//! script turn, including event delivery. Apply [Changes::Batch] in
//! order, checking each key, node kind, parent and sibling against the
//! preceding state. On overflow or any loss of synchronization invalidate
//! stale bindings before accepting further commands. A fresh observation
//! establishes a new baseline. Discard the stream on document replacement.
//!
//! # Isolated worlds
//!
//! The browser may reserve a [WorldSlot] at commit with [ToPage::PreloadWorld].
//! After commit it selects unused numbers for [ToPage::CreateWorld] or
//! [ToPage::InstallExtension]. Only the browser associates an extension
//! with a slot. Keep these worlds separate from inspector worlds. The receiver
//! tracks creation for the live document, rejects duplicate creation and
//! evaluation in absent slots, and discards slots with the document. The
//! codec only checks the number and request pairing. Use a distinct request
//! ID for every evaluation, since results carry no slot. The browser owns
//! name lookup, execution context IDs and permission decisions.
//!
//! # Synchronous storage
//!
//! [FromPage::LocalStorage], [FromPage::SessionStorage], [FromPage::ReadExtensionSetting] and
//! [FromPage::WriteExtensionSettings] share
//! the pending script turn's ID, serial and operation budget. Before
//! allocating attachment buffers or touching storage, the browser checks
//! [FromPage::validate_storage], verifies any sealed attachment against
//! [FromPage::attachment_len] and checks access for the current document.
//! It selects the storage area and key order and applies quota atomically.
//! [ToPage::StorageResult] completes only that exchange. The page checks
//! [ToPage::validate_storage_reply] before accepting the result.
//!
//! # Resources requested during document loading
//!
//! Only a pending [ToPage::Commit] can receive a [FromPage::Fetch]. The
//! browser verifies the next serial before resolving the reference against
//! its own document URL and applying policy and budgets. While a fetch is
//! pending, the page waits for exactly one matching [ToPage::Fetched] or
//! [ToPage::FetchFailed]. No other operation may interleave. The browser
//! advances the serial without wrapping and resumes waiting on the original
//! commit. Only a final [FromPage::Loaded] or [FromPage::Failed] consumes it.
//!
//! The pending [Destination] determines how to consume the sealed body.
//! A stylesheet, classic script or child HTML document carries UTF-8.
//! Child documents share the [MAX_HTML] limit. An image carries encoded
//! bytes. The browser checks the response type before transferring them.
//!
//! The validators check pairs of messages. The embedder owns the pending
//! state and rejects messages after completion, even if their IDs match.
//!
//! ```
//! use std::num::{NonZeroU32, NonZeroU64};
//! use web_protocol::{Destination, FromPage, ToPage};
//!
//! let id = NonZeroU64::MIN;
//! let commit = ToPage::Commit { id, path: "/index.html".into(), bytes: 32 };
//! let serial = NonZeroU32::MIN;
//! let fetch = FromPage::Fetch {
//!     id, serial, destination: Destination::Style, reference: "site.css".into(),
//! };
//! fetch.validate_fetch(&commit, serial)?;
//! let response = ToPage::Fetched { id, serial, path: "/site.css".into(), bytes: 40 };
//! response.validate_fetch_reply(&fetch)?;
//! assert_eq!(response.attachment_len()?, Some(40));
//! FromPage::Loaded { id, bytes: 76 }.validate_reply(&commit)?;
//! # Ok::<(), web_protocol::Error>(())
//! ```

mod address;
mod boxes;
mod changes;
mod cookie;
mod identity;
mod input;
mod request;
mod result;
mod scroll;
mod snapshot;
mod socket;
mod frame;
mod frame_tree;
mod handles;
mod worker;
mod storage;
mod utf16;
mod wire;
mod world;

#[doc(inline)]
pub use address::{MAX_ADDRESS, NavigationMode};
#[doc(inline)]
pub use boxes::{
    BoxModel, MAX_BOX_BYTES, MAX_BOX_COORDINATE, MAX_RECT_BYTES, MAX_RECTS, Rect,
    decode_boxes, decode_rects, encode_boxes, encode_rects,
};
#[doc(inline)]
pub use changes::{Change, Changes, MAX_CHANGES, MAX_CHANGE_ATTACHMENT, MAX_CHANGE_BYTES, decode_changes, encode_changes};
#[doc(inline)]
pub use cookie::{CookieFailure, MAX_COOKIE};
#[doc(inline)]
pub use identity::{Identity, IdentityError};
#[doc(inline)]
pub use input::{KeyboardInput, MAX_INSERT_TEXT, MouseAction, MouseInput, WheelInput};
#[doc(inline)]
pub use request::{PostType, RequestKind, RequestState, ResponseFormat};
#[doc(inline)]
pub use result::{
    InspectorValue, MAX_BIGINT_BYTES, MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES, ValueFailure,
    decode_value, encode_value,
};
#[doc(inline)]
pub use scroll::{MAX_SCROLL_EXTENT, ViewportMetrics};
pub use snapshot::{MAX_NODES, Node, NodeKind, decode_snapshot, encode_snapshot};
#[doc(inline)]
pub use socket::{MAX_SOCKET_MESSAGE, SocketAction, SocketClose, SocketEvent};
#[doc(inline)]
pub use handles::{CallArgument, CallMode, MAX_CALL_ARGUMENTS, MAX_OBJECTS, ObjectKind};
#[doc(inline)]
pub use frame_tree::{FrameDocument, LocalFrame, MAX_FRAME_NAME, MAX_LOCAL_FRAMES};
#[doc(inline)]
pub use frame::{FrameAction, FrameEvent, FrameLayer, FrameMessage, FrameViewport, MAX_FRAME_MESSAGE};
#[doc(inline)]
pub use worker::{BasicNotification, ClientId, DownloadName, ExtensionAction, ExtensionHostAction, ExtensionMessage, ExtensionPayload, ExtensionScript, ExtensionTabs, OffscreenClient, OffscreenRequest, WebsiteSender, MAX_ALARM_NAME, MAX_EXTENSION_COMMAND_NAME, MIN_ALARM_DELAY_MS, MAX_EXTENSION_FUNCTION, MAX_WORKER_MESSAGE, ServiceState, WorkerAction, WorkerEvent, WorkerExit, WorkerKind};
#[doc(inline)]
pub use storage::{LockCommand, LockMode, LockNotice, MAX_STORAGE_BYTES, MAX_STORAGE_KEYS, StorageRequest, StorageResult};
pub use utf16::Utf16;
#[doc(inline)]
pub use world::{MAX_WORLDS, WorldSlot};

use std::fmt;
use std::num::{NonZeroU32, NonZeroU64};

/// Maximum UTF-8 length of a decoded, origin-relative document path.
pub const MAX_PATH: usize = 4096;
/// Maximum UTF-8 length of an unresolved parser or asynchronous resource reference.
pub const MAX_REFERENCE: usize = 4096;
/// Maximum size in bytes of one sealed parser resource or asynchronous text response.
pub const MAX_RESOURCE: usize = 16 << 20;
/// Maximum sealed request body in bytes for a document POST.
pub const MAX_POST: usize = 1 << 20;
/// POST reserves space for the body length and media type in the existing request packet.
pub const MAX_POST_PATH: usize = MAX_REFERENCE - 5;
/// Maximum HTML attachment size in bytes.
pub const MAX_HTML: usize = 1 << 20;
/// Maximum serialized DOM attachment size in bytes.
pub const MAX_DOM: usize = 8 << 20;
/// Maximum number of scripts installed before one commit.
pub const MAX_PRELOADS: usize = 128;
/// Maximum bytes per classic script and across all preloads for one commit.
pub const MAX_SCRIPT: usize = 1 << 20;
/// Maximum UTF-16LE attachment size in bytes for titles and primitive strings.
pub const MAX_STRING: usize = 8 << 20;
/// Maximum selector attachment bytes. The page enforces its UTF-8 parser limit.
pub const MAX_SELECTOR: usize = 128 << 10;
/// Largest listener count representable as a signed DevTools integer.
pub const MAX_LISTENERS: u32 = i32::MAX as u32;
/// Reporting ceiling for heap bytes, including unused space in sparse pools.
/// The page's 32 MiB allocation charge limit is independent of this wire bound.
pub const MAX_HEAP_BYTES: u32 = 512 << 20;
/// Maximum area of a frame at scale one.
pub const MAX_PIXELS: usize = 2_097_152;
/// A page supplies ten milliseconds of 48 kHz signed 16-bit little-endian
/// stereo PCM, left sample first in each frame.
pub const AUDIO_BYTES: usize = 480 * 2 * 2;
/// Largest packet, including its header and excluding sealed attachments.
pub const MAX_PACKET: usize = wire::HEADER + identity::MAX_PAYLOAD;
const MAX_RESOURCE_PACKET: usize = wire::HEADER + 4 + 4 + 2 + MAX_PATH;
const _: () = assert!(wire::HEADER + 4 + AUDIO_BYTES <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 4 + 1 + 2 + MAX_REFERENCE <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 8 + 2 + MAX_SOCKET_MESSAGE <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 8 + 2 + MAX_WORKER_MESSAGE <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 1 + 4 + 2 + MAX_ALARM_NAME + 8 <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 2 + MAX_ALARM_NAME + 8 + 4 <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 8 + 2 + MAX_EXTENSION_FUNCTION <= MAX_PACKET);
const _: () = assert!(wire::HEADER + 8 + 2 + MAX_REFERENCE <= MAX_RESOURCE_PACKET);

const _: () = assert!(wire::HEADER + 1 + 2 + MAX_INSERT_TEXT <= MAX_RESOURCE_PACKET);
const _: () = assert!(wire::HEADER + 8 + 1 + 4 + 2 + MAX_POST_PATH <= MAX_RESOURCE_PACKET);
const MAX_BLOB_URL: usize = 2048;
const MAX_FILENAME: usize = 255;
/// Limit on a committed URL forwarded with a website message, in UTF-8 bytes.
pub const MAX_EXTENSION_URL: usize = 4096;
const _: () = assert!(wire::HEADER + 12 + MAX_EXTENSION_URL + MAX_WORKER_MESSAGE <= MAX_PACKET);
const _: () = assert!(wire::HEADER + 4 + 4 + 2 + MAX_FILENAME <= MAX_PACKET);
const _: () = assert!(wire::HEADER + 4 + 2 + MAX_BLOB_URL + 2 + MAX_FILENAME <= MAX_RESOURCE_PACKET);
const _: () = assert!(MAX_RESOURCE_PACKET <= MAX_PACKET);

/// An invalid packet, attachment, locally constructed message or request/reply pairing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    PacketTooLarge,
    Truncated,
    TrailingData,
    InvalidHeader,
    WrongDirection,
    UnknownTag(u8),
    ZeroId,
    ZeroSerial,
    UnknownDestination(u8),
    UnknownRequestState(u8),
    UnknownStorageRequest(u8),
    UnknownStorageResult(u8),
    InvalidStorageLength,
    InvalidReference,
    InvalidSocket,
    InvalidWorker,
    InvalidFrame,
    /// A function call or object reference failed structural validation.
    InvalidCall,
    InvalidChildImage,
    InvalidStatus,
    ZeroWakeDelay,
    InvalidCounters,
    InvalidHeapUsage,
    InvalidWorldSlot,
    InvalidIdentity(IdentityError),
    /// A locale or time zone cannot be sent to the page.
    InvalidEmulation,
    InvalidEvaluation,
    InvalidUtf8,
    InvalidPath,
    InvalidAddress,
    /// History traversal delta is zero or outside the supported range.
    InvalidHistoryDelta,
    InvalidNode,
    InvalidSnapshot,
    InvalidChanges,
    InvalidBigInt,
    InvalidValue,
    InvalidBoxes,
    InvalidMouseInput,
    InvalidWheelInput,
    /// Unrecognized key, phase or oversized insertion.
    InvalidKeyboardInput,
    AttachmentTooLarge,
    OddUtf16Length,
    UnknownPrimitive(u8),
    InvalidDimensions,
    InvalidPixel,
    InvalidViewport,
    UnknownFailure(u8),
    UnexpectedReply,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PacketTooLarge => "page packet exceeds the size limit",
            Self::Truncated => "truncated page packet",
            Self::TrailingData => "trailing data in page packet",
            Self::InvalidHeader => "invalid page protocol magic or version",
            Self::WrongDirection => "incorrect page message direction",
            Self::UnknownTag(tag) => return write!(f, "unknown page message tag {tag}"),
            Self::ZeroId => "zero request identifier",
            Self::ZeroSerial => "zero operation serial",
            Self::UnknownDestination(code) => return write!(f, "unknown fetch destination {code}"),
            Self::UnknownRequestState(code) => return write!(f, "unknown request state {code}"),
            Self::UnknownStorageRequest(code) => return write!(f, "unknown storage request {code}"),
            Self::UnknownStorageResult(code) => return write!(f, "unknown storage result {code}"),
            Self::InvalidStorageLength => "storage key count exceeds the limit",
            Self::InvalidReference => "invalid resource reference",
            Self::InvalidSocket => "invalid WebSocket action or event",
            Self::InvalidCall => "invalid inspector call or object reference",
            Self::InvalidFrame => "invalid remote frame record",
            Self::InvalidChildImage => "child image is the wrong size or not opaque",
            Self::InvalidWorker => "invalid worker action or event",
            Self::InvalidStatus => "invalid response status",
            Self::ZeroWakeDelay => "zero page wake delay",
            Self::InvalidCounters => "invalid document counters",
            Self::InvalidIdentity(error) => return error.fmt(f),
            Self::InvalidEmulation => "invalid locale or time zone",
            Self::InvalidEvaluation => "evaluation must precede its poll or cancellation",
            Self::InvalidHeapUsage => "invalid heap usage",
            Self::InvalidWorldSlot => "invalid isolated world slot",
            Self::InvalidUtf8 => "invalid UTF-8 in page data",
            Self::InvalidNode => "invalid document node number",
            Self::InvalidSnapshot => "invalid document snapshot",
            Self::InvalidChanges => "invalid document change stream",
            Self::InvalidBigInt => "invalid decimal BigInt attachment",
            Self::InvalidValue => "invalid inspector value",
            Self::InvalidBoxes => "invalid box geometry",
            Self::InvalidMouseInput => "invalid mouse input",
            Self::InvalidWheelInput => "invalid wheel input",
            Self::InvalidKeyboardInput => "invalid keyboard input",
            Self::InvalidPath => "invalid origin-relative document path",
            Self::InvalidAddress => "empty document address or control character",
            Self::InvalidHistoryDelta => "invalid fragment history traversal delta",
            Self::AttachmentTooLarge => "page attachment exceeds the size limit",
            Self::OddUtf16Length => "UTF-16 attachment has an odd byte length",
            Self::UnknownPrimitive(tag) => return write!(f, "unknown primitive tag {tag}"),
            Self::InvalidDimensions => "empty or oversized frame",
            Self::InvalidPixel => "pixel outside viewport",
            Self::InvalidViewport => "invalid viewport metrics or scroll offset",
            Self::UnknownFailure(code) => return write!(f, "unknown page failure code {code}"),
            Self::UnexpectedReply => "page reply does not match its request",
        })
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::InvalidIdentity(error) = self { Some(error) } else { None }
    }
}

/// A valid terminal answer reporting an unsuccessful operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Unsupported,
    Resource,
    Limit,
    Internal,
    /// A script threw during [ToPage::Execute] or evaluation failed without a representable thrown primitive.
    Exception,
    /// The page observed host cancellation and discarded the pending answer.
    Interrupted,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "unsupported page feature",
            Self::Resource => "page resource unavailable",
            Self::Limit => "page resource limit exceeded",
            Self::Internal => "internal page error",
            Self::Exception => "uncaught script exception",
            Self::Interrupted => "page execution interrupted",
        })
    }
}

impl std::error::Error for Failure {}

/// A returned or thrown script primitive.
///
/// Strings and BigInts travel separately. An empty string still requires a sealed attachment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Primitive {
    Undefined,
    Null,
    Boolean(bool),
    /// Raw IEEE 754 binary64 bits, preserving negative zero and NaN payloads.
    Number(u64),
    /// Byte count of one sealed UTF-16LE attachment.
    String { bytes: u32 },
    /// Byte count of one sealed decimal ASCII attachment validated by [`Self::bigint_text`].
    BigInt { bytes: u32 },
}

/// Parser resource consumers. The browser determines policy for each destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Destination {
    Style,
    ClassicScript,
    /// A binary resource using the original document's loading authority.
    Image,
    /// A child HTML document, bounded by the same limit as its parent.
    ChildDocument,
    /// A same-origin binary font loaded during document commit.
    Font,
}

/// A resource load cannot report a script exception or page cancellation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FetchFailure {
    Unsupported,
    Resource,
    Limit,
    Internal,
}

impl From<FetchFailure> for Failure {
    fn from(reason: FetchFailure) -> Self {
        match reason {
            FetchFailure::Unsupported => Self::Unsupported,
            FetchFailure::Resource => Self::Resource,
            FetchFailure::Limit => Self::Limit,
            FetchFailure::Internal => Self::Internal,
        }
    }
}

impl fmt::Display for FetchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Failure::from(*self).fmt(f) }
}

/// A top-level document transition or tab closure observed by the browser.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabEvent {
    Loading = 1,
    Complete = 2,
    Removed = 3,
}

/// Browser requests and replies to nested fetch, cookie and storage operations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToPage {
    /// One sealed HTML attachment. The UTF-8 path begins with a single slash.
    /// Control characters, backslashes, query and fragment delimiters, empty
    /// interior segments and dot segments are invalid. A final slash is allowed.
    /// Percent characters are literal. The receiver must not decode it again.
    Commit { id: NonZeroU64, path: String, bytes: u32 },
    /// Capture a complete viewport in CSS pixels at scale one.
    Render { id: NonZeroU64, width: u32, height: u32 },
    /// Paint a live viewport with the engine's fallback for failed images.
    /// Display pixels must never satisfy a screenshot request.
    Present { id: NonZeroU64, width: u32, height: u32 },
    /// Capture the whole document at its current scale-one layout viewport.
    ///
    /// Supply the expected content dimensions from [`FromPage::Viewport`].
    /// The page must reject changed extents before painting. Both dimension
    /// pairs independently satisfy [`MAX_PIXELS`]. The sealed [`FromPage::Frame`]
    /// or [`FromPage::Layer`] uses the content dimensions, which can exclude
    /// scrollbar space.
    Capture { id: NonZeroU64, width: u32, height: u32, content_width: u32, content_height: u32 },
    /// Inspect layout at this CSS viewport, subject to the same area limit as rendering.
    Boxes { id: NonZeroU64, width: u32, height: u32 },
    /// Query the current page offset and extents at this outer CSS viewport.
    Viewport { id: NonZeroU64, width: u32, height: u32 },
    /// Scroll to an absolute CSS pixel position, clamped by the page.
    Scroll { id: NonZeroU64, width: u32, height: u32, x: u32, y: u32 },
    /// Scroll to reveal an element identified by its nonzero node number.
    Reveal { id: NonZeroU64, width: u32, height: u32, node: u32 },
    /// Find the element at a CSS pixel inside the specified viewport.
    HitTest { id: NonZeroU64, width: u32, height: u32, x: u32, y: u32 },
    /// Inspect the fragments of one nonzero element at this CSS viewport.
    ClientRects { id: NonZeroU64, width: u32, height: u32, node: u32 },
    /// Query inspector fragments for an element or text node by current preorder number.
    ContentQuads { id: NonZeroU64, width: u32, height: u32, node: u32 },
    /// Query inspector bounds for an element or text node by current preorder number.
    InspectorBounds { id: NonZeroU64, width: u32, height: u32, node: u32 },
    /// Process mouse input against current layout at this CSS viewport.
    Mouse { id: NonZeroU64, width: u32, height: u32, input: MouseInput },
    /// Process wheel input at the current viewport without a button transition.
    Wheel { id: NonZeroU64, width: u32, height: u32, input: WheelInput },
    /// Deliver trusted keyboard input to the page's current focus.
    Keyboard { id: NonZeroU64, input: KeyboardInput },
    /// Read the focused selection for a browser-initiated plain text copy.
    CopySelection { id: NonZeroU64 },
    /// Stop the page and acknowledge with [FromPage::Stopped].
    Stop { id: NonZeroU64 },
    /// Evaluate a classic script supplied as one sealed UTF-16LE attachment.
    Evaluate { id: NonZeroU64, bytes: u32 },
    /// Like [ToPage::Evaluate], also accepting [FromPage::ByValue] and [FromPage::ValueError].
    EvaluateByValue { id: NonZeroU64, bytes: u32 },
    /// Evaluate once, retaining an object result under the request ID.
    Retain { id: NonZeroU64, bytes: u32 },
    /// Invoke a declaration on an earlier object or the default global.
    /// The attachment holds the UTF-16LE declaration followed by JSON arguments in order.
    CallFunction {
        id: NonZeroU64,
        receiver: Option<NonZeroU64>,
        declaration: u32,
        arguments: Vec<CallArgument>,
        mode: CallMode,
    },
    /// Drop an object rooted by an earlier request in this document.
    ReleaseObject { id: NonZeroU64, object: NonZeroU64 },
    /// Evaluate once by value. A pending Promise keeps this ID until settlement or cancellation.
    AwaitValue { id: NonZeroU64, bytes: u32 },
    /// Read a pending result without executing its source again.
    PollEvaluation { id: NonZeroU64, evaluation: NonZeroU64 },
    /// Release one pending evaluation in this page, without resolving the Promise itself.
    CancelEvaluation { id: NonZeroU64, evaluation: NonZeroU64 },
    /// Create an isolated world in a free slot of the live document without running page code.
    CreateWorld { id: NonZeroU64, slot: WorldSlot },
    /// Like [ToPage::Evaluate] in an existing isolated world.
    EvaluateWorld { id: NonZeroU64, slot: WorldSlot, bytes: u32 },
    /// Like [ToPage::EvaluateByValue] in an existing isolated world.
    EvaluateWorldByValue { id: NonZeroU64, slot: WorldSlot, bytes: u32 },
    /// Run the browser's first installer in an unused extension world.
    /// Expects [FromPage::WorldCreated]. Uses a [Utf16::Script] attachment.
    InstallExtension { id: NonZeroU64, slot: WorldSlot, bytes: u32 },
    /// Evaluate only in an existing extension world, returning by value.
    /// Shares the script attachment and Promise handling of [Self::AwaitValue].
    EvaluateExtension { id: NonZeroU64, slot: WorldSlot, bytes: u32 },
    /// Run a sealed [Utf16::Script] on the current document and discard its
    /// completion value. A normal return, including an object, requires
    /// [FromPage::Executed]. Report throws with [Failure::Exception].
    Execute { id: NonZeroU64, bytes: u32 },
    /// Read the live document title directly, without executing page code.
    Title { id: NonZeroU64 },
    /// Serialize the current document after any script mutations.
    Serialize { id: NonZeroU64 },
    /// Read computed accessibility nodes in tree order as a ByValue array.
    Accessibility { id: NonZeroU64 },
    /// Retain a light DOM snapshot node in the current document's main realm.
    ResolveNode { id: NonZeroU64, node: u32 },
    /// Read the live document tree in preorder. Node numbers are zero-based
    /// indices in this snapshot. The embedder must invalidate stale numbers.
    Snapshot { id: NonZeroU64 },
    /// List the current direct same-origin children in tree order.
    LocalFrames { id: NonZeroU64 },
    /// Start or reset observation and return [FromPage::Snapshot] for the baseline.
    ObserveChanges { id: NonZeroU64 },
    /// Request [FromPage::Changes] without resetting observation.
    DrainChanges { id: NonZeroU64 },
    /// Stop observation and discard all pending changes.
    DisableChanges { id: NonZeroU64 },
    /// First matching descendant of the document (zero) or an element.
    /// Supply one sealed [Utf16::Selector] attachment, even for empty input.
    Query { id: NonZeroU64, scope: u32, bytes: u32 },
    /// Request [FromPage::Serialized] for a node, including the document (zero).
    OuterHtml { id: NonZeroU64, node: u32 },
    /// Set one file on a live input by document key. The browser authorizes
    /// the source and sends a basename and one sealed copy of the bytes.
    /// Expects [FromPage::Completed] or [FromPage::Failed].
    SelectFile { id: NonZeroU64, key: NonZeroU32, filename: String, bytes: u32 },
    /// Before commit, enable the page's external messaging entry point.
    /// The host checks the destination against this document on every send.
    EnableExternal { id: NonZeroU64 },
    /// Install one main-world initialization script before commit. Supply
    /// a sealed UTF-16LE attachment, even if the script is empty.
    Preload { id: NonZeroU64, bytes: u32 },
    /// Queue one initialization script in a browser-selected isolated world.
    /// Equal slots within the batch share one world. The attachment and
    /// aggregate limits are the same as for [ToPage::Preload].
    PreloadWorld { id: NonZeroU64, slot: WorldSlot, bytes: u32 },
    /// Reply with a decoded origin-relative path and one sealed body.
    Fetched { id: NonZeroU64, serial: NonZeroU32, path: String, bytes: u32 },
    /// Reply without an attachment. The commit remains pending.
    FetchFailed { id: NonZeroU64, serial: NonZeroU32, reason: FetchFailure },
    /// Return one sealed UTF-8 document cookie value, including when empty.
    CookieValue { id: NonZeroU64, serial: NonZeroU32, bytes: u32 },
    /// Acknowledge processing a write without revealing whether it changed any cookie.
    CookieWritten { id: NonZeroU64, serial: NonZeroU32 },
    /// Report a denied or over-limit read or write without an attachment.
    CookieFailed { id: NonZeroU64, serial: NonZeroU32, reason: CookieFailure },
    /// Complete the page's synchronous storage operation.
    StorageResult { id: NonZeroU64, serial: NonZeroU32, result: StorageResult },
    /// Advance page tasks and take one queued action. Timer and frame callbacks
    /// may use cookies and storage under this command's ID before the final
    /// [FromPage::Request], [FromPage::Post], [FromPage::Download], [FromPage::Navigate], [FromPage::NavigateUrl], [FromPage::FragmentChanged], [FromPage::Socket], [FromPage::Worker], [FromPage::ExtensionMessage], [FromPage::InjectScript], [FromPage::TabAction], [FromPage::ManageTabs], [FromPage::Notify], [FromPage::Offscreen], [FromPage::ClientPost], [FromPage::ClosePopup], [FromPage::RemoteFrame], [FromPage::Idle], [FromPage::Audio] or [FromPage::WakeAfter].
    TakeRequest { id: NonZeroU64 },
    /// Deliver one event to the named socket. The serial belongs to this
    /// document and is independent of GET serials and command IDs.
    Socket { id: NonZeroU64, serial: NonZeroU64, event: SocketEvent },
    /// Replace the installed worker's single offscreen window snapshot, or revoke it.
    SetOffscreenClient { id: NonZeroU64, client: Option<OffscreenClient> },
    /// Deliver a structured clone from the browser-authenticated worker to its offscreen client.
    DeliverClient { id: NonZeroU64, source: String, bytes: u32 },
    /// Request a local blob from the extension document that created it.
    ReadExtensionBlob { id: NonZeroU64, address: String },
    /// Notify an observing extension worker of an outgoing request. The
    /// browser supplies the tab and builds the bounded JSON details.
    SentHeaders { id: NonZeroU64, tab: NonZeroU32, details: String },
    /// Deliver a browser-owned alarm to its installed worker. The scheduled time
    /// is milliseconds since the Unix epoch; zero period denotes a one-shot.
    /// Expects [FromPage::Completed].
    AlarmFired { id: NonZeroU64, name: String, scheduled_ms: u64, period_ms: u32 },
    /// Deliver a website's message to an installed worker. Only the browser
    /// supplies the committed document address and tab number.
    DispatchExternal { id: NonZeroU64, serial: NonZeroU32, sender: WebsiteSender, json: String },
    /// Dispatch to an installed worker. Only the browser can supply the
    /// top-level sender's tab number. A popup has no tab. Expects [FromPage::Completed].
    DispatchExtension {
        id: NonZeroU64,
        serial: NonZeroU32,
        tab: Option<NonZeroU32>,
        payload: ExtensionPayload,
    },
    /// Notify an installed worker. No page metadata or host grant travels with this event.
    /// Expects [FromPage::Completed].
    ExtensionTab { id: NonZeroU64, tab: NonZeroU32, window: NonZeroU32, event: TabEvent },
    /// Deliver a browser-selected command to an installed worker for the target tab and window.
    /// The browser owns command routing and authorization. Expects [FromPage::Completed].
    ExtensionCommand { id: NonZeroU64, tab: NonZeroU32, window: NonZeroU32, name: String },
    /// Settle [FromPage::InjectScript], [FromPage::TabAction], [FromPage::Offscreen], [FromPage::Notify], [FromPage::ManageTabs] or alarm operations in [FromPage::ExtensionMessage]. The worker shares
    /// one serial sequence across these calls. Empty data denotes denial or failure.
    ExtensionResult { id: NonZeroU64, serial: NonZeroU32, json: String },
    /// Deliver a worker's reply or port event to a document. Expects [FromPage::Completed].
    ExtensionMessage { id: NonZeroU64, message: ExtensionMessage },
    /// Start a worker or deliver one event. Expects [FromPage::Completed].
    Worker { id: NonZeroU64, serial: NonZeroU64, event: WorkerEvent },
    /// Deliver the outcome of an earlier lock request. Expects [FromPage::Completed].
    WebLock { id: NonZeroU64, notice: LockNotice },
    /// Deliver a message or a child load notification from the browser.
    RemoteFrame { id: NonZeroU64, event: FrameEvent },
    /// Check a taken GET without completing it or authorizing any transfer.
    CheckRequest { id: NonZeroU64, serial: NonZeroU64 },
    /// Read the document node and listener counts without running script.
    Counters { id: NonZeroU64 },
    /// Read current JavaScript heap usage without requesting a collection.
    HeapUsage { id: NonZeroU64 },
    /// Request a collection at a page turn boundary.
    CollectGarbage { id: NonZeroU64 },
    /// Set effective navigator values before commit or on a loaded page.
    SetIdentity { id: NonZeroU64, identity: Identity },
    /// Apply a desktop viewport, locale and time zone before scripts or between turns.
    /// Each identifier contains 1 to 128 ASCII bytes. The page checks availability.
    Emulate { id: NonZeroU64, width: u32, height: u32, locale: String, time_zone: String },
    /// Install the script-visible URL before commit from one sealed UTF-8 attachment.
    SetAddress { id: NonZeroU64, bytes: u32 },
    /// Install the top-level HTTP URL the browser accepted through its relay.
    /// It retains the server's origin and grants no direct network access.
    SetRelayedAddress { id: NonZeroU64, bytes: u32 },
    /// Install the sealed URL and a browser-selected HTTP or HTTPS referrer before parsing.
    /// The browser strips the fragment. HTTPS requires the same origin and cross-origin
    /// HTTP discloses only the source origin.
    SetAddressWithReferrer { id: NonZeroU64, bytes: u32, referrer: String },
    /// Push a fragment on the current document. The sealed URL must match
    /// the active address up to the fragment and include a '#' delimiter.
    NavigateFragment { id: NonZeroU64, bytes: u32 },
    /// Traverse same-document history by a nonzero delta in -49..=49.
    /// The sealed URL follows [Self::NavigateFragment]'s attachment rules,
    /// but may omit '#' when returning to the unfragmented original. The
    /// receiver must compare its exact base (before the first '#', if any)
    /// with the active address's base and verify the target history entry. This can
    /// run script and use the same services as [Self::NavigateFragment].
    /// Expects [FromPage::FragmentNavigated] or [FromPage::Failed].
    TraverseFragment { id: NonZeroU64, bytes: u32, delta: i32 },
    /// Complete a page-local request with HTTP status 200 through 599.
    /// Supply one sealed attachment of the stated format even for an empty body.
    Response { id: NonZeroU64, serial: NonZeroU64, status: u16, format: ResponseFormat, bytes: u32 },
    /// Complete a page-local request without an HTTP response or attachment.
    NetworkError { id: NonZeroU64, serial: NonZeroU64 },
}

/// Terminal replies and nested requests issued during a browser operation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FromPage {
    /// One sealed UTF-8 HTML serialization of the document.
    Loaded { id: NonZeroU64, bytes: u32 },
    /// One sealed opaque row-major RGBA image, four bytes per pixel.
    Frame { id: NonZeroU64, width: u32, height: u32 },
    /// One sealed premultiplied image for the browser to compose with
    /// its active remote child. Reject this reply in every other role.
    Layer { id: NonZeroU64, layer: FrameLayer },
    /// The operation failed with a closed reason code.
    Failed { id: NonZeroU64, reason: Failure },
    /// The page has stopped.
    Stopped { id: NonZeroU64 },
    /// The script completed with a primitive value.
    Evaluated { id: NonZeroU64, value: Primitive },
    /// A live reference, named by its issuing request ID.
    Retained { id: NonZeroU64, kind: ObjectKind },
    /// The renderer dropped the requested root.
    ObjectReleased { id: NonZeroU64 },
    /// Acknowledge [ToPage::CreateWorld] or [ToPage::InstallExtension] by echoing the exact slot.
    WorldCreated { id: NonZeroU64, slot: WorldSlot },
    /// One sealed object or array attachment. Validate with [decode_value].
    ByValue { id: NonZeroU64, bytes: u32 },
    /// Evaluation returned an object that could not be copied by value.
    ValueError { id: NonZeroU64, reason: ValueFailure },
    /// The Promise is pending. Its original request ID remains current across polls.
    EvaluationPending { id: NonZeroU64 },
    /// The worker released the pending evaluation.
    EvaluationCanceled { id: NonZeroU64 },
    /// [ToPage::Execute] completed normally. No attachment or object handle.
    Executed { id: NonZeroU64 },
    /// One sealed [Utf16::String] attachment containing the document title.
    Title { id: NonZeroU64, bytes: u32 },
    /// The script threw a [`Primitive`] with the same encoding as a return value.
    Thrown { id: NonZeroU64, value: Primitive },
    /// One sealed UTF-8 serialization of the live DOM, at most [MAX_DOM] bytes.
    Serialized { id: NonZeroU64, bytes: u32 },
    /// One sealed tree attachment encoded with [encode_snapshot].
    Snapshot { id: NonZeroU64, bytes: u32 },
    /// Synchronous answer to [ToPage::LocalFrames]. No attachment.
    LocalFrames { id: NonZeroU64, frames: Vec<LocalFrame> },
    /// One sealed [encode_changes] attachment, including when observation is disabled.
    Changes { id: NonZeroU64, bytes: u32 },
    /// Acknowledge [ToPage::DisableChanges] without an attachment.
    ChangesDisabled { id: NonZeroU64 },
    /// Sealed attachment of box models in document order. Validate with [`decode_boxes`].
    Boxes { id: NonZeroU64, bytes: u32 },
    /// Result of [`ToPage::Viewport`], [`ToPage::Scroll`] or [`ToPage::Reveal`].
    Viewport { id: NonZeroU64, metrics: ViewportMetrics },
    /// An element number or no hit. The browser verifies tree membership.
    HitTest { id: NonZeroU64, node: Option<NonZeroU32> },
    /// One sealed attachment for [`decode_rects`], even for an empty result.
    ClientRects { id: NonZeroU64, bytes: u32 },
    /// Sealed viewport-relative inspector fragments in source order, decoded by [decode_rects].
    ContentQuads { id: NonZeroU64, bytes: u32 },
    /// Sealed list of zero or one viewport-relative inspector rectangles, decoded by [decode_rects].
    InspectorBounds { id: NonZeroU64, bytes: u32 },
    /// Processing finished. This grants no gesture authority and reports no target.
    MouseProcessed { id: NonZeroU64 },
    /// The hit belongs to the single remote child at the supplied child-local
    /// point. The browser checks the active viewport and reuses its own
    /// current mouse action or wheel delta. The parent cannot issue input.
    FrameInput { id: NonZeroU64, x: u32, y: u32 },
    /// Acknowledge [`ToPage::Wheel`] even if script canceled its default action.
    WheelProcessed { id: NonZeroU64 },
    /// Acknowledge [ToPage::Keyboard] even if the page canceled the edit.
    KeyboardProcessed { id: NonZeroU64 },
    /// Empty for an absent or protected selection. Never truncated.
    SelectionText { id: NonZeroU64, text: String },
    /// A matching element number or no match. No attachment in either case.
    Selected { id: NonZeroU64, node: Option<NonZeroU32> },
    /// Acknowledge [ToPage::Preload] or [ToPage::PreloadWorld] without an attachment or execution result.
    Prepared { id: NonZeroU64 },
    /// A nonempty UTF-8 reference without control characters. The page
    /// supplies neither an origin nor a base URL. The ID names the commit.
    Fetch { id: NonZeroU64, serial: NonZeroU32, destination: Destination, reference: String },
    /// A queued GET. The browser resolves the untrusted reference and
    /// enforces origin, response type and status policy for the given kind.
    /// The serial is scoped to this page.
    Request { id: NonZeroU64, serial: NonZeroU64, kind: RequestKind, reference: String },
    /// A GET from an installed worker that requires a local JSON reply.
    /// No caller headers cross the boundary. Never fall back to the network.
    InterceptExtensionRead { id: NonZeroU64, serial: NonZeroU64, reference: String },
    /// A queued POST with a sealed body. Shares the GET serial sequence.
    Post { id: NonZeroU64, serial: NonZeroU64, reference: String, content: PostType, bytes: u32 },
    /// Top-level GET from the current document. The reference is a path
    /// without repeated slashes and an optional query. Resolve against
    /// the committed document, verify the same origin at each hop and
    /// recheck the target lifetime.
    /// No attachment or transfer serial. A new page replaces the old one.
    Navigate { id: NonZeroU64, mode: NavigationMode, reference: String },
    /// A script requests a top-level GET at a different origin. The browser
    /// parses the address, checks both origins and authorizes a new page.
    /// The requesting page receives neither the response nor credentials.
    NavigateUrl { id: NonZeroU64, mode: NavigationMode, address: String },
    /// A same-document fragment commit notice, not a network request. Only
    /// answers [ToPage::TakeRequest]. The inline address must include '#',
    /// be ASCII graphic and at most [MAX_REFERENCE] bytes, and have an HTTP(S)
    /// base accepted by the web URL validator or the exact base `about:blank`,
    /// without credentials. The browser must recheck that the exact base before
    /// the first '#' matches its active address's base before applying the
    /// push or replace to history.
    FragmentChanged { id: NonZeroU64, mode: NavigationMode, address: String },
    /// Take a WebSocket action. Opening requires a fresh serial. Later
    /// actions must match the same document and live socket.
    Socket { id: NonZeroU64, serial: NonZeroU64, action: SocketAction },
    /// A queued message to the installed worker or a reply from that worker.
    ExtensionMessage { id: NonZeroU64, message: ExtensionMessage },
    /// The current document requested a close. The browser may close
    /// only the caller's own live extension popup.
    ClosePopup { id: NonZeroU64 },
    /// A structured clone for this worker's current offscreen client.
    /// The worker cannot supply a routing address or transfer a descriptor.
    ClientPost { id: NonZeroU64, bytes: u32 },
    /// Return a sealed attachment only in response to [ToPage::ReadExtensionBlob].
    ExtensionBlob { id: NonZeroU64, bytes: u32 },
    /// Offer local blob bytes. The browser checks origin and policy and owns the destination.
    Download { id: NonZeroU64, address: String, filename: String, bytes: u32 },
    /// An installed worker requests execution in a tab. The browser checks
    /// permission, resolves the target and assigns the package's isolated world.
    InjectScript { id: NonZeroU64, serial: NonZeroU32, tab: NonZeroU32, script: ExtensionScript },
    /// Query, create or close a hidden package document. The browser checks permission and identity.
    Offscreen { id: NonZeroU64, serial: NonZeroU32, request: OffscreenRequest },
    /// An installed worker asks the browser to display a package notification.
    Notify { id: NonZeroU64, serial: NonZeroU32, notification: BasicNotification },
    /// List visible tabs, open an installed page, select a tab or focus a window.
    ManageTabs { id: NonZeroU64, serial: NonZeroU32, request: ExtensionTabs },
    /// Query a tab or its action. The browser identifies the package and filters visible fields.
    TabAction { id: NonZeroU64, serial: NonZeroU32, tab: NonZeroU32, action: ExtensionAction },
    /// Take a dedicated worker action. Only the owner may request a new worker.
    Worker { id: NonZeroU64, serial: NonZeroU64, action: WorkerAction },
    /// Report an action on the document's one remote frame connection.
    RemoteFrame { id: NonZeroU64, action: FrameAction },
    /// No queued action or scheduled work. Cancel any previous wake for this page.
    Idle { id: NonZeroU64 },
    /// No queued action. Ask the browser to send [ToPage::TakeRequest] again after
    /// a relative delay. This replaces any earlier hint for this document.
    /// The browser owns the clock, coalesces hints and may defer background work.
    WakeAfter { id: NonZeroU64, milliseconds: NonZeroU32 },
    /// One block of mixed samples with the next wake hint, as in [FromPage::WakeAfter].
    /// The browser decides whether this document may play sound and chooses the device.
    Audio { id: NonZeroU64, milliseconds: NonZeroU32, pcm: Box<[u8; AUDIO_BYTES]> },
    /// Acknowledge [ToPage::Response], [ToPage::NetworkError], [ToPage::Socket], [ToPage::Worker], [ToPage::WebLock] or [ToPage::RemoteFrame].
    Completed { id: NonZeroU64 },
    /// Echo the serial from [`ToPage::CheckRequest`] with the current state.
    RequestState { id: NonZeroU64, serial: NonZeroU64, state: RequestState },
    /// Document nodes, including whitespace, and their live event registrations.
    Counters { id: NonZeroU64, nodes: u32, listeners: u32 },
    /// Actual JavaScript heap usage and allocation in bytes.
    /// Used bytes cannot exceed allocated bytes, bounded by [`MAX_HEAP_BYTES`].
    HeapUsage { id: NonZeroU64, used: u32, allocated: u32 },
    /// Acknowledge completion of [`ToPage::CollectGarbage`].
    GarbageCollected { id: NonZeroU64 },
    /// Acknowledge application of [`ToPage::SetIdentity`].
    IdentitySet { id: NonZeroU64 },
    /// Acknowledge all settings in [`ToPage::Emulate`].
    Emulated { id: NonZeroU64 },
    /// Acknowledge [`ToPage::SetAddress`], [`ToPage::SetRelayedAddress`] or [`ToPage::SetAddressWithReferrer`].
    AddressSet { id: NonZeroU64 },
    /// The same document committed the requested fragment.
    FragmentNavigated { id: NonZeroU64 },
    /// Read the current document's script-visible cookie string.
    ReadCookie { id: NonZeroU64, serial: NonZeroU32 },
    /// Process one sealed UTF-8 document cookie assignment, including when empty.
    WriteCookie { id: NonZeroU64, serial: NonZeroU32, bytes: u32 },
    /// Request a synchronous localStorage operation under the browser's authority.
    LocalStorage { id: NonZeroU64, serial: NonZeroU32, request: StorageRequest },
    /// Request sessionStorage for the browser-selected top-level context and origin.
    SessionStorage { id: NonZeroU64, serial: NonZeroU32, request: StorageRequest },
    /// Read one private setting by a sealed UTF-16LE key. The browser checks the
    /// installed document and storage permission and selects the namespace.
    ReadExtensionSetting { id: NonZeroU64, serial: NonZeroU32, bytes: u32 },
    /// Atomically set the entries in one sealed UTF-16LE JSON object.
    /// The renderer supplies neither an extension ID nor a web origin.
    WriteExtensionSettings { id: NonZeroU64, serial: NonZeroU32, bytes: u32 },
    /// Request a Web Lock operation in this page's browser-selected partition.
    WebLock { id: NonZeroU64, serial: NonZeroU32, command: LockCommand },
    /// Query the active tab in the extension's current window. The browser
    /// supplies public fields and applies the action grant to URL and title.
    QueryActiveTab { id: NonZeroU64, serial: NonZeroU32 },
    /// Focus or open the calling package's declared options document.
    OpenExtensionOptions { id: NonZeroU64, serial: NonZeroU32 },
}

fn validate_node(number: u32) -> Result<(), Error> {
    if number >= MAX_NODES as u32 { return Err(Error::InvalidNode); }
    Ok(())
}

fn attachment(bytes: u32, max: usize) -> Result<Option<usize>, Error> {
    let len = usize::try_from(bytes).map_err(|_| Error::AttachmentTooLarge)?;
    if len > max { return Err(Error::AttachmentTooLarge); }
    Ok(Some(len))
}

fn frame_bytes(width: u32, height: u32) -> Result<usize, Error> {
    let area = u64::from(width) * u64::from(height);
    if area == 0 || area > MAX_PIXELS as u64 { return Err(Error::InvalidDimensions); }
    usize::try_from(area * 4).map_err(|_| Error::InvalidDimensions)
}

fn client_record(bytes: u32) -> Result<Option<usize>, Error> {
    if bytes == 0 { return Err(Error::InvalidWorker); }
    attachment(bytes, MAX_RESOURCE)
}

fn validate_extension_blob(address: &str) -> Result<(), Error> {
    let Some((id, token)) = address.strip_prefix("blob:chrome-extension://").and_then(|s| s.split_once('/'))
        else { return Err(Error::InvalidReference); };
    if address.len() > MAX_BLOB_URL || id.len() != 32 || !id.bytes().all(|c| (b'a'..=b'p').contains(&c))
        || token.is_empty() || !token.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
    {
        return Err(Error::InvalidReference);
    }
    Ok(())
}

fn validate_filename(name: &str) -> Result<(), Error> {
    if name.is_empty() || name.len() > MAX_FILENAME || name.starts_with('.')
        || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err(Error::InvalidReference);
    }
    Ok(())
}

fn validate_relative_url(reference: &str) -> Result<(), Error> {
    let path = reference.split_once('?').map_or(reference, |(path, _)| path);
    if !path.starts_with('/') || path.contains("//") || reference.contains(['#', '\\'])
        || reference.len() > MAX_REFERENCE || reference.chars().any(char::is_control) {
        return Err(Error::InvalidReference);
    }
    Ok(())
}

fn validate_navigation_url(address: &str) -> Result<(), Error> {
    if !address.starts_with("http://") { return Err(Error::InvalidReference); }
    validate_web_url(address)
}

fn validate_web_url(address: &str) -> Result<(), Error> {
    let rest = address.strip_prefix("http://").or_else(|| address.strip_prefix("https://"))
        .ok_or(Error::InvalidReference)?;
    let slash = rest.find('/').ok_or(Error::InvalidReference)?;
    if slash == 0 || address.len() > MAX_REFERENCE || rest[..slash].contains(['@', '?', '#', '\\'])
        || !address.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::InvalidReference);
    }
    validate_relative_url(&rest[slash..])
}

fn validate_fragment_changed(address: &str) -> Result<(), Error> {
    if address.len() > MAX_REFERENCE || !address.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Error::InvalidReference);
    }
    let (base, _) = address.split_once('#').ok_or(Error::InvalidReference)?;
    if base != "about:blank" { validate_web_url(base)?; }
    Ok(())
}

fn validate_path(path: &str) -> Result<(), Error> {
    if path.len() > MAX_PATH || !path.starts_with('/') || path.contains("//")
        || path.contains(['\\', '?', '#']) || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(Error::InvalidPath);
    }
    Ok(())
}

impl ToPage {
    fn can_run_script(&self) -> bool {
        matches!(self, Self::Commit { .. } | Self::Execute { .. } | Self::Evaluate { .. } | Self::EvaluateByValue { .. }
            | Self::Retain { .. } | Self::CallFunction { .. }
            | Self::AwaitValue { .. } | Self::EvaluateWorld { .. } | Self::EvaluateWorldByValue { .. }
            | Self::InstallExtension { .. } | Self::EvaluateExtension { .. } | Self::EnableExternal { .. } | Self::DispatchExternal { .. } | Self::SentHeaders { .. } | Self::AlarmFired { .. }
            | Self::ExtensionTab { .. } | Self::ExtensionCommand { .. } | Self::ExtensionResult { .. }
            | Self::Mouse { .. } | Self::Wheel { .. } | Self::Keyboard { .. } | Self::TakeRequest { .. }
            | Self::NavigateFragment { .. } | Self::TraverseFragment { .. }
            | Self::Response { .. } | Self::NetworkError { .. } | Self::Socket { .. } | Self::Worker { .. } | Self::ExtensionMessage { .. } | Self::DispatchExtension { .. }
            | Self::RemoteFrame { .. } | Self::WebLock { .. })
    }

    /// Return the request identifier.
    pub fn id(&self) -> NonZeroU64 {
        match self {
            Self::Commit { id, .. } | Self::Render { id, .. } | Self::Present { id, .. }
            | Self::Boxes { id, .. } | Self::Stop { id }
            | Self::Capture { id, .. }
            | Self::HitTest { id, .. } | Self::ClientRects { id, .. }
            | Self::ContentQuads { id, .. } | Self::InspectorBounds { id, .. }
            | Self::Viewport { id, .. } | Self::Scroll { id, .. } | Self::Reveal { id, .. }
            | Self::Mouse { id, .. } | Self::Wheel { id, .. } | Self::Keyboard { id, .. } | Self::CopySelection { id }
            | Self::Counters { id } | Self::TakeRequest { id }
            | Self::HeapUsage { id } | Self::CollectGarbage { id } | Self::SetIdentity { id, .. }
            | Self::Emulate { id, .. }
            | Self::SetAddress { id, .. } | Self::SetRelayedAddress { id, .. } | Self::SetAddressWithReferrer { id, .. }
            | Self::NavigateFragment { id, .. } | Self::TraverseFragment { id, .. } | Self::StorageResult { id, .. }
            | Self::Response { id, .. } | Self::Socket { id, .. } | Self::Worker { id, .. } | Self::ExtensionMessage { id, .. } | Self::DispatchExtension { id, .. }
            | Self::WebLock { id, .. } | Self::RemoteFrame { id, .. } | Self::NetworkError { id, .. } | Self::CheckRequest { id, .. }
            | Self::Retain { id, .. } | Self::CallFunction { id, .. } | Self::ReleaseObject { id, .. }
            | Self::Evaluate { id, .. } | Self::EvaluateByValue { id, .. } | Self::AwaitValue { id, .. }
            | Self::PollEvaluation { id, .. } | Self::CancelEvaluation { id, .. }
            | Self::InstallExtension { id, .. } | Self::EvaluateExtension { id, .. } | Self::EnableExternal { id } | Self::DispatchExternal { id, .. } | Self::SentHeaders { id, .. } | Self::AlarmFired { id, .. } | Self::ReadExtensionBlob { id, .. }
            | Self::SetOffscreenClient { id, .. } | Self::DeliverClient { id, .. }
            | Self::ExtensionTab { id, .. } | Self::ExtensionCommand { id, .. } | Self::ExtensionResult { id, .. }
            | Self::CreateWorld { id, .. } | Self::EvaluateWorld { id, .. } | Self::EvaluateWorldByValue { id, .. }
            | Self::Execute { id, .. } | Self::Title { id } | Self::Serialize { id }
            | Self::Accessibility { id }
            | Self::ResolveNode { id, .. }
            | Self::ObserveChanges { id } | Self::DrainChanges { id } | Self::DisableChanges { id }
            | Self::Snapshot { id } | Self::LocalFrames { id } | Self::Query { id, .. } | Self::OuterHtml { id, .. }
            | Self::SelectFile { id, .. }
            | Self::CookieValue { id, .. } | Self::CookieWritten { id, .. } | Self::CookieFailed { id, .. }
            | Self::Preload { id, .. } | Self::PreloadWorld { id, .. }
            | Self::Fetched { id, .. } | Self::FetchFailed { id, .. } => *id,
        }
    }

    /// Validate the browser message and report its required attachment, if any.
    ///
    /// # Errors
    /// Rejects invalid paths, node numbers, attachment lengths, response statuses, viewport geometry and offsets.
    pub fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Commit { path, bytes, .. } => {
                validate_path(path)?;
                attachment(*bytes, MAX_HTML)
            }
            Self::HitTest { width, height, x, y, .. } => {
                frame_bytes(*width, *height)?;
                if x >= width || y >= height { return Err(Error::InvalidPixel); }
                Ok(None)
            }
            Self::Scroll { width, height, x, y, .. } => {
                frame_bytes(*width, *height)?;
                if *x > MAX_SCROLL_EXTENT || *y > MAX_SCROLL_EXTENT { return Err(Error::InvalidViewport); }
                Ok(None)
            }
            Self::ClientRects { width, height, node, .. }
            | Self::ContentQuads { width, height, node, .. }
            | Self::InspectorBounds { width, height, node, .. }
            | Self::Reveal { width, height, node, .. } => {
                frame_bytes(*width, *height)?;
                if *node == 0 { return Err(Error::InvalidNode); }
                validate_node(*node)?;
                Ok(None)
            }
            Self::Capture { width, height, content_width, content_height, .. } => {
                frame_bytes(*width, *height)?;
                frame_bytes(*content_width, *content_height)?;
                Ok(None)
            }
            Self::Emulate { width, height, locale, time_zone, .. } => {
                frame_bytes(*width, *height)?;
                if !(1..=128).contains(&locale.len()) || !(1..=128).contains(&time_zone.len())
                    || !locale.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
                    || !time_zone.split('/').all(|part| !part.is_empty() && part.bytes().all(|b|
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))) {
                    return Err(Error::InvalidEmulation);
                }
                Ok(None)
            }
            Self::Render { width, height, .. } | Self::Present { width, height, .. }
            | Self::Boxes { width, height, .. }
            | Self::Viewport { width, height, .. } | Self::Mouse { width, height, .. }
            | Self::Wheel { width, height, .. } => {
                frame_bytes(*width, *height)?;
                Ok(None)
            }
            Self::Keyboard { input, .. } => {
                input.validate()?;
                Ok(None)
            }
            Self::Stop { .. } | Self::Title { .. } | Self::CopySelection { .. } | Self::Serialize { .. } | Self::Snapshot { .. } | Self::LocalFrames { .. }
            | Self::Accessibility { .. }
            | Self::ObserveChanges { .. } | Self::DrainChanges { .. } | Self::DisableChanges { .. }
            | Self::CreateWorld { .. } => Ok(None),
            Self::Query { scope, bytes, .. } => {
                validate_node(*scope)?;
                Utf16::Selector.attachment(*bytes)
            }
            Self::SelectFile { key, filename, bytes, .. } => {
                if key.get() > MAX_NODES as u32 { return Err(Error::InvalidNode); }
                validate_filename(filename)?;
                attachment(*bytes, MAX_POST)
            }
            Self::OuterHtml { node, .. } | Self::ResolveNode { node, .. } => {
                validate_node(*node)?;
                Ok(None)
            }
            Self::CallFunction { id, receiver, declaration, arguments, .. } =>
                handles::call_bytes(*id, *receiver, *declaration, arguments).map(Some),
            Self::ReleaseObject { id, object } => {
                if object >= id { return Err(Error::InvalidCall); }
                Ok(None)
            }
            Self::PollEvaluation { id, evaluation } | Self::CancelEvaluation { id, evaluation } => {
                if evaluation >= id { return Err(Error::InvalidEvaluation); }
                Ok(None)
            }
            Self::Retain { bytes, .. }
            | Self::Evaluate { bytes, .. } | Self::EvaluateByValue { bytes, .. } | Self::AwaitValue { bytes, .. }
            | Self::InstallExtension { bytes, .. } | Self::EvaluateExtension { bytes, .. }
            | Self::EvaluateWorld { bytes, .. } | Self::EvaluateWorldByValue { bytes, .. }
            | Self::Execute { bytes, .. } | Self::Preload { bytes, .. } | Self::PreloadWorld { bytes, .. } => {
                Utf16::Script.attachment(*bytes)
            }
            Self::TraverseFragment { bytes, delta, .. } => {
                if *delta == 0 || !(-49..=49).contains(delta) { return Err(Error::InvalidHistoryDelta); }
                if *bytes == 0 { return Err(Error::InvalidAddress); }
                attachment(*bytes, MAX_ADDRESS)
            }
            Self::SetAddressWithReferrer { bytes: 0, .. }
            | Self::SetAddress { bytes: 0, .. } | Self::SetRelayedAddress { bytes: 0, .. }
            | Self::NavigateFragment { bytes: 0, .. } => Err(Error::InvalidAddress),
            Self::SetAddressWithReferrer { bytes, referrer, .. } => {
                validate_web_url(referrer)?;
                attachment(*bytes, MAX_ADDRESS)
            }
            Self::SetAddress { bytes, .. } | Self::SetRelayedAddress { bytes, .. }
            | Self::NavigateFragment { bytes, .. } => attachment(*bytes, MAX_ADDRESS),
            Self::StorageResult { result, .. } => result.attachment_len(),
            Self::CookieValue { bytes, .. } => attachment(*bytes, MAX_COOKIE),
            Self::CookieWritten { .. } | Self::CookieFailed { .. } => Ok(None),
            Self::Fetched { path, bytes, .. } => {
                validate_path(path)?;
                attachment(*bytes, MAX_RESOURCE)
            }
            Self::RemoteFrame { .. } | Self::WebLock { .. } | Self::EnableExternal { .. } => Ok(None),
            Self::SetOffscreenClient { client, .. } => {
                if let Some(client) = client { worker::check_extension_address(&client.url)?; }
                Ok(None)
            }
            Self::DeliverClient { source, bytes, .. } => {
                worker::check_extension_address(source)?;
                client_record(*bytes)
            }
            Self::ReadExtensionBlob { address, .. } => validate_extension_blob(address).map(|()| None),
            Self::SentHeaders { tab, details, .. } => {
                if tab.get() > i32::MAX as u32 || details.is_empty() { return Err(Error::InvalidWorker); }
                if details.len() > MAX_WORKER_MESSAGE { return Err(Error::PacketTooLarge); }
                Ok(None)
            }
            Self::AlarmFired { name, period_ms, .. } => {
                worker::check_alarm_name(name)?;
                worker::check_alarm_period(*period_ms)?;
                Ok(None)
            }
            Self::DispatchExternal { sender, json, .. } => {
                sender.validate()?;
                if json.is_empty() { return Err(Error::InvalidWorker); }
                if json.len() > MAX_WORKER_MESSAGE { return Err(Error::PacketTooLarge); }
                Ok(None)
            }
            Self::ExtensionTab { tab, window, .. } => {
                if tab.get().max(window.get()) > i32::MAX as u32 { return Err(Error::InvalidWorker); }
                Ok(None)
            }
            Self::ExtensionCommand { tab, window, name, .. } => {
                if tab.get().max(window.get()) > i32::MAX as u32 { return Err(Error::InvalidWorker); }
                worker::check_extension_command_name(name)?;
                Ok(None)
            }
            Self::ExtensionResult { json, .. } => {
                if json.len() > MAX_WORKER_MESSAGE { return Err(Error::PacketTooLarge); }
                Ok(None)
            }
            Self::DispatchExtension { payload, tab, .. } => {
                payload.check()?;
                if tab.is_some_and(|n| n.get() > i32::MAX as u32)
                    || matches!(payload, ExtensionPayload::Unanswered | ExtensionPayload::Broadcast(_)
                        | ExtensionPayload::DocumentReply(_) | ExtensionPayload::WriteClipboard(_)
                        | ExtensionPayload::HostPermission { .. }
                        | ExtensionPayload::AlarmGet(_) | ExtensionPayload::AlarmCreate { .. })
                    || matches!(payload, ExtensionPayload::Message(text) if text.is_empty())
                    || (tab.is_some() && matches!(payload, ExtensionPayload::Post(_) | ExtensionPayload::Disconnect))
                {
                    return Err(Error::InvalidWorker);
                }
                Ok(None)
            }
            Self::ExtensionMessage { message, .. } => {
                if matches!(message.payload, ExtensionPayload::Connect(_) | ExtensionPayload::DocumentReply(_)
                    | ExtensionPayload::WriteClipboard(_) | ExtensionPayload::HostPermission { .. } | ExtensionPayload::AlarmGet(_)
                    | ExtensionPayload::AlarmCreate { .. })
                    || (message.slot.is_some() && matches!(message.payload, ExtensionPayload::Broadcast(_)))
                {
                    return Err(Error::InvalidWorker);
                }
                message.payload.check().map(|()| None)
            }
            Self::Worker { event, .. } => event.attachment_len(),
            Self::Socket { event, .. } => event.check().map(|()| None),
            Self::FetchFailed { .. } | Self::TakeRequest { .. } | Self::NetworkError { .. }
            | Self::Counters { .. } | Self::CheckRequest { .. }
            | Self::HeapUsage { .. } | Self::CollectGarbage { .. } | Self::SetIdentity { .. } => Ok(None),
            Self::Response { status, format: ResponseFormat::Location, bytes, .. } => {
                if !matches!(status, 301..=303 | 307 | 308) { return Err(Error::InvalidStatus); }
                if *bytes == 0 { return Err(Error::InvalidReference); }
                attachment(*bytes, MAX_POST_PATH)
            }
            Self::Response { status, bytes, .. } => {
                if !(200..=599).contains(status) { return Err(Error::InvalidStatus); }
                attachment(*bytes, MAX_RESOURCE)
            }
        }
    }

    /// Match a browser resource response to the parser's pending [FromPage::Fetch].
    ///
    /// # Errors
    /// Rejects invalid messages, oversized child documents, wrong operations and mismatched IDs or serials.
    pub fn validate_fetch_reply(&self, fetch: &FromPage) -> Result<(), Error> {
        self.attachment_len()?;
        fetch.attachment_len()?;
        let FromPage::Fetch { id, serial, destination, .. } = fetch else { return Err(Error::UnexpectedReply) };
        if let (Destination::ChildDocument, Self::Fetched { bytes, .. }) = (destination, self) {
            attachment(*bytes, MAX_HTML)?;
        }
        match self {
            Self::Fetched { id: owner, serial: number, .. }
            | Self::FetchFailed { id: owner, serial: number, .. }
                if owner == id && number == serial => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

impl FromPage {
    /// Return the original browser request ID, including for nested operations.
    pub fn id(&self) -> NonZeroU64 {
        match self {
            Self::Loaded { id, .. } | Self::Frame { id, .. } | Self::Layer { id, .. } | Self::Failed { id, .. }
            | Self::Stopped { id } | Self::Evaluated { id, .. } | Self::Executed { id } | Self::Title { id, .. }
            | Self::ByValue { id, .. } | Self::ValueError { id, .. }
            | Self::WorldCreated { id, .. } | Self::Changes { id, .. } | Self::ChangesDisabled { id }
            | Self::Thrown { id, .. } | Self::Serialized { id, .. } | Self::Prepared { id }
            | Self::Snapshot { id, .. } | Self::LocalFrames { id, .. } | Self::Boxes { id, .. } | Self::MouseProcessed { id } | Self::WheelProcessed { id } | Self::FrameInput { id, .. }
            | Self::KeyboardProcessed { id } | Self::SelectionText { id, .. }
            | Self::HitTest { id, .. } | Self::ClientRects { id, .. }
            | Self::ContentQuads { id, .. } | Self::InspectorBounds { id, .. }
            | Self::Viewport { id, .. }
            | Self::Offscreen { id, .. } | Self::Notify { id, .. } | Self::ManageTabs { id, .. } | Self::TabAction { id, .. } | Self::InjectScript { id, .. } | Self::ClosePopup { id }
            | Self::Request { id, .. } | Self::InterceptExtensionRead { id, .. } | Self::Post { id, .. } | Self::Socket { id, .. } | Self::Worker { id, .. } | Self::ExtensionMessage { id, .. } | Self::RemoteFrame { id, .. } | Self::Navigate { id, .. }
            | Self::ClientPost { id, .. } | Self::ExtensionBlob { id, .. } | Self::Download { id, .. } | Self::NavigateUrl { id, .. } | Self::FragmentChanged { id, .. } | Self::Idle { id } | Self::Audio { id, .. } | Self::WakeAfter { id, .. } | Self::Completed { id } | Self::Counters { id, .. }
            | Self::HeapUsage { id, .. } | Self::GarbageCollected { id } | Self::IdentitySet { id }
            | Self::Retained { id, .. } | Self::ObjectReleased { id }
            | Self::Emulated { id } | Self::EvaluationPending { id } | Self::EvaluationCanceled { id }
            | Self::AddressSet { id } | Self::FragmentNavigated { id } | Self::LocalStorage { id, .. }
            | Self::SessionStorage { id, .. }
            | Self::ReadExtensionSetting { id, .. } | Self::WriteExtensionSettings { id, .. }
            | Self::QueryActiveTab { id, .. } | Self::OpenExtensionOptions { id, .. } | Self::WebLock { id, .. }
            | Self::ReadCookie { id, .. } | Self::WriteCookie { id, .. }
            | Self::Selected { id, .. } | Self::Fetch { id, .. } | Self::RequestState { id, .. } => *id,
        }
    }

    /// Validate the page message and report its required attachment, if any.
    ///
    /// # Errors
    /// Rejects invalid attachment lengths, counters, heap usage, node numbers, viewport geometry and references.
    pub fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Loaded { bytes, .. } | Self::Serialized { bytes, .. } => attachment(*bytes, MAX_DOM),
            Self::Viewport { metrics, .. } => {
                metrics.validate()?;
                Ok(None)
            }
            Self::ClientRects { bytes, .. } | Self::ContentQuads { bytes, .. }
            | Self::InspectorBounds { bytes, .. } => {
                let len = usize::try_from(*bytes).map_err(|_| Error::AttachmentTooLarge)?;
                let count = boxes::rect_count(len)?;
                if matches!(self, Self::InspectorBounds { .. }) && count > 1 {
                    return Err(Error::InvalidBoxes);
                }
                Ok(Some(len))
            }
            Self::Boxes { bytes, .. } => {
                let len = usize::try_from(*bytes).map_err(|_| Error::AttachmentTooLarge)?;
                boxes::record_count(len)?;
                Ok(Some(len))
            }
            Self::ByValue { bytes, .. } => {
                if *bytes < result::MIN_BYTES { return Err(Error::InvalidValue); }
                attachment(*bytes, MAX_VALUE_BYTES)
            }
            Self::ValueError { .. } => Ok(None),
            Self::Changes { bytes, .. } => {
                changes::check_length(*bytes as usize)?;
                Ok(Some(*bytes as usize))
            }
            Self::ChangesDisabled { .. } => Ok(None),
            Self::LocalFrames { frames, .. } => frame_tree::validate(frames).map(|()| None),
            Self::Snapshot { bytes, .. } => {
                if *bytes < snapshot::MIN_BYTES { return Err(Error::InvalidSnapshot); }
                attachment(*bytes, MAX_DOM)
            }
            Self::SelectionText { text, .. } => {
                if text.len() > MAX_INSERT_TEXT { return Err(Error::InvalidKeyboardInput); }
                Ok(None)
            }
            Self::Selected { node, .. } | Self::HitTest { node, .. } => {
                if let Some(index) = node { validate_node(index.get())?; }
                Ok(None)
            }
            Self::Frame { width, height, .. } => frame_bytes(*width, *height).map(Some),
            Self::Layer { layer, .. } => layer.bytes().map(Some),
            Self::Title { bytes, .. } => Utf16::String.attachment(*bytes),
            Self::Evaluated { value, .. } | Self::Thrown { value, .. } => match value {
                Primitive::String { bytes } => Utf16::String.attachment(*bytes),
                Primitive::BigInt { bytes } => result::bigint_len(*bytes).map(Some),
                Primitive::Undefined | Primitive::Null | Primitive::Boolean(_) | Primitive::Number(_) => Ok(None),
            },
            Self::Failed { .. } | Self::Stopped { .. } | Self::Prepared { .. } | Self::Executed { .. }
            | Self::WorldCreated { .. }
            | Self::MouseProcessed { .. } | Self::WheelProcessed { .. } | Self::KeyboardProcessed { .. }
            | Self::Idle { .. } | Self::ClosePopup { .. } | Self::Audio { .. } | Self::WakeAfter { .. } | Self::Completed { .. }
            | Self::RequestState { .. } | Self::GarbageCollected { .. } | Self::IdentitySet { .. }
            | Self::Retained { .. } | Self::ObjectReleased { .. }
            | Self::Emulated { .. } | Self::EvaluationPending { .. } | Self::EvaluationCanceled { .. }
            | Self::AddressSet { .. } | Self::FragmentNavigated { .. } => Ok(None),
            Self::HeapUsage { used, allocated, .. } => {
                if used > allocated || *allocated > MAX_HEAP_BYTES { return Err(Error::InvalidHeapUsage); }
                Ok(None)
            }
            Self::Counters { nodes, listeners, .. } => {
                if !(1..=MAX_NODES as u32).contains(nodes) || *listeners > MAX_LISTENERS {
                    return Err(Error::InvalidCounters);
                }
                Ok(None)
            }
            Self::WebLock { command, .. } => command.attachment_len(),
            Self::LocalStorage { request, .. } | Self::SessionStorage { request, .. } => request.attachment_len(),
            Self::ReadExtensionSetting { bytes, .. } | Self::WriteExtensionSettings { bytes, .. } =>
                Utf16::Storage.attachment(*bytes),
            Self::ReadCookie { .. } | Self::QueryActiveTab { .. } | Self::OpenExtensionOptions { .. } => Ok(None),
            Self::WriteCookie { bytes, .. } => attachment(*bytes, MAX_COOKIE),
            Self::RemoteFrame { action: FrameAction::Open { address, .. }, .. } => validate_navigation_url(address).map(|()| None),
            Self::RemoteFrame { .. } => Ok(None),
            Self::ExtensionMessage { message, .. } => {
                if (message.slot.is_some() && matches!(message.payload, ExtensionPayload::Broadcast(_)
                    | ExtensionPayload::DocumentReply(_) | ExtensionPayload::Unanswered | ExtensionPayload::HostPermission { .. }
                    | ExtensionPayload::AlarmGet(_) | ExtensionPayload::AlarmCreate { .. }))
                    || (message.slot.is_none() && matches!(message.payload, ExtensionPayload::WriteClipboard(_)))
                {
                    return Err(Error::InvalidWorker);
                }
                message.payload.check().map(|()| None)
            }
            Self::FrameInput { x, y, .. } => {
                if *x >= frame::MAX_FRAME_AXIS || *y >= frame::MAX_FRAME_AXIS { return Err(Error::InvalidFrame); }
                Ok(None)
            }
            Self::Notify { notification, .. } => notification.check().map(|()| None),
            Self::Offscreen { request: OffscreenRequest::Download { address, .. }, .. } => {
                validate_extension_blob(address).map(|()| None)
            }
            Self::Offscreen { request: OffscreenRequest::Create(url), .. }
            | Self::ManageTabs { request: ExtensionTabs::OpenPage(url), .. } => {
                if url.len() > MAX_WORKER_MESSAGE { return Err(Error::PacketTooLarge); }
                if !url.starts_with("chrome-extension://") || url.chars().any(char::is_control) {
                    return Err(Error::InvalidWorker);
                }
                Ok(None)
            }
            Self::Offscreen { request: OffscreenRequest::Contexts | OffscreenRequest::Close, .. }
            | Self::ManageTabs { request: ExtensionTabs::Query, .. } => Ok(None),
            Self::ManageTabs { request: ExtensionTabs::Activate(number) | ExtensionTabs::FocusWindow(number), .. } => {
                if number.get() > i32::MAX as u32 { return Err(Error::InvalidWorker); }
                Ok(None)
            }
            Self::TabAction { tab, action, .. } => {
                if tab.get() > i32::MAX as u32 { return Err(Error::InvalidWorker); }
                if let ExtensionAction::SetTitle(text) | ExtensionAction::SetBadgeText(text) = action
                    && text.len() > MAX_WORKER_MESSAGE
                {
                    return Err(Error::PacketTooLarge);
                }
                Ok(None)
            }
            Self::InjectScript { tab, script, .. } => {
                let (text, limit) = match script {
                    ExtensionScript::Function(text) => (text, MAX_EXTENSION_FUNCTION),
                    ExtensionScript::File(text) | ExtensionScript::MainFile(text)
                    | ExtensionScript::AllFramesFile(text) => (text, MAX_WORKER_MESSAGE),
                };
                if text.len() > limit { return Err(Error::PacketTooLarge); }
                if text.is_empty() || tab.get() > i32::MAX as u32 { return Err(Error::InvalidWorker); }
                Ok(None)
            }
            Self::Worker { action, .. } => action.check().map(|()| None),
            Self::Socket { action, .. } => action.check().map(|()| None),
            Self::Navigate { reference, .. } => validate_relative_url(reference).map(|()| None),
            Self::ClientPost { bytes, .. } => client_record(*bytes),
            Self::ExtensionBlob { bytes, .. } => attachment(*bytes, MAX_RESOURCE),
            Self::Download { address, filename, bytes, .. } => {
                validate_filename(filename)?;
                if address.len() > MAX_BLOB_URL { return Err(Error::InvalidReference); }
                validate_web_url(address.strip_prefix("blob:").ok_or(Error::InvalidReference)?)?;
                attachment(*bytes, MAX_RESOURCE)
            }
            Self::NavigateUrl { address, .. } => validate_navigation_url(address).map(|()| None),
            Self::FragmentChanged { address, .. } => validate_fragment_changed(address).map(|()| None),
            Self::Post { reference, bytes, .. } => {
                if reference.len() > MAX_POST_PATH { return Err(Error::InvalidReference); }
                validate_relative_url(reference)?;
                attachment(*bytes, MAX_POST)
            }
            Self::InterceptExtensionRead { reference, .. } if !reference.starts_with("https://") => Err(Error::InvalidReference),
            Self::InterceptExtensionRead { reference, .. } | Self::Fetch { reference, .. } | Self::Request { reference, .. } => {
                if reference.is_empty() || reference.len() > MAX_REFERENCE || reference.chars().any(char::is_control) {
                    return Err(Error::InvalidReference);
                }
                Ok(None)
            }
        }
    }

    /// Check a nested request before resolving its reference.
    ///
    /// # Errors
    /// Rejects invalid messages, non-commits, wrong IDs and unexpected serials.
    pub fn validate_fetch(&self, commit: &ToPage, expected_serial: NonZeroU32) -> Result<(), Error> {
        commit.attachment_len()?;
        self.attachment_len()?;
        match (commit, self) {
            (ToPage::Commit { id, .. }, Self::Fetch { id: owner, serial, .. })
                if owner == id && *serial == expected_serial => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    /// Check a terminal reply against the browser's retained request.
    ///
    /// All evaluations accept primitive success and exception replies.
    /// Evaluation by value and polling its awaited result can also return
    /// [Self::ByValue] or [Self::ValueError]. Explicit await operations,
    /// [ToPage::EvaluateExtension] and [ToPage::PollEvaluation] accept
    /// [Self::EvaluationPending]. The host
    /// tracks which IDs remain pending for this page. World creation requires
    /// the same slot in the acknowledgement.
    /// This checks attachment metadata only. Validate sealed content separately
    /// with [`Primitive::bigint_text`], [`Utf16::decode`], [`decode_value`] or
    /// [`decode_rects`] as applicable.
    ///
    /// Nested exchanges never qualify as terminal replies. A selected
    /// node must follow the scope in preorder. The embedder checks membership
    /// and ancestry against the live tree, which these packets do not carry.
    ///
    /// # Errors
    /// Rejects invalid messages and mismatched identifiers, serials, operations or dimensions.
    pub fn validate_reply(&self, request: &ToPage) -> Result<(), Error> {
        request.attachment_len()?;
        self.attachment_len()?;
        if request.id() != self.id() { return Err(Error::UnexpectedReply); }
        match (request, self) {
            (ToPage::Retain { .. } | ToPage::CallFunction { mode: CallMode::Handle, .. },
                Self::Retained { .. } | Self::Evaluated { .. } | Self::Thrown { .. } | Self::Failed { .. }) => Ok(()),
            (ToPage::ReleaseObject { .. }, Self::ObjectReleased { .. } | Self::Failed { .. }) => Ok(()),
            (ToPage::AwaitValue { .. } | ToPage::PollEvaluation { .. } | ToPage::EvaluateExtension { .. }
                | ToPage::CallFunction { mode: CallMode::AwaitValue, .. },
                Self::EvaluationPending { .. } | Self::Evaluated { .. } | Self::Thrown { .. }
                | Self::ByValue { .. } | Self::ValueError { .. } | Self::Failed { .. }) => Ok(()),
            (ToPage::CallFunction { mode: CallMode::Value, .. }
                | ToPage::Evaluate { .. } | ToPage::EvaluateByValue { .. }
                | ToPage::EvaluateWorld { .. } | ToPage::EvaluateWorldByValue { .. },
                Self::Evaluated { .. } | Self::Thrown { .. } | Self::Failed { .. }) => Ok(()),
            (ToPage::CallFunction { mode: CallMode::Value, .. }
                | ToPage::EvaluateByValue { .. } | ToPage::EvaluateWorldByValue { .. },
                Self::ByValue { .. } | Self::ValueError { .. }) => Ok(()),
            (ToPage::Execute { .. }, Self::Executed { .. } | Self::Failed { .. }) => Ok(()),
            (_, Self::Failed { reason: Failure::Exception, .. }) => Err(Error::UnexpectedReply),
            (ToPage::ReadExtensionBlob { .. }, Self::ExtensionBlob { .. } | Self::Failed { reason: Failure::Resource, .. }) => Ok(()),
            (ToPage::CreateWorld { slot, .. } | ToPage::InstallExtension { slot, .. }, Self::WorldCreated { slot: echoed, .. })
                if slot == echoed => Ok(()),
            (ToPage::Query { scope, .. }, Self::Selected { node, .. })
                if node.is_none_or(|n| n.get() > *scope) => Ok(()),
            (ToPage::CheckRequest { serial, .. }, Self::RequestState { serial: echoed, .. })
                if serial == echoed => Ok(()),
            (ToPage::Viewport { width, height, .. } | ToPage::Reveal { width, height, .. },
                Self::Viewport { metrics, .. }) => metrics.check_viewport(*width, *height),
            (ToPage::Scroll { width, height, x, y, .. }, Self::Viewport { metrics, .. }) => {
                metrics.check_viewport(*width, *height)?;
                metrics.check_scroll(*x, *y)
            }
            (ToPage::Viewport { .. } | ToPage::Scroll { .. } | ToPage::Reveal { .. }, Self::Failed { .. })
            | (ToPage::CheckRequest { .. }, Self::Failed { .. })
            | (ToPage::CreateWorld { .. }, Self::Failed { .. })
            | (ToPage::TakeRequest { .. }, Self::Request { .. } | Self::InterceptExtensionRead { .. } | Self::Post { .. } | Self::Download { .. } | Self::Navigate { .. } | Self::NavigateUrl { .. } | Self::FragmentChanged { .. }
                | Self::Socket { .. } | Self::Worker { .. } | Self::ExtensionMessage { .. } | Self::Offscreen { .. } | Self::Notify { .. } | Self::ClientPost { .. } | Self::ManageTabs { .. } | Self::TabAction { .. } | Self::InjectScript { .. } | Self::ClosePopup { .. } | Self::RemoteFrame { .. }
                | Self::Idle { .. } | Self::Audio { .. } | Self::WakeAfter { .. } | Self::Failed { .. })
            | (ToPage::Response { .. } | ToPage::NetworkError { .. } | ToPage::Socket { .. } | ToPage::Worker { .. }
                | ToPage::SetOffscreenClient { .. } | ToPage::DeliverClient { .. }
                | ToPage::SentHeaders { .. } | ToPage::AlarmFired { .. } | ToPage::DispatchExternal { .. } | ToPage::DispatchExtension { .. } | ToPage::ExtensionMessage { .. } | ToPage::ExtensionTab { .. } | ToPage::ExtensionCommand { .. } | ToPage::ExtensionResult { .. }
                | ToPage::RemoteFrame { .. } | ToPage::WebLock { .. } | ToPage::SelectFile { .. }, Self::Completed { .. } | Self::Failed { .. })
            | (ToPage::Query { .. }, Self::Failed { .. })
            | (ToPage::LocalFrames { .. }, Self::LocalFrames { .. } | Self::Failed { .. })
            | (ToPage::Snapshot { .. } | ToPage::ObserveChanges { .. }, Self::Snapshot { .. } | Self::Failed { .. })
            | (ToPage::DrainChanges { .. }, Self::Changes { .. } | Self::Failed { .. })
            | (ToPage::DisableChanges { .. }, Self::ChangesDisabled { .. } | Self::Failed { .. })
            | (ToPage::Boxes { .. }, Self::Boxes { .. } | Self::Failed { .. })
            | (ToPage::HitTest { .. }, Self::HitTest { .. } | Self::Failed { .. })
            | (ToPage::ClientRects { .. }, Self::ClientRects { .. } | Self::Failed { .. })
            | (ToPage::ContentQuads { .. }, Self::ContentQuads { .. } | Self::Failed { .. })
            | (ToPage::InspectorBounds { .. }, Self::InspectorBounds { .. } | Self::Failed { .. })
            | (ToPage::Mouse { .. }, Self::MouseProcessed { .. } | Self::FrameInput { .. } | Self::Failed { .. })
            | (ToPage::CopySelection { .. }, Self::SelectionText { .. } | Self::Failed { .. })
            | (ToPage::Keyboard { .. }, Self::KeyboardProcessed { .. } | Self::Failed { .. })
            | (ToPage::Wheel { .. }, Self::WheelProcessed { .. } | Self::FrameInput { .. } | Self::Failed { .. })
            | (ToPage::Counters { .. }, Self::Counters { .. } | Self::Failed { .. })
            | (ToPage::HeapUsage { .. }, Self::HeapUsage { .. } | Self::Failed { .. })
            | (ToPage::SetIdentity { .. }, Self::IdentitySet { .. } | Self::Failed { .. })
            | (ToPage::CancelEvaluation { .. }, Self::EvaluationCanceled { .. } | Self::Failed { .. })
            | (ToPage::Emulate { .. }, Self::Emulated { .. } | Self::Failed { .. })
            | (ToPage::NavigateFragment { .. } | ToPage::TraverseFragment { .. }, Self::FragmentNavigated { .. } | Self::Failed { .. })
            | (ToPage::SetAddress { .. } | ToPage::SetRelayedAddress { .. } | ToPage::SetAddressWithReferrer { .. }, Self::AddressSet { .. } | Self::Failed { .. })
            | (ToPage::CollectGarbage { .. }, Self::GarbageCollected { .. } | Self::Failed { .. })
            | (ToPage::OuterHtml { .. }, Self::Serialized { .. } | Self::Failed { .. })
            | (ToPage::Commit { .. }, Self::Loaded { .. } | Self::Failed { .. })
            | (ToPage::EnableExternal { .. } | ToPage::Preload { .. } | ToPage::PreloadWorld { .. }, Self::Prepared { .. } | Self::Failed { .. })
            | (ToPage::Title { .. }, Self::Title { .. } | Self::Failed { .. })
            | (ToPage::Serialize { .. }, Self::Serialized { .. } | Self::Failed { .. })
            | (ToPage::Accessibility { .. }, Self::ByValue { .. } | Self::Failed { .. })
            | (ToPage::ResolveNode { .. }, Self::Retained { kind: ObjectKind::Node, .. } | Self::Failed { .. })
            | (ToPage::Render { .. } | ToPage::Present { .. } | ToPage::Capture { .. }, Self::Failed { .. })
            | (ToPage::Stop { .. }, Self::Stopped { .. }) => Ok(()),
            (ToPage::Render { width, height, .. } | ToPage::Present { width, height, .. }
                | ToPage::Capture { content_width: width, content_height: height, .. },
                Self::Frame { width: w, height: h, .. } | Self::Layer { layer: FrameLayer { width: w, height: h, .. }, .. })
                if width == w && height == h => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

#[cfg(test)]
mod tests;
