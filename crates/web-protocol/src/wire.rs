//! Version one starts with VP, version, direction, tag, and a nonzero u64 ID.
//! Integers are little-endian. Commit carries a u32 byte count, u16 path
//! byte count and UTF-8 path. Loaded carries a u32 byte count. Render, Present and
//! Frame carry two u32 dimensions. Failed carries a single reason byte.
//! Capture carries u32 viewport width and height, then u32 content width and height.
//! ObserveChanges, DrainChanges, DisableChanges and ChangesDisabled are empty.
//! ObserveChanges receives a Snapshot. Changes carries a u32 attachment byte count.
//! A worker carries a u64 serial followed by a u16 byte count and body.
//! Start and Register carry a length-prefixed path. Run prepends the
//! attachment length and uses the approved address. A dedicated worker's
//! length-prefixed name follows the path or address. The tag selects
//! classic (58) or module (74) for dedicated workers and classic (62)
//! or module (81) for service workers at both start and run. The environment
//! comes last. Message carries the serialized clone. Service state
//! carries one byte. Terminal events have distinct tags and empty bodies.
//! Accessibility (151) has no payload. Its ByValue array holds preorder rows
//! [parent index or null, snapshot key or null, role, name, description].
//! ResolveNode (152) takes a u32 preorder index and returns a retained Node.
//! Snapshot, Title and Serialize requests have no payload. Their replies, Evaluate,
//! Execute and Preload carry a u32 byte count. Prepared and Executed have
//! no payload. Evaluated and Thrown carry one primitive tag,
//! followed by u64 bits for numbers or a u32 byte count for strings and BigInts.
//! EvaluateByValue, AwaitValue and ByValue carry a u32 attachment byte count.
//! PollEvaluation and CancelEvaluation carry the original evaluation ID (u64).
//! EvaluationPending and EvaluationCanceled have no payload.
//! CreateWorld and WorldCreated carry a single slot byte. EvaluateWorld
//! and EvaluateWorldByValue carry a slot byte and a u32 script byte count.
//! PreloadWorld uses the same encoding before document commit.
//! ValueError carries a single value failure code.
//! Nested messages begin with a nonzero u32 serial. Fetch adds a destination
//! byte and u16-length UTF-8 reference. Fetched uses Commit's payload after
//! the serial. FetchFailed carries one failure code after the serial.
//! Query carries a u32 scope and byte count. OuterHtml carries a u32 node.
//! SelectFile carries a u32 document key, a u32 byte count and a basename.
//! HitTest carries two u32 dimensions and u32 x and y, returning a u32 hit
//! number (zero for no hit). ClientRects, ContentQuads and InspectorBounds
//! carry two u32 dimensions and a u32 node number. Replies carry a u32
//! attachment length for the sealed rectangle list.
//! Boxes requests carry two u32 dimensions and replies a u32 byte count.
//! Mouse carries two u32 dimensions, little-endian binary64 x and y, an
//! action byte and a click count byte. MouseProcessed has no payload.
//! Keyboard carries either 0 followed by u16-length-prefixed UTF-8 text
//! or a phase (1 raw down, 2 down, 3 character, 4 up) and one ASCII key
//! byte. Enter uses CR. Phases 5 and 6 are Ctrl+A down (with the selectAll
//! editing command) and up respectively, each followed by the key byte 'a'.
//! Backspace uses BS only in phases 2 and 4. Phases 7, 8 and 9 carry
//! uppercase ASCII letters for Shift raw down, character and up.
//! KeyboardProcessed has no payload.
//! CopySelection has no payload. SelectionText and keyboard phase 10 (paste)
//! carry a u16 byte length followed by up to 4096 UTF-8 bytes.
//! Wheel carries two u32 viewport dimensions and four little-endian binary64
//! values (x, y, deltaX, deltaY). WheelProcessed has no payload.
//! A remote hit instead returns FrameInput (88), two child-local u32
//! coordinates. It is valid only in reply to Mouse or Wheel.
//! TakeRequest, Idle and Completed have no payload. WakeAfter carries one
//! nonzero u32 delay in milliseconds. Audio (146) carries the same
//! delay followed by exactly [crate::AUDIO_BYTES] inline bytes.
//! Request carries a nonzero
//! u64 serial and a u16-length UTF-8 reference. Tags 16 (fetch), 45 (style),
//! 46 (script) and 143 (local extension read) use the same layout.
//! NetworkError carries only that serial. Response adds a u16 status
//! and u32 byte count after the serial.
//! Tags 17 (UTF-8), 46 (application/wasm), 139 (image/png) and 142
//! (application/json) share this layout. Text and JSON require valid UTF-8.
//! Only the host chooses a response format.
//! Socket tags carry a document-local u64 serial and a u16-length body.
//! The tag selects text (52), binary (53), a close (54), open (55), abort
//! (56) or a byte acknowledgement (57, browser only). A close body is empty
//! or a u16 status and UTF-8 reason. The page supplies a UTF-8 path on open.
//! The browser supplies a u32 on acknowledgement. Other bodies are empty.
//! Navigate is a u16-length UTF-8 path with optional query. Reply tags
//! 47 and 48 select push and replace respectively. NavigateUrl carries a
//! u16-length absolute HTTP address with reply tags 65 and 66.
//! FragmentChanged (154 push, 155 replace) uses the same inline layout for
//! a committed same-document fragment address, never a network request.
//! CheckRequest carries a nonzero u64 serial. RequestState echoes that serial
//! followed by a single state byte.
//! Counters requests have no payload. Replies carry u32 node and listener counts.
//! Cookie messages begin with a nonzero u32 cookie serial. WriteCookie and
//! CookieValue append a u32 byte count. CookieFailed appends one reason byte.
//! ReadCookie and CookieWritten carry only the serial.
//! ReadExtensionSetting (82) and WriteExtensionSettings (83) carry a
//! nonzero u32 storage serial and a u32 byte count for the key or JSON object.
//! Post (123) carries a u64 request serial, u8 media type, u32 attachment
//! length and u16-prefixed relative path. Every body uses a sealed file.
//! Download (122) replies to TakeRequest with a u32 attachment length,
//! then a u16-prefixed blob URL and u16-prefixed suggested filename in
//! UTF-8. The attachment holds raw bytes, including for an empty file.
//! WebLock (119) uses a storage exchange serial and a one-byte operation.
//! Acquire (1 exclusive, 2 shared, 3 and 4 conditional, 5 steal) carries a
//! nonzero renderer-local number and the name and client byte counts.
//! Abort (6) and release (7) carry the number. Retire (8) carries the
//! client byte count. Query (9) has no fields. The browser sends grant
//! (120) or stolen (121) with the request number in a separate turn.
//!
//! QueryActiveTab (84) and OpenExtensionOptions (85) carry only a nonzero
//! u32 serial. They share storage's serial, reply and transfer budget.
//! Success is Text (UTF-16LE JSON tab list) or Done respectively.
//! RunExtension (86, or 158 with the manifest's wasm-unsafe-eval grant)
//! uses the worker envelope, browser to process only.
//! Two u32 lengths (total, preload) and the installed URL describe one sealed
//! script attachment. ExtensionMessage (87) has a slot byte (zero for a
//! package page or worker), nonzero u32 serial and u16-sized UTF-8 JSON.
//! Unanswered (116) uses the same slot and serial with empty text. It
//! travels from a worker through the browser to the sending document.
//! Broadcast (117) and DocumentReply (118) reuse that envelope with slot
//! zero. The host assigns a fresh serial per destination document. Only
//! the document may return a reply and empty text means no response.
//! SentHeaders (129) carries a positive tab number and a u16-length
//! UTF-8 JSON record. No page can send this notification.
//! Optional HTTPS host queries (159), requests (160) and removals (161)
//! carry zero world slot, nonzero serial and one u16-length match pattern.
//! Only the sending channel establishes whether the sender is a package
//! document or its worker. Neither a packet nor its pattern grants access.
//! AlarmGet (147) and AlarmCreate (148) travel only from a worker and use
//! the ExtensionMessage slot, serial and u16-length UTF-8 name layout.
//! Create appends u32 delay and period milliseconds; zero period is one-shot.
//! AlarmFired (149) travels only from the browser, with u16-length name,
//! u64 scheduled Unix-epoch milliseconds and u32 period. Names are nonempty
//! and bounded, delays and nonzero periods are at least 30000 milliseconds.
//! The worker operations use ExtensionResult; delivery expects Completed.
//! EnableExternal (127) is empty. DispatchExternal (128) carries the
//! serial and sending tab as nonzero u32s, then the committed URL and
//! message JSON as two u16-length UTF-8 strings.
//! DispatchExtension (89) sends a nonzero u32 serial, browser-assigned
//! u32 tab number (zero for a popup) and u16-sized UTF-8 JSON to the worker.
//! InstallExtension (90) and EvaluateExtension (91) have the same fields
//! as EvaluateWorld. Worker file (92) and function (93) requests use a
//! nonzero u32 serial, nonzero u32 tab and u16-sized UTF-8 name or source.
//! ExtensionResult (94) echoes the serial followed by u16-sized UTF-8 JSON.
//! Get and set title (105/106), badge text (107/108) and background
//! (109/110), and tab lookup (111) carry a nonzero u32 serial and
//! positive signed-range u32 tab.
//! Only setters append data. Text uses u16-sized UTF-8 and color is four
//! straight RGBA bytes.
//! SetOffscreenClient (136) has a presence byte and, when set, a
//! document ID and URL. ClientPost (137) carries a u32 attachment
//! length. DeliverClient (138) adds the host's worker URL after it.
//! Offscreen download (133) carries a worker serial, blob URL and basename.
//! ReadExtensionBlob (134) carries only the URL. ExtensionBlob (135)
//! returns a u32 attachment length. The browser owns the file name.
//! Offscreen carries the worker's nonzero u32 serial for context discovery
//! (130), creation with a length-prefixed extension URL (131), or close (132).
//! WriteClipboard (145) is an extension message from an isolated world.
//! It carries a nonzero world slot, serial and u16-sized UTF-8 text.
//! Notify (144) carries a nonzero u32 serial, then u16-sized UTF-8
//! title, message and packaged icon URL. The host owns presentation.
//! ManageTabs starts with the nonzero u32 worker serial. Query (112)
//! has no more data, open (113) adds a u16-sized extension URL, and
//! activate (114) and focus (115) add a positive signed-range u32
//! tab number or window number respectively.
//! All-frames file (95) and main-world file (96) use the same fields as
//! the top-frame isolated file. ClosePopup (97) has no payload.
//! ExtensionTab (98) carries the tab and window as positive signed-range
//! u32s, then a byte for loading (1), complete (2) or removal (3).
//! ExtensionCommand (150) is browser-to-worker only: positive signed-range
//! u32 tab and window numbers followed by a u16-length command name of 1 to
//! 64 ASCII alphanumeric, dash or underscore bytes. It expects Completed.
//! Port connect, post and disconnect use the ExtensionMessage layout
//! (99 to 101) or DispatchExtension layout (102 to 104). A connect carries
//! the name and only travels from a document to its installed worker via
//! the browser. Posts carry JSON. A disconnect's string must be empty.
//! LocalStorage, SessionStorage and StorageResult carry a nonzero u32 serial and one tag byte.
//! Key adds a u32 index. Get and Remove add a u32 key byte count. Set adds
//! u32 key then value byte counts. Length and Text results add a u32 key
//! count or byte count respectively. Other storage variants add no fields.
//! SetIdentity carries u16-prefixed UTF-8 user agent and platform, then a u8
//! language count and that many u16-prefixed UTF-8 strings. IdentitySet is empty.
//! Emulate carries u32 width and height followed by u16-prefixed ASCII locale
//! and time zone identifiers. Emulated is empty.
//! SetAddress, SetRelayedAddress (141) and NavigateFragment carry the u32 byte count of the UTF-8
//! address. SetAddressWithReferrer (67) adds a length-prefixed HTTP or HTTPS
//! referrer after that count. TraverseFragment (153) carries a u32 sealed
//! address byte count followed by an i32 nonzero history delta (-49..=49).
//! AddressSet and FragmentNavigated are empty.
//! Retain (77) carries a u32 source length, ObjectReleased (79) acknowledges
//! ReleaseObject's (79) u64 result number. Retained (77) carries one kind
//! byte. CallFunction (78) carries a u64 receiver number (zero for the
//! global), u32 declaration length, result mode byte and u8 argument count.
//! The argument tags are undefined (0), earlier object (1 + u64) and JSON
//! (2 + u32 length). The declaration and JSON lengths are UTF-16LE byte
//! counts in one sealed attachment.
//! LocalFrames (76) asks for the live local children with no payload.
//! Its reply starts with a u8 count, then a u64 navigable key, u8
//! document kind (0 blank, 1 inline, 2 fetched with a u32 serial)
//! and u16-prefixed UTF-8 name for each child in tree order.
//! RemoteFrame post (68) carries a u16-prefixed checked IPC record in
//! either direction. Loaded (69), remove (71), reload (72) and the child
//! beforeunload check (75) have no payload. Open (70) carries u32 viewport
//! width and height, then a u16-prefixed absolute URL. Remote frame
//! messages carry no routing fields or file descriptors. Layer (73) carries two u32 dimensions and
//! the child's i32 left and top offsets in the sealed parent image.
//! HeapUsage requests, CollectGarbage and GarbageCollected have no payload.
//! HeapUsage replies carry u32 used bytes followed by u32 allocated bytes.
//! Viewport, Scroll and Reveal carry u32 outer dimensions. Scroll appends
//! u32 x and y. Reveal appends a u32 node. Viewport replies carry u32 client
//! width and height, content width and height, then x and y in CSS pixels.
//! Selected carries a u32 element index or zero for no match.

use crate::{
    CookieFailure, Destination, Error, Failure, FetchFailure, FromPage, Identity, MAX_PACKET,
    LockCommand, LockMode, LockNotice,
    KeyboardInput, MAX_RESOURCE_PACKET, MouseAction, MouseInput, NavigationMode, Primitive, RequestKind, RequestState, ResponseFormat, StorageRequest,
    CallArgument, CallMode, MAX_CALL_ARGUMENTS, ObjectKind,
    FrameDocument, LocalFrame, MAX_LOCAL_FRAMES,
    FrameAction, FrameEvent, FrameLayer, FrameMessage, FrameViewport, SocketAction, SocketClose, SocketEvent, StorageResult, ToPage, ValueFailure, ViewportMetrics, WheelInput, ServiceState, WorkerAction, WorkerEvent, WorkerExit, WorkerKind, WorldSlot, BasicNotification, ExtensionAction, ExtensionHostAction, ExtensionMessage, ExtensionPayload, ExtensionScript, ExtensionTabs, TabEvent, OffscreenClient, OffscreenRequest, WebsiteSender,
};
use std::num::{NonZeroU32, NonZeroU64};

const MAGIC: [u8; 3] = *b"VP\x01";
pub(super) const HEADER: usize = MAGIC.len() + 1 + 1 + 8;

#[derive(Clone, Copy)]
#[repr(u8)]
enum Direction { To = 1, From = 2 }

const COMMIT: u8 = 1;
const RENDER: u8 = 2;
const STOP: u8 = 3;
const EVALUATE: u8 = 4;
const GET_TITLE: u8 = 5;
const SERIALIZE: u8 = 6;
const FETCHED: u8 = 7;
const FETCH_FAILED: u8 = 8;
const PRELOAD: u8 = 9;
const EXECUTE: u8 = 10;
const GET_SNAPSHOT: u8 = 11;
const QUERY: u8 = 12;
const OUTER_HTML: u8 = 13;
const GET_BOXES: u8 = 14;
const MOUSE: u8 = 15;
const TAKE_REQUEST: u8 = 16;
const RESPONSE: u8 = 17;
const NETWORK_ERROR: u8 = 18;
const GET_COUNTERS: u8 = 19;
const HIT_TEST: u8 = 20;
const GET_RECTS: u8 = 21;
const CHECK_REQUEST: u8 = 22;
const GET_VIEWPORT: u8 = 23;
const SCROLL: u8 = 24;
const REVEAL: u8 = 25;
const GET_HEAP_USAGE: u8 = 26;
const COLLECT_GARBAGE: u8 = 27;
const CAPTURE: u8 = 28;
const SET_IDENTITY: u8 = 29;
const COOKIE_VALUE: u8 = 30;
const COOKIE_WRITTEN: u8 = 31;
const COOKIE_FAILED: u8 = 32;
const WHEEL: u8 = 33;
const SET_ADDRESS: u8 = 34;
const STORAGE_RESULT: u8 = 35;
const EVALUATE_BY_VALUE: u8 = 36;
const GET_CONTENT_QUADS: u8 = 37;
const GET_INSPECTOR_BOUNDS: u8 = 38;
const CREATE_WORLD: u8 = 39;
const EVALUATE_WORLD: u8 = 40;
const EVALUATE_WORLD_BY_VALUE: u8 = 41;
const OBSERVE_CHANGES: u8 = 42;
const DRAIN_CHANGES: u8 = 43;
const DISABLE_CHANGES: u8 = 44;
const KEYBOARD: u8 = 45;
const WASM_RESPONSE: u8 = 46;
const EMULATE: u8 = 47;
const AWAIT_VALUE: u8 = 48;
const POLL_EVALUATION: u8 = 49;
const CANCEL_EVALUATION: u8 = 50;
const NAVIGATE_FRAGMENT: u8 = 51;
const SET_ADDRESS_WITH_REFERRER: u8 = 67;
const FRAME_POST: u8 = 68;
const FRAME_LOADED: u8 = 69;
const FRAME_OPEN: u8 = 70;
const FRAME_REMOVE: u8 = 71;
const FRAME_RELOAD: u8 = 72;
const FRAME_BEFORE_UNLOAD: u8 = 75;
const LOCAL_FRAMES: u8 = 76;
const RETAIN: u8 = 77;
const CALL_FUNCTION: u8 = 78;
const RELEASE_OBJECT: u8 = 79;
const PRELOAD_WORLD: u8 = 80;
const LAYER: u8 = 73;

const LOADED: u8 = 1;
const FRAME: u8 = 2;
const FAILED: u8 = 3;
const STOPPED: u8 = 4;
const EVALUATED: u8 = 5;
const TITLE: u8 = 6;
const THROWN: u8 = 7;
const SERIALIZED: u8 = 8;
const FETCH: u8 = 9;
const PREPARED: u8 = 10;
const EXECUTED: u8 = 11;
const SNAPSHOT: u8 = 12;
const SELECTED: u8 = 13;
const BOXES: u8 = 14;
const MOUSE_PROCESSED: u8 = 15;
const REQUEST: u8 = 16;
const IDLE: u8 = 17;
const COMPLETED: u8 = 18;
const COUNTERS: u8 = 19;
const HIT: u8 = 20;
const RECTS: u8 = 21;
const REQUEST_STATE: u8 = 22;
const VIEWPORT: u8 = 23;
const HEAP_USAGE: u8 = 24;
const GARBAGE_COLLECTED: u8 = 25;
const IDENTITY_SET: u8 = 26;
const READ_COOKIE: u8 = 27;
const WRITE_COOKIE: u8 = 28;
const WHEEL_PROCESSED: u8 = 29;
const ADDRESS_SET: u8 = 30;
const LOCAL_STORAGE: u8 = 31;
const BY_VALUE: u8 = 32;
const VALUE_ERROR: u8 = 33;
const CONTENT_QUADS: u8 = 34;
const INSPECTOR_BOUNDS: u8 = 35;
const WORLD_CREATED: u8 = 36;
const CHANGES: u8 = 37;
const CHANGES_DISABLED: u8 = 38;
const WAKE_AFTER: u8 = 39;
const KEYBOARD_PROCESSED: u8 = 40;
const EMULATED: u8 = 41;
const EVALUATION_PENDING: u8 = 42;
const EVALUATION_CANCELED: u8 = 43;
const FRAGMENT_NAVIGATED: u8 = 44;
const STYLE_REQUEST: u8 = 45;
const SCRIPT_REQUEST: u8 = 46;
const NAVIGATION_PUSH: u8 = 47;
const NAVIGATION_REPLACE: u8 = 48;

const SOCKET_TEXT: u8 = 52;
const SOCKET_BINARY: u8 = 53;
const SOCKET_CLOSE: u8 = 54;
const SOCKET_OPEN: u8 = 55;
const SOCKET_ABORT: u8 = 56;
const SOCKET_SENT: u8 = 57;
const WORKER_START: u8 = 58;
const MODULE_START: u8 = 74;
const WORKER_MESSAGE: u8 = 59;
const WORKER_STOP: u8 = 60;
const WORKER_FAILURE: u8 = 61;
const REGISTER_SERVICE: u8 = 62;
const REGISTER_MODULE: u8 = 81;
const READ_EXTENSION_SETTING: u8 = 82;
const WRITE_EXTENSION_SETTINGS: u8 = 83;
const QUERY_ACTIVE_TAB: u8 = 84;
const OPEN_EXTENSION_OPTIONS: u8 = 85;
const RUN_EXTENSION: u8 = 86;
const EXTENSION_MESSAGE: u8 = 87;
const FRAME_INPUT: u8 = 88;
const DISPATCH_EXTENSION: u8 = 89;
const INSTALL_EXTENSION: u8 = 90;
const EVALUATE_EXTENSION: u8 = 91;
const INJECT_FILE: u8 = 92;
const INJECT_FUNCTION: u8 = 93;
const EXTENSION_RESULT: u8 = 94;
const INJECT_ALL_FRAMES_FILE: u8 = 95;
const INJECT_MAIN_FILE: u8 = 96;
const CLOSE_POPUP: u8 = 97;
const EXTENSION_TAB: u8 = 98;
const PORT_CONNECT: u8 = 99;
const PORT_POST: u8 = 100;
const PORT_DISCONNECT: u8 = 101;
const DISPATCH_CONNECT: u8 = 102;
const DISPATCH_POST: u8 = 103;
const DISPATCH_DISCONNECT: u8 = 104;
const GET_ACTION_TITLE: u8 = 105;
const SET_TITLE: u8 = 106;
const GET_BADGE_TEXT: u8 = 107;
const SET_BADGE_TEXT: u8 = 108;
const GET_BADGE_BACKGROUND: u8 = 109;
const SET_BADGE_BACKGROUND: u8 = 110;
const GET_EXTENSION_TAB: u8 = 111;
const QUERY_TABS: u8 = 112;
const OPEN_EXTENSION_PAGE: u8 = 113;
const ACTIVATE_TAB: u8 = 114;
const FOCUS_WINDOW: u8 = 115;
const UNANSWERED: u8 = 116;
const BROADCAST: u8 = 117;
const DOCUMENT_REPLY: u8 = 118;
const WEB_LOCK: u8 = 119;
const LOCK_GRANT: u8 = 120;
const LOCK_STOLEN: u8 = 121;
const DOWNLOAD: u8 = 122;
const POST: u8 = 123;
const POST_REDIRECT: u8 = 124;
const SELECT_FILE: u8 = 125;
const SESSION_STORAGE: u8 = 126;
const ENABLE_EXTERNAL: u8 = 127;
const DISPATCH_EXTERNAL: u8 = 128;
const SENT_HEADERS: u8 = 129;
const OFFSCREEN_CONTEXTS: u8 = 130;
const OFFSCREEN_CREATE: u8 = 131;
const OFFSCREEN_CLOSE: u8 = 132;
const OFFSCREEN_DOWNLOAD: u8 = 133;
const READ_EXTENSION_BLOB: u8 = 134;
const EXTENSION_BLOB: u8 = 135;
const SET_OFFSCREEN_CLIENT: u8 = 136;
const CLIENT_POST: u8 = 137;
const DELIVER_CLIENT: u8 = 138;
const PNG_RESPONSE: u8 = 139;
const PRESENT: u8 = 140;
const SET_RELAYED_ADDRESS: u8 = 141;
const JSON_RESPONSE: u8 = 142;
const INTERCEPT_EXTENSION_READ: u8 = 143;
const NOTIFY: u8 = 144;
const WRITE_CLIPBOARD: u8 = 145;
const AUDIO: u8 = 146;
const ALARM_GET: u8 = 147;
const ALARM_CREATE: u8 = 148;
const ALARM_FIRED: u8 = 149;
const EXTENSION_COMMAND: u8 = 150;
const ACCESSIBILITY: u8 = 151;
const RESOLVE_NODE: u8 = 152;
const TRAVERSE_FRAGMENT: u8 = 153;
const FRAGMENT_CHANGED_PUSH: u8 = 154;
const FRAGMENT_CHANGED_REPLACE: u8 = 155;
const COPY_SELECTION: u8 = 156;
const SELECTION_TEXT: u8 = 157;
const RUN_EXTENSION_WASM: u8 = 158;
const HOST_CONTAINS: u8 = 159;
const HOST_REQUEST: u8 = 160;
const HOST_REMOVE: u8 = 161;
const SERVICE_STATE: u8 = 63;
const INVALID_SCRIPT_TYPE: u8 = 64;
const NAVIGATION_URL_PUSH: u8 = 65;
const NAVIGATION_URL_REPLACE: u8 = 66;

fn worker_tag(kind: &WorkerKind, body: &mut Vec<u8>) -> Result<u8, Error> {
    match kind {
        WorkerKind::Dedicated(name) | WorkerKind::DedicatedModule(name) => {
            append_text(body, name)?;
            Ok(if kind.is_module() { MODULE_START } else { WORKER_START })
        }
        WorkerKind::Service => Ok(REGISTER_SERVICE),
        WorkerKind::ServiceModule => Ok(REGISTER_MODULE),
    }
}

fn worker_kind(tag: u8, body: &mut Reader<'_>) -> Result<WorkerKind, Error> {
    match tag {
        WORKER_START => Ok(WorkerKind::Dedicated(body.text()?)),
        MODULE_START => Ok(WorkerKind::DedicatedModule(body.text()?)),
        REGISTER_SERVICE => Ok(WorkerKind::Service),
        REGISTER_MODULE => Ok(WorkerKind::ServiceModule),
        _ => Err(Error::InvalidWorker),
    }
}

fn service_byte(state: ServiceState) -> u8 {
    match state {
        ServiceState::Installing => 1,
        ServiceState::Active { claimed: false } => 2,
        ServiceState::Active { claimed: true } => 3,
    }
}

fn service_state(data: &[u8]) -> Result<ServiceState, Error> {
    match data {
        [1] => Ok(ServiceState::Installing),
        [2] => Ok(ServiceState::Active { claimed: false }),
        [3] => Ok(ServiceState::Active { claimed: true }),
        _ => Err(Error::InvalidWorker),
    }
}

impl RequestState {
    const LIVE: u8 = 1;
    const ABORTED: u8 = 2;

    fn code(self) -> u8 {
        match self {
            Self::Live => Self::LIVE,
            Self::Aborted => Self::ABORTED,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        match code {
            Self::LIVE => Ok(Self::Live),
            Self::ABORTED => Ok(Self::Aborted),
            _ => Err(Error::UnknownRequestState(code)),
        }
    }
}

impl MouseAction {
    const MOVE: u8 = 1;
    const PRESS: u8 = 2;
    const RELEASE: u8 = 3;

    fn bytes(self) -> [u8; 2] {
        match self {
            Self::Move => [Self::MOVE, 0],
            Self::Press { click_count } => [Self::PRESS, click_count],
            Self::Release { click_count } => [Self::RELEASE, click_count],
        }
    }

    fn decode(bytes: [u8; 2]) -> Result<Self, Error> {
        match bytes {
            [Self::MOVE, 0] => Ok(Self::Move),
            [Self::PRESS, click_count] => Ok(Self::Press { click_count }),
            [Self::RELEASE, click_count] => Ok(Self::Release { click_count }),
            _ => Err(Error::InvalidMouseInput),
        }
    }
}

impl Destination {
    const STYLE: u8 = 1;
    const CLASSIC_SCRIPT: u8 = 2;
    const IMAGE: u8 = 3;
    const CHILD_DOCUMENT: u8 = 4;
    const FONT: u8 = 5;

    fn code(self) -> u8 {
        match self {
            Self::Style => Self::STYLE,
            Self::ClassicScript => Self::CLASSIC_SCRIPT,
            Self::Image => Self::IMAGE,
            Self::ChildDocument => Self::CHILD_DOCUMENT,
            Self::Font => Self::FONT,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        match code {
            Self::STYLE => Ok(Self::Style),
            Self::CLASSIC_SCRIPT => Ok(Self::ClassicScript),
            Self::IMAGE => Ok(Self::Image),
            Self::CHILD_DOCUMENT => Ok(Self::ChildDocument),
            Self::FONT => Ok(Self::Font),
            _ => Err(Error::UnknownDestination(code)),
        }
    }
}

fn storage_packet(
    direction: Direction, tag: u8, id: NonZeroU64, serial: NonZeroU32, code: u8, fields: &[u32],
) -> Vec<u8> {
    let mut out = header(direction, tag, id, 5 + std::mem::size_of_val(fields));
    out.extend_from_slice(&serial.get().to_le_bytes());
    out.push(code);
    for field in fields { out.extend_from_slice(&field.to_le_bytes()); }
    out
}

impl LockCommand {
    const EXCLUSIVE: u8 = 1;
    const SHARED: u8 = 2;
    const TRY_EXCLUSIVE: u8 = 3;
    const TRY_SHARED: u8 = 4;
    const STEAL: u8 = 5;
    const ABORT: u8 = 6;
    const RELEASE: u8 = 7;
    const RETIRE: u8 = 8;
    const QUERY: u8 = 9;

    fn packet(self, id: NonZeroU64, serial: NonZeroU32) -> Vec<u8> {
        let packet = |code, fields: &[u32]| storage_packet(Direction::From, WEB_LOCK, id, serial, code, fields);
        match self {
            Self::Acquire { number, mode, name_bytes, client_bytes } => {
                let code = match mode {
                    LockMode::Exclusive => Self::EXCLUSIVE,
                    LockMode::Shared => Self::SHARED,
                    LockMode::TryExclusive => Self::TRY_EXCLUSIVE,
                    LockMode::TryShared => Self::TRY_SHARED,
                    LockMode::Steal => Self::STEAL,
                };
                packet(code, &[number.get(), name_bytes, client_bytes])
            }
            Self::Abort(number) => packet(Self::ABORT, &[number.get()]),
            Self::Release(number) => packet(Self::RELEASE, &[number.get()]),
            Self::Retire { client_bytes } => packet(Self::RETIRE, &[client_bytes]),
            Self::Query => packet(Self::QUERY, &[]),
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        let mode = match reader.byte()? {
            Self::EXCLUSIVE => LockMode::Exclusive,
            Self::SHARED => LockMode::Shared,
            Self::TRY_EXCLUSIVE => LockMode::TryExclusive,
            Self::TRY_SHARED => LockMode::TryShared,
            Self::STEAL => LockMode::Steal,
            Self::ABORT => return Ok(Self::Abort(reader.serial()?)),
            Self::RELEASE => return Ok(Self::Release(reader.serial()?)),
            Self::RETIRE => return Ok(Self::Retire { client_bytes: reader.number()? }),
            Self::QUERY => return Ok(Self::Query),
            code => return Err(Error::UnknownStorageRequest(code)),
        };
        Ok(Self::Acquire { number: reader.serial()?, mode, name_bytes: reader.number()?, client_bytes: reader.number()? })
    }
}

impl StorageRequest {
    const LENGTH: u8 = 1;
    const KEY: u8 = 2;
    const GET: u8 = 3;
    const SET: u8 = 4;
    const REMOVE: u8 = 5;
    const CLEAR: u8 = 6;

    fn packet(self, tag: u8, id: NonZeroU64, serial: NonZeroU32) -> Vec<u8> {
        let packet = |code, fields: &[u32]| storage_packet(Direction::From, tag, id, serial, code, fields);
        match self {
            Self::Length => packet(Self::LENGTH, &[]),
            Self::Key { index } => packet(Self::KEY, &[index]),
            Self::Get { key_bytes } => packet(Self::GET, &[key_bytes]),
            Self::Set { key_bytes, value_bytes } => packet(Self::SET, &[key_bytes, value_bytes]),
            Self::Remove { key_bytes } => packet(Self::REMOVE, &[key_bytes]),
            Self::Clear => packet(Self::CLEAR, &[]),
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match reader.byte()? {
            Self::LENGTH => Self::Length,
            Self::KEY => Self::Key { index: reader.number()? },
            Self::GET => Self::Get { key_bytes: reader.number()? },
            Self::SET => Self::Set { key_bytes: reader.number()?, value_bytes: reader.number()? },
            Self::REMOVE => Self::Remove { key_bytes: reader.number()? },
            Self::CLEAR => Self::Clear,
            code => return Err(Error::UnknownStorageRequest(code)),
        })
    }
}

impl StorageResult {
    const LENGTH: u8 = 1;
    const TEXT: u8 = 2;
    const MISSING: u8 = 3;
    const DONE: u8 = 4;
    const DENIED: u8 = 5;
    const QUOTA: u8 = 6;
    const LIMIT: u8 = 7;
    const INTERNAL: u8 = 8;

    fn packet(self, id: NonZeroU64, serial: NonZeroU32) -> Vec<u8> {
        let packet = |code, fields: &[u32]| storage_packet(Direction::To, STORAGE_RESULT, id, serial, code, fields);
        match self {
            Self::Length(count) => packet(Self::LENGTH, &[count]),
            Self::Text { bytes } => packet(Self::TEXT, &[bytes]),
            Self::Missing => packet(Self::MISSING, &[]),
            Self::Done => packet(Self::DONE, &[]),
            Self::Denied => packet(Self::DENIED, &[]),
            Self::Quota => packet(Self::QUOTA, &[]),
            Self::Limit => packet(Self::LIMIT, &[]),
            Self::Internal => packet(Self::INTERNAL, &[]),
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(match reader.byte()? {
            Self::LENGTH => Self::Length(reader.number()?),
            Self::TEXT => Self::Text { bytes: reader.number()? },
            Self::MISSING => Self::Missing,
            Self::DONE => Self::Done,
            Self::DENIED => Self::Denied,
            Self::QUOTA => Self::Quota,
            Self::LIMIT => Self::Limit,
            Self::INTERNAL => Self::Internal,
            code => return Err(Error::UnknownStorageResult(code)),
        })
    }
}

impl CookieFailure {
    fn code(self) -> u8 {
        match self {
            Self::Denied => 1,
            Self::Limit => 2,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        [Self::Denied, Self::Limit].into_iter()
            .find(|reason| reason.code() == code).ok_or(Error::UnknownFailure(code))
    }
}

impl FetchFailure {
    fn from_code(code: u8) -> Result<Self, Error> {
        match Failure::from_code(code)? {
            Failure::Unsupported => Ok(Self::Unsupported),
            Failure::Resource => Ok(Self::Resource),
            Failure::Limit => Ok(Self::Limit),
            Failure::Internal => Ok(Self::Internal),
            Failure::Exception | Failure::Interrupted => Err(Error::UnknownFailure(code)),
        }
    }
}

impl Primitive {
    const UNDEFINED: u8 = 1;
    const NULL: u8 = 2;
    const FALSE: u8 = 3;
    const TRUE: u8 = 4;
    const NUMBER: u8 = 5;
    const STRING: u8 = 6;
    const BIGINT: u8 = 7;

    fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        match reader.byte()? {
            Self::UNDEFINED => Ok(Self::Undefined),
            Self::NULL => Ok(Self::Null),
            Self::FALSE => Ok(Self::Boolean(false)),
            Self::TRUE => Ok(Self::Boolean(true)),
            Self::NUMBER => Ok(Self::Number(u64::from_le_bytes(reader.read()?))),
            Self::STRING => Ok(Self::String { bytes: reader.number()? }),
            Self::BIGINT => Ok(Self::BigInt { bytes: reader.number()? }),
            tag => Err(Error::UnknownPrimitive(tag)),
        }
    }

    fn reply(self, tag: u8, id: NonZeroU64) -> Vec<u8> {
        let mut out = header(Direction::From, tag, id, 9);
        match self {
            Self::Undefined => out.push(Self::UNDEFINED),
            Self::Null => out.push(Self::NULL),
            Self::Boolean(false) => out.push(Self::FALSE),
            Self::Boolean(true) => out.push(Self::TRUE),
            Self::Number(bits) => {
                out.push(Self::NUMBER);
                out.extend_from_slice(&bits.to_le_bytes());
            }
            Self::String { bytes } => {
                out.push(Self::STRING);
                out.extend_from_slice(&bytes.to_le_bytes());
            }
            Self::BigInt { bytes } => {
                out.push(Self::BIGINT);
                out.extend_from_slice(&bytes.to_le_bytes());
            }
        }
        out
    }
}

impl ValueFailure {
    fn code(self) -> u8 {
        match self {
            Self::Chain => 1,
            Self::Unsupported => 2,
            Self::Internal => 3,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        [Self::Chain, Self::Unsupported, Self::Internal].into_iter()
            .find(|reason| reason.code() == code).ok_or(Error::UnknownFailure(code))
    }
}

impl Failure {
    fn code(self) -> u8 {
        match self {
            Self::Unsupported => 1,
            Self::Resource => 2,
            Self::Limit => 3,
            Self::Internal => 4,
            Self::Exception => 5,
            Self::Interrupted => 6,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        [Self::Unsupported, Self::Resource, Self::Limit, Self::Internal, Self::Exception, Self::Interrupted]
            .into_iter().find(|reason| reason.code() == code).ok_or(Error::UnknownFailure(code))
    }
}

fn header(direction: Direction, tag: u8, id: NonZeroU64, payload: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload);
    out.extend_from_slice(&MAGIC);
    out.push(direction as u8);
    out.push(tag);
    out.extend_from_slice(&id.get().to_le_bytes());
    out
}

fn frame_post(direction: Direction, id: NonZeroU64, message: &FrameMessage) -> Vec<u8> {
    let bytes = message.bytes();
    let mut out = header(direction, FRAME_POST, id, 2 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

fn extension_packet(direction: Direction, id: NonZeroU64, message: &ExtensionMessage) -> Result<Vec<u8>, Error> {
    let tag = match message.payload {
        ExtensionPayload::Message(_) => EXTENSION_MESSAGE,
        ExtensionPayload::AlarmGet(_) => ALARM_GET,
        ExtensionPayload::AlarmCreate { .. } => ALARM_CREATE,
        ExtensionPayload::Connect(_) => PORT_CONNECT,
        ExtensionPayload::Post(_) => PORT_POST,
        ExtensionPayload::Broadcast(_) => BROADCAST,
        ExtensionPayload::DocumentReply(_) => DOCUMENT_REPLY,
        ExtensionPayload::Unanswered => UNANSWERED,
        ExtensionPayload::WriteClipboard(_) => WRITE_CLIPBOARD,
        ExtensionPayload::HostPermission { action, .. } => match action {
            ExtensionHostAction::Contains => HOST_CONTAINS,
            ExtensionHostAction::Request => HOST_REQUEST,
            ExtensionHostAction::Remove => HOST_REMOVE,
        },
        ExtensionPayload::Disconnect => PORT_DISCONNECT,
    };
    let mut out = header(direction, tag, id, 7 + message.payload.text().len());
    out.push(message.slot.map_or(0, WorldSlot::get));
    out.extend_from_slice(&message.serial.get().to_le_bytes());
    append_text(&mut out, message.payload.text())?;
    if let ExtensionPayload::AlarmCreate { delay_ms, period_ms, .. } = message.payload {
        out.extend_from_slice(&delay_ms.to_le_bytes());
        out.extend_from_slice(&period_ms.to_le_bytes());
    }
    Ok(out)
}

fn serial_packet(direction: Direction, id: NonZeroU64, serial: NonZeroU64, tag: u8, data: &[u8]) -> Vec<u8> {
    let mut out = header(direction, tag, id, 10 + data.len());
    out.extend_from_slice(&serial.get().to_le_bytes());
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn socket_close(direction: Direction, id: NonZeroU64, serial: NonZeroU64, close: &Option<SocketClose>) -> Vec<u8> {
    let Some(close) = close else { return serial_packet(direction, id, serial, SOCKET_CLOSE, &[]); };
    let mut out = header(direction, SOCKET_CLOSE, id, 12 + close.reason.len());
    out.extend_from_slice(&serial.get().to_le_bytes());
    out.extend_from_slice(&((2 + close.reason.len()) as u16).to_le_bytes());
    out.extend_from_slice(&close.code.to_le_bytes());
    out.extend_from_slice(close.reason.as_bytes());
    out
}

pub(super) fn append_text(out: &mut Vec<u8>, text: &str) -> Result<(), Error> {
    let len = u16::try_from(text.len()).map_err(|_| Error::PacketTooLarge)?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn word(direction: Direction, tag: u8, id: NonZeroU64, value: u32) -> Vec<u8> {
    let mut out = header(direction, tag, id, 4);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

fn world_evaluation(tag: u8, id: NonZeroU64, slot: WorldSlot, bytes: u32) -> Vec<u8> {
    let mut out = header(Direction::To, tag, id, 5);
    out.push(slot.get());
    out.extend_from_slice(&bytes.to_le_bytes());
    out
}

fn node_query(tag: u8, id: NonZeroU64, width: u32, height: u32, node: u32) -> Vec<u8> {
    let mut out = header(Direction::To, tag, id, 12);
    for value in [width, height, node] { out.extend_from_slice(&value.to_le_bytes()); }
    out
}

fn pair(direction: Direction, tag: u8, id: NonZeroU64, first: u32, second: u32) -> Vec<u8> {
    let mut out = header(direction, tag, id, 8);
    out.extend_from_slice(&first.to_le_bytes());
    out.extend_from_slice(&second.to_le_bytes());
    out
}

pub(super) struct Reader<'a>(pub(super) &'a [u8]);

impl<'a> Reader<'a> {
    pub(super) fn read<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (field, rest) = self.0.split_first_chunk().ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(*field)
    }

    pub(super) fn byte(&mut self) -> Result<u8, Error> { self.read().map(u8::from_le_bytes) }

    pub(super) fn number(&mut self) -> Result<u32, Error> { self.read().map(u32::from_le_bytes) }

    fn request_serial(&mut self) -> Result<NonZeroU64, Error> {
        NonZeroU64::new(u64::from_le_bytes(self.read()?)).ok_or(Error::ZeroSerial)
    }

    fn serial(&mut self) -> Result<NonZeroU32, Error> {
        NonZeroU32::new(self.number()?).ok_or(Error::ZeroSerial)
    }

    fn payload(&mut self) -> Result<&'a [u8], Error> {
        let len = usize::from(u16::from_le_bytes(self.read()?));
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(bytes)
    }

    fn extension_payload(&mut self, tag: u8) -> Result<ExtensionPayload, Error> {
        match tag {
            EXTENSION_MESSAGE | DISPATCH_EXTENSION => Ok(ExtensionPayload::Message(self.text()?)),
            PORT_CONNECT | DISPATCH_CONNECT => Ok(ExtensionPayload::Connect(self.text()?)),
            PORT_POST | DISPATCH_POST => Ok(ExtensionPayload::Post(self.text()?)),
            BROADCAST => Ok(ExtensionPayload::Broadcast(self.text()?)),
            DOCUMENT_REPLY => Ok(ExtensionPayload::DocumentReply(self.text()?)),
            WRITE_CLIPBOARD => Ok(ExtensionPayload::WriteClipboard(self.text()?)),
            HOST_CONTAINS => Ok(ExtensionPayload::HostPermission {
                action: ExtensionHostAction::Contains, pattern: self.text()?,
            }),
            HOST_REQUEST => Ok(ExtensionPayload::HostPermission {
                action: ExtensionHostAction::Request, pattern: self.text()?,
            }),
            HOST_REMOVE => Ok(ExtensionPayload::HostPermission {
                action: ExtensionHostAction::Remove, pattern: self.text()?,
            }),
            ALARM_GET => Ok(ExtensionPayload::AlarmGet(self.text()?)),
            ALARM_CREATE => Ok(ExtensionPayload::AlarmCreate {
                name: self.text()?, delay_ms: self.number()?, period_ms: self.number()?,
            }),
            UNANSWERED if self.text()?.is_empty() => Ok(ExtensionPayload::Unanswered),
            PORT_DISCONNECT | DISPATCH_DISCONNECT if self.text()?.is_empty() => Ok(ExtensionPayload::Disconnect),
            _ => Err(Error::InvalidWorker),
        }
    }

    fn extension_message(&mut self, tag: u8) -> Result<ExtensionMessage, Error> {
        let slot = match self.byte()? {
            0 => None,
            value => Some(WorldSlot::new(value)?),
        };
        Ok(ExtensionMessage { slot, serial: self.serial()?, payload: self.extension_payload(tag)? })
    }

    fn socket_close(&mut self) -> Result<Option<SocketClose>, Error> {
        let mut body = Reader(self.payload()?);
        if body.0.is_empty() { return Ok(None); }
        let code = u16::from_le_bytes(body.read()?);
        Ok(Some(SocketClose { code, reason: body.utf8(body.0.len())? }))
    }

    fn text(&mut self) -> Result<String, Error> {
        let len = usize::from(u16::from_le_bytes(self.read()?));
        self.utf8(len)
    }

    pub(super) fn utf8(&mut self, len: usize) -> Result<String, Error> {
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(std::str::from_utf8(bytes).map_err(|_| Error::InvalidUtf8)?.into())
    }

    fn header(&mut self, direction: Direction) -> Result<(u8, NonZeroU64), Error> {
        let size = self.0.len();
        if size > MAX_PACKET { return Err(Error::PacketTooLarge); }
        if self.read()? != MAGIC { return Err(Error::InvalidHeader); }
        if self.byte()? != direction as u8 { return Err(Error::WrongDirection); }
        let tag = self.byte()?;
        if size > MAX_RESOURCE_PACKET && !matches!((direction, tag),
            (Direction::To, SET_IDENTITY | DISPATCH_EXTERNAL) | (Direction::From, INJECT_FUNCTION))
        {
            return Err(Error::PacketTooLarge);
        }
        let id = NonZeroU64::new(u64::from_le_bytes(self.read()?)).ok_or(Error::ZeroId)?;
        Ok((tag, id))
    }

    pub(super) fn finish(self) -> Result<(), Error> {
        if self.0.is_empty() { Ok(()) } else { Err(Error::TrailingData) }
    }
}

impl ToPage {
    /// Encode one complete browser message without its attachment.
    ///
    /// # Errors
    /// Returns the validation errors of [Self::attachment_len].
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.attachment_len()?;
        Ok(match self {
            Self::Commit { id, path, bytes } => {
                let mut out = header(Direction::To, COMMIT, *id, 6 + path.len());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, path)?;
                out
            }
            Self::Present { id, width, height } => pair(Direction::To, PRESENT, *id, *width, *height),
            Self::Render { id, width, height } => pair(Direction::To, RENDER, *id, *width, *height),
            Self::Capture { id, width, height, content_width, content_height } => {
                let mut out = header(Direction::To, CAPTURE, *id, 16);
                for value in [width, height, content_width, content_height] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
                out
            }
            Self::Boxes { id, width, height } => pair(Direction::To, GET_BOXES, *id, *width, *height),
            Self::Mouse { id, width, height, input } => {
                let mut out = header(Direction::To, MOUSE, *id, 8 + 16 + 2);
                out.extend_from_slice(&width.to_le_bytes());
                out.extend_from_slice(&height.to_le_bytes());
                out.extend_from_slice(&input.x().to_le_bytes());
                out.extend_from_slice(&input.y().to_le_bytes());
                out.extend_from_slice(&input.action().bytes());
                out
            }
            Self::Wheel { id, width, height, input } => {
                let mut out = header(Direction::To, WHEEL, *id, 8 + 4 * 8);
                out.extend_from_slice(&width.to_le_bytes());
                out.extend_from_slice(&height.to_le_bytes());
                for value in [input.x(), input.y(), input.delta_x(), input.delta_y()] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
                out
            }
            Self::CopySelection { id } => header(Direction::To, COPY_SELECTION, *id, 0),
            Self::Keyboard { id, input } => {
                let len = match input {
                    KeyboardInput::Text(text) | KeyboardInput::Paste(text) => 3 + text.len(),
                    _ => 2,
                };
                let mut out = header(Direction::To, KEYBOARD, *id, len);
                let key = |c| u8::try_from(c).map_err(|_| Error::InvalidKeyboardInput);
                match input {
                    KeyboardInput::Text(text) | KeyboardInput::Paste(text) => {
                        out.push(if matches!(input, KeyboardInput::Paste(_)) { 10 } else { 0 });
                        append_text(&mut out, text)?;
                    }
                    KeyboardInput::RawDown(c) => out.extend_from_slice(&[1, key(*c)?]),
                    KeyboardInput::Down(c) => out.extend_from_slice(&[2, key(*c)?]),
                    KeyboardInput::Character(c) => out.extend_from_slice(&[3, key(*c)?]),
                    KeyboardInput::Up(c) => out.extend_from_slice(&[4, key(*c)?]),
                    KeyboardInput::SelectAllDown => out.extend_from_slice(&[5, b'a']),
                    KeyboardInput::SelectAllUp => out.extend_from_slice(&[6, b'a']),
                    KeyboardInput::ShiftRawDown(c) => out.extend_from_slice(&[7, key(*c)?]),
                    KeyboardInput::ShiftCharacter(c) => out.extend_from_slice(&[8, key(*c)?]),
                    KeyboardInput::ShiftUp(c) => out.extend_from_slice(&[9, key(*c)?]),
                }
                out
            }
            Self::Stop { id } => header(Direction::To, STOP, *id, 0),
            Self::EvaluateByValue { id, bytes } => word(Direction::To, EVALUATE_BY_VALUE, *id, *bytes),
            Self::CreateWorld { id, slot } => {
                let mut out = header(Direction::To, CREATE_WORLD, *id, 1);
                out.push(slot.get());
                out
            }
            Self::InstallExtension { id, slot, bytes } =>
                world_evaluation(INSTALL_EXTENSION, *id, *slot, *bytes),
            Self::EvaluateExtension { id, slot, bytes } =>
                world_evaluation(EVALUATE_EXTENSION, *id, *slot, *bytes),
            Self::EvaluateWorld { id, slot, bytes } =>
                world_evaluation(EVALUATE_WORLD, *id, *slot, *bytes),
            Self::EvaluateWorldByValue { id, slot, bytes } =>
                world_evaluation(EVALUATE_WORLD_BY_VALUE, *id, *slot, *bytes),
            Self::Evaluate { id, bytes } => word(Direction::To, EVALUATE, *id, *bytes),
            Self::ObserveChanges { id } => header(Direction::To, OBSERVE_CHANGES, *id, 0),
            Self::DrainChanges { id } => header(Direction::To, DRAIN_CHANGES, *id, 0),
            Self::DisableChanges { id } => header(Direction::To, DISABLE_CHANGES, *id, 0),
            Self::LocalFrames { id } => header(Direction::To, LOCAL_FRAMES, *id, 0),
            Self::Snapshot { id } => header(Direction::To, GET_SNAPSHOT, *id, 0),
            Self::Query { id, scope, bytes } => pair(Direction::To, QUERY, *id, *scope, *bytes),
            Self::SelectFile { id, key, filename, bytes } => {
                let mut out = header(Direction::To, SELECT_FILE, *id, 10 + filename.len());
                out.extend_from_slice(&key.get().to_le_bytes());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, filename)?;
                out
            }
            Self::OuterHtml { id, node } => word(Direction::To, OUTER_HTML, *id, *node),
            Self::Execute { id, bytes } => word(Direction::To, EXECUTE, *id, *bytes),
            Self::PreloadWorld { id, slot, bytes } => world_evaluation(PRELOAD_WORLD, *id, *slot, *bytes),
            Self::Preload { id, bytes } => word(Direction::To, PRELOAD, *id, *bytes),
            Self::Title { id } => header(Direction::To, GET_TITLE, *id, 0),
            Self::Serialize { id } => header(Direction::To, SERIALIZE, *id, 0),
            Self::Accessibility { id } => header(Direction::To, ACCESSIBILITY, *id, 0),
            Self::ResolveNode { id, node } => word(Direction::To, RESOLVE_NODE, *id, *node),
            Self::HitTest { id, width, height, x, y } => {
                let mut out = header(Direction::To, HIT_TEST, *id, 16);
                for value in [width, height, x, y] { out.extend_from_slice(&value.to_le_bytes()); }
                out
            }
            Self::ClientRects { id, width, height, node } =>
                node_query(GET_RECTS, *id, *width, *height, *node),
            Self::ContentQuads { id, width, height, node } =>
                node_query(GET_CONTENT_QUADS, *id, *width, *height, *node),
            Self::InspectorBounds { id, width, height, node } =>
                node_query(GET_INSPECTOR_BOUNDS, *id, *width, *height, *node),
            Self::Viewport { id, width, height } => pair(Direction::To, GET_VIEWPORT, *id, *width, *height),
            Self::Scroll { id, width, height, x, y } => {
                let mut out = header(Direction::To, SCROLL, *id, 16);
                for value in [width, height, x, y] { out.extend_from_slice(&value.to_le_bytes()); }
                out
            }
            Self::Reveal { id, width, height, node } =>
                node_query(REVEAL, *id, *width, *height, *node),
            Self::Counters { id } => header(Direction::To, GET_COUNTERS, *id, 0),
            Self::HeapUsage { id } => header(Direction::To, GET_HEAP_USAGE, *id, 0),
            Self::NavigateFragment { id, bytes } => word(Direction::To, NAVIGATE_FRAGMENT, *id, *bytes),
            Self::TraverseFragment { id, bytes, delta } => {
                let mut out = header(Direction::To, TRAVERSE_FRAGMENT, *id, 8);
                out.extend_from_slice(&bytes.to_le_bytes());
                out.extend_from_slice(&delta.to_le_bytes());
                out
            }
            Self::SetAddress { id, bytes } => word(Direction::To, SET_ADDRESS, *id, *bytes),
            Self::SetRelayedAddress { id, bytes } => word(Direction::To, SET_RELAYED_ADDRESS, *id, *bytes),
            Self::SetAddressWithReferrer { id, bytes, referrer } => {
                let mut out = header(Direction::To, SET_ADDRESS_WITH_REFERRER, *id, 6 + referrer.len());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, referrer)?;
                out
            }
            Self::Emulate { id, width, height, locale, time_zone } => {
                let mut out = header(Direction::To, EMULATE, *id, 12 + locale.len() + time_zone.len());
                out.extend_from_slice(&width.to_le_bytes());
                out.extend_from_slice(&height.to_le_bytes());
                append_text(&mut out, locale)?;
                append_text(&mut out, time_zone)?;
                out
            }
            Self::SetIdentity { id, identity } => {
                let mut out = header(Direction::To, SET_IDENTITY, *id, identity.payload_len());
                identity.write(&mut out)?;
                out
            }
            Self::CollectGarbage { id } => header(Direction::To, COLLECT_GARBAGE, *id, 0),
            Self::WebLock { id, notice } => match notice {
                LockNotice::Grant(number) => word(Direction::To, LOCK_GRANT, *id, number.get()),
                LockNotice::Stolen(number) => word(Direction::To, LOCK_STOLEN, *id, number.get()),
            },
            Self::RemoteFrame { id, event } => match event {
                FrameEvent::Post(message) => frame_post(Direction::To, *id, message),
                FrameEvent::Loaded => header(Direction::To, FRAME_LOADED, *id, 0),
                FrameEvent::BeforeUnload => header(Direction::To, FRAME_BEFORE_UNLOAD, *id, 0),
            },
            Self::ExtensionTab { id, tab, window, event } => {
                let mut out = header(Direction::To, EXTENSION_TAB, *id, 9);
                out.extend_from_slice(&tab.get().to_le_bytes());
                out.extend_from_slice(&window.get().to_le_bytes());
                out.push(*event as u8);
                out
            }
            Self::ExtensionCommand { id, tab, window, name } => {
                let mut out = header(Direction::To, EXTENSION_COMMAND, *id, 10 + name.len());
                out.extend_from_slice(&tab.get().to_le_bytes());
                out.extend_from_slice(&window.get().to_le_bytes());
                append_text(&mut out, name)?;
                out
            }
            Self::ExtensionResult { id, serial, json } => {
                let mut out = header(Direction::To, EXTENSION_RESULT, *id, 6 + json.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                append_text(&mut out, json)?;
                out
            }
            Self::SetOffscreenClient { id, client } => {
                let len = 1 + client.as_ref().map_or(0, |c| 4 + c.document.as_str().len() + c.url.len());
                let mut out = header(Direction::To, SET_OFFSCREEN_CLIENT, *id, len);
                out.push(u8::from(client.is_some()));
                if let Some(client) = client {
                    append_text(&mut out, client.document.as_str())?;
                    append_text(&mut out, &client.url)?;
                }
                out
            }
            Self::DeliverClient { id, source, bytes } => {
                let mut out = header(Direction::To, DELIVER_CLIENT, *id, 6 + source.len());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, source)?;
                out
            }
            Self::ReadExtensionBlob { id, address } => {
                let mut out = header(Direction::To, READ_EXTENSION_BLOB, *id, 2 + address.len());
                append_text(&mut out, address)?;
                out
            }
            Self::SentHeaders { id, tab, details } => {
                let mut out = header(Direction::To, SENT_HEADERS, *id, 6 + details.len());
                out.extend_from_slice(&tab.get().to_le_bytes());
                append_text(&mut out, details)?;
                out
            }
            Self::AlarmFired { id, name, scheduled_ms, period_ms } => {
                let mut out = header(Direction::To, ALARM_FIRED, *id, 14 + name.len());
                append_text(&mut out, name)?;
                out.extend_from_slice(&scheduled_ms.to_le_bytes());
                out.extend_from_slice(&period_ms.to_le_bytes());
                out
            }
            Self::EnableExternal { id } => header(Direction::To, ENABLE_EXTERNAL, *id, 0),
            Self::DispatchExternal { id, serial, sender: WebsiteSender { tab, url }, json } => {
                let mut out = header(Direction::To, DISPATCH_EXTERNAL, *id, 12 + url.len() + json.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&tab.get().to_le_bytes());
                append_text(&mut out, url)?;
                append_text(&mut out, json)?;
                out
            }
            Self::DispatchExtension { id, serial, tab, payload } => {
                let tag = match payload {
                    ExtensionPayload::Message(_) => DISPATCH_EXTENSION,
                    ExtensionPayload::Connect(_) => DISPATCH_CONNECT,
                    ExtensionPayload::Post(_) => DISPATCH_POST,
                    ExtensionPayload::Unanswered | ExtensionPayload::Broadcast(_) | ExtensionPayload::DocumentReply(_)
                        | ExtensionPayload::WriteClipboard(_) | ExtensionPayload::AlarmGet(_)
                        | ExtensionPayload::AlarmCreate { .. } | ExtensionPayload::HostPermission { .. } => return Err(Error::InvalidWorker),
                    ExtensionPayload::Disconnect => DISPATCH_DISCONNECT,
                };
                let mut out = header(Direction::To, tag, *id, 10 + payload.text().len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&tab.map_or(0, NonZeroU32::get).to_le_bytes());
                append_text(&mut out, payload.text())?;
                out
            }
            Self::ExtensionMessage { id, message } => extension_packet(Direction::To, *id, message)?,
            Self::Worker { id, serial, event } => {
                let packet = |tag, body: &[u8]| serial_packet(Direction::To, *id, *serial, tag, body);
                match event {
                    WorkerEvent::Run { address, kind, environment, bytes } => {
                        let mut body = bytes.to_le_bytes().to_vec();
                        append_text(&mut body, address)?;
                        let tag = worker_tag(kind, &mut body)?;
                        body.extend_from_slice(environment);
                        packet(tag, &body)
                    }
                    WorkerEvent::RunExtension { address, preload_bytes, bytes, allow_wasm } => {
                        let mut body = bytes.to_le_bytes().to_vec();
                        body.extend_from_slice(&preload_bytes.to_le_bytes());
                        append_text(&mut body, address)?;
                        packet(if *allow_wasm { RUN_EXTENSION_WASM } else { RUN_EXTENSION }, &body)
                    }
                    WorkerEvent::Registration(state) => packet(SERVICE_STATE, &[service_byte(*state)]),
                    WorkerEvent::Message(bytes) => packet(WORKER_MESSAGE, bytes),
                    WorkerEvent::Exit(WorkerExit::Closed) => packet(WORKER_STOP, &[]),
                    WorkerEvent::Exit(WorkerExit::Failed) => packet(WORKER_FAILURE, &[]),
                    WorkerEvent::Exit(WorkerExit::InvalidScriptType) => packet(INVALID_SCRIPT_TYPE, &[]),
                }
            }
            Self::Socket { id, serial, event } => {
                let packet = |tag, body: &[u8]| serial_packet(Direction::To, *id, *serial, tag, body);
                match event {
                    SocketEvent::Opened => packet(SOCKET_OPEN, &[]),
                    SocketEvent::Sent(bytes) => packet(SOCKET_SENT, &bytes.to_le_bytes()),
                    SocketEvent::Text(text) => packet(SOCKET_TEXT, text.as_bytes()),
                    SocketEvent::Binary(data) => packet(SOCKET_BINARY, data),
                    SocketEvent::Closed(close) => socket_close(Direction::To, *id, *serial, close),
                    SocketEvent::Failed => packet(SOCKET_ABORT, &[]),
                }
            }
            Self::TakeRequest { id } => header(Direction::To, TAKE_REQUEST, *id, 0),
            Self::Response { id, serial, status, format, bytes } => {
                let tag = match format {
                    ResponseFormat::Text => RESPONSE,
                    ResponseFormat::Wasm => WASM_RESPONSE,
                    ResponseFormat::Png => PNG_RESPONSE,
                    ResponseFormat::Json => JSON_RESPONSE,
                    ResponseFormat::Location => POST_REDIRECT,
                };
                let mut out = header(Direction::To, tag, *id, 14);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&status.to_le_bytes());
                out.extend_from_slice(&bytes.to_le_bytes());
                out
            }
            Self::AwaitValue { id, bytes } => word(Direction::To, AWAIT_VALUE, *id, *bytes),
            Self::Retain { id, bytes } => word(Direction::To, RETAIN, *id, *bytes),
            Self::ReleaseObject { id, object } => {
                let mut out = header(Direction::To, RELEASE_OBJECT, *id, 8);
                out.extend_from_slice(&object.get().to_le_bytes());
                out
            }
            Self::CallFunction { id, receiver, declaration, mode, arguments } => {
                let mut out = header(Direction::To, CALL_FUNCTION, *id, 14 + 9 * arguments.len());
                out.extend_from_slice(&receiver.map_or(0, NonZeroU64::get).to_le_bytes());
                out.extend_from_slice(&declaration.to_le_bytes());
                out.push(match mode { CallMode::Handle => 0, CallMode::Value => 1, CallMode::AwaitValue => 2 });
                out.push(arguments.len() as u8);
                for argument in arguments {
                    match argument {
                        CallArgument::Undefined => out.push(0),
                        CallArgument::Object(object) => {
                            out.push(1);
                            out.extend_from_slice(&object.get().to_le_bytes());
                        }
                        CallArgument::Json { bytes } => {
                            out.push(2);
                            out.extend_from_slice(&bytes.to_le_bytes());
                        }
                    }
                }
                out
            }
            Self::PollEvaluation { id, evaluation } | Self::CancelEvaluation { id, evaluation } => {
                let tag = if matches!(self, Self::PollEvaluation { .. }) { POLL_EVALUATION } else { CANCEL_EVALUATION };
                let mut out = header(Direction::To, tag, *id, 8);
                out.extend_from_slice(&evaluation.get().to_le_bytes());
                out
            }
            Self::CheckRequest { id, serial } => {
                let mut out = header(Direction::To, CHECK_REQUEST, *id, 8);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out
            }
            Self::NetworkError { id, serial } => {
                let mut out = header(Direction::To, NETWORK_ERROR, *id, 8);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out
            }
            Self::Fetched { id, serial, path, bytes } => {
                let mut out = header(Direction::To, FETCHED, *id, 10 + path.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, path)?;
                out
            }
            Self::StorageResult { id, serial, result } => result.packet(*id, *serial),
            Self::CookieValue { id, serial, bytes } => pair(Direction::To, COOKIE_VALUE, *id, serial.get(), *bytes),
            Self::CookieWritten { id, serial } => word(Direction::To, COOKIE_WRITTEN, *id, serial.get()),
            Self::CookieFailed { id, serial, reason } => {
                let mut out = header(Direction::To, COOKIE_FAILED, *id, 5);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.push(reason.code());
                out
            }
            Self::FetchFailed { id, serial, reason } => {
                let mut out = header(Direction::To, FETCH_FAILED, *id, 5);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.push(Failure::from(*reason).code());
                out
            }
        })
    }

    /// Decode and validate exactly one browser message.
    ///
    /// Match nested responses to the pending operation with [`Self::validate_fetch_reply`],
    /// [`Self::validate_cookie_reply`] or [`Self::validate_storage_reply`]. Check asynchronous
    /// completions with [`Self::validate_completion`]. The transport must separately
    /// verify any sealed attachment against [`Self::attachment_len`].
    ///
    /// # Errors
    /// Rejects malformed packets, other directions, unknown tags and invalid fields.
    pub fn decode(packet: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader(packet);
        let (tag, id) = reader.header(Direction::To)?;
        let request = match tag {
            COMMIT => Self::Commit { id, bytes: reader.number()?, path: reader.text()? },
            PRESENT => Self::Present { id, width: reader.number()?, height: reader.number()? },
            RENDER => Self::Render { id, width: reader.number()?, height: reader.number()? },
            CAPTURE => Self::Capture {
                id, width: reader.number()?, height: reader.number()?,
                content_width: reader.number()?, content_height: reader.number()?,
            },
            GET_BOXES => Self::Boxes { id, width: reader.number()?, height: reader.number()? },
            MOUSE => Self::Mouse {
                id,
                width: reader.number()?,
                height: reader.number()?,
                input: MouseInput::new(
                    f64::from_le_bytes(reader.read()?),
                    f64::from_le_bytes(reader.read()?),
                    MouseAction::decode(reader.read()?)?,
                )?,
            },
            WHEEL => Self::Wheel {
                id, width: reader.number()?, height: reader.number()?,
                input: WheelInput::new(
                    f64::from_le_bytes(reader.read()?),
                    f64::from_le_bytes(reader.read()?),
                    f64::from_le_bytes(reader.read()?),
                    f64::from_le_bytes(reader.read()?),
                )?,
            },
            KEYBOARD => Self::Keyboard { id, input: match reader.byte()? {
                0 => KeyboardInput::Text(reader.text()?),
                1 => KeyboardInput::RawDown(char::from(reader.byte()?)),
                2 => KeyboardInput::Down(char::from(reader.byte()?)),
                3 => KeyboardInput::Character(char::from(reader.byte()?)),
                4 => KeyboardInput::Up(char::from(reader.byte()?)),
                phase @ (5 | 6) => {
                    if reader.byte()? != b'a' { return Err(Error::InvalidKeyboardInput); }
                    if phase == 5 { KeyboardInput::SelectAllDown } else { KeyboardInput::SelectAllUp }
                }
                7 => KeyboardInput::ShiftRawDown(char::from(reader.byte()?)),
                8 => KeyboardInput::ShiftCharacter(char::from(reader.byte()?)),
                9 => KeyboardInput::ShiftUp(char::from(reader.byte()?)),
                10 if reader.0.len() >= 2 => KeyboardInput::Paste(reader.text()?),
                _ => return Err(Error::InvalidKeyboardInput),
            } },
            STOP => Self::Stop { id },
            EVALUATE_BY_VALUE => Self::EvaluateByValue { id, bytes: reader.number()? },
            CREATE_WORLD => Self::CreateWorld { id, slot: WorldSlot::new(reader.byte()?)? },
            INSTALL_EXTENSION => Self::InstallExtension {
                id, slot: WorldSlot::new(reader.byte()?)?, bytes: reader.number()?,
            },
            EVALUATE_EXTENSION => Self::EvaluateExtension {
                id, slot: WorldSlot::new(reader.byte()?)?, bytes: reader.number()?,
            },
            EVALUATE_WORLD => Self::EvaluateWorld {
                id, slot: WorldSlot::new(reader.byte()?)?, bytes: reader.number()?,
            },
            EVALUATE_WORLD_BY_VALUE => Self::EvaluateWorldByValue {
                id, slot: WorldSlot::new(reader.byte()?)?, bytes: reader.number()?,
            },
            EVALUATE => Self::Evaluate { id, bytes: reader.number()? },
            OBSERVE_CHANGES => Self::ObserveChanges { id },
            DRAIN_CHANGES => Self::DrainChanges { id },
            DISABLE_CHANGES => Self::DisableChanges { id },
            GET_SNAPSHOT => Self::Snapshot { id },
            LOCAL_FRAMES => Self::LocalFrames { id },
            QUERY => Self::Query { id, scope: reader.number()?, bytes: reader.number()? },
            COPY_SELECTION => Self::CopySelection { id },
            SELECT_FILE => Self::SelectFile {
                id, key: NonZeroU32::new(reader.number()?).ok_or(Error::InvalidNode)?,
                bytes: reader.number()?, filename: reader.text()?,
            },
            OUTER_HTML => Self::OuterHtml { id, node: reader.number()? },
            EXECUTE => Self::Execute { id, bytes: reader.number()? },
            PRELOAD_WORLD => Self::PreloadWorld {
                id, slot: WorldSlot::new(reader.byte()?)?, bytes: reader.number()?,
            },
            PRELOAD => Self::Preload { id, bytes: reader.number()? },
            GET_TITLE => Self::Title { id },
            SERIALIZE => Self::Serialize { id },
            ACCESSIBILITY => Self::Accessibility { id },
            RESOLVE_NODE => Self::ResolveNode { id, node: reader.number()? },
            HIT_TEST => Self::HitTest {
                id, width: reader.number()?, height: reader.number()?, x: reader.number()?, y: reader.number()?,
            },
            GET_RECTS => Self::ClientRects {
                id, width: reader.number()?, height: reader.number()?, node: reader.number()?,
            },
            GET_CONTENT_QUADS => Self::ContentQuads {
                id, width: reader.number()?, height: reader.number()?, node: reader.number()?,
            },
            GET_INSPECTOR_BOUNDS => Self::InspectorBounds {
                id, width: reader.number()?, height: reader.number()?, node: reader.number()?,
            },
            GET_COUNTERS => Self::Counters { id },
            GET_HEAP_USAGE => Self::HeapUsage { id },
            NAVIGATE_FRAGMENT => Self::NavigateFragment { id, bytes: reader.number()? },
            TRAVERSE_FRAGMENT => Self::TraverseFragment {
                id, bytes: reader.number()?, delta: i32::from_le_bytes(reader.read()?),
            },
            SET_ADDRESS => Self::SetAddress { id, bytes: reader.number()? },
            SET_RELAYED_ADDRESS => Self::SetRelayedAddress { id, bytes: reader.number()? },
            SET_ADDRESS_WITH_REFERRER => Self::SetAddressWithReferrer {
                id, bytes: reader.number()?, referrer: reader.text()?,
            },
            FRAME_POST => Self::RemoteFrame { id, event: FrameEvent::Post(FrameMessage::parse(reader.payload()?)?) },
            LOCK_GRANT => Self::WebLock { id, notice: LockNotice::Grant(reader.serial()?) },
            LOCK_STOLEN => Self::WebLock { id, notice: LockNotice::Stolen(reader.serial()?) },
            FRAME_LOADED => Self::RemoteFrame { id, event: FrameEvent::Loaded },
            FRAME_BEFORE_UNLOAD => Self::RemoteFrame { id, event: FrameEvent::BeforeUnload },
            SET_IDENTITY => Self::SetIdentity { id, identity: Identity::read(&mut reader)? },
            EMULATE => Self::Emulate {
                id, width: reader.number()?, height: reader.number()?, locale: reader.text()?, time_zone: reader.text()?,
            },
            COLLECT_GARBAGE => Self::CollectGarbage { id },
            TAKE_REQUEST => Self::TakeRequest { id },
            EXTENSION_TAB => Self::ExtensionTab {
                id,
                tab: reader.serial()?,
                window: reader.serial()?,
                event: match reader.byte()? {
                    1 => TabEvent::Loading,
                    2 => TabEvent::Complete,
                    3 => TabEvent::Removed,
                    _ => return Err(Error::InvalidWorker),
                },
            },
            EXTENSION_COMMAND => Self::ExtensionCommand {
                id, tab: reader.serial()?, window: reader.serial()?, name: reader.text()?,
            },
            EXTENSION_RESULT => Self::ExtensionResult { id, serial: reader.serial()?, json: reader.text()? },
            SET_OFFSCREEN_CLIENT => Self::SetOffscreenClient {
                id,
                client: match reader.byte()? {
                    0 => None,
                    1 => Some(OffscreenClient { document: reader.text()?.try_into()?, url: reader.text()? }),
                    _ => return Err(Error::InvalidWorker),
                },
            },
            DELIVER_CLIENT => Self::DeliverClient { id, bytes: reader.number()?, source: reader.text()? },
            READ_EXTENSION_BLOB => Self::ReadExtensionBlob { id, address: reader.text()? },
            SENT_HEADERS => Self::SentHeaders { id, tab: reader.serial()?, details: reader.text()? },
            ALARM_FIRED => Self::AlarmFired {
                id, name: reader.text()?, scheduled_ms: u64::from_le_bytes(reader.read()?), period_ms: reader.number()?,
            },
            ENABLE_EXTERNAL => Self::EnableExternal { id },
            DISPATCH_EXTERNAL => Self::DispatchExternal {
                id, serial: reader.serial()?,
                sender: WebsiteSender { tab: reader.serial()?, url: reader.text()? }, json: reader.text()?,
            },
            DISPATCH_EXTENSION | DISPATCH_CONNECT..=DISPATCH_DISCONNECT => Self::DispatchExtension {
                id, serial: reader.serial()?, tab: NonZeroU32::new(reader.number()?), payload: reader.extension_payload(tag)?,
            },
            EXTENSION_MESSAGE | UNANSWERED | BROADCAST | PORT_POST..=PORT_DISCONNECT => Self::ExtensionMessage { id, message: reader.extension_message(tag)? },
            WORKER_START..=INVALID_SCRIPT_TYPE | MODULE_START | REGISTER_MODULE | RUN_EXTENSION | RUN_EXTENSION_WASM => Self::Worker {
                id, serial: reader.request_serial()?,
                event: match tag {
                    SERVICE_STATE => WorkerEvent::Registration(service_state(reader.payload()?)?),
                    WORKER_START | MODULE_START | REGISTER_SERVICE | REGISTER_MODULE => {
                        let mut body = Reader(reader.payload()?);
                        WorkerEvent::Run { bytes: body.number()?, address: body.text()?, kind: worker_kind(tag, &mut body)?, environment: body.0.to_vec() }
                    }
                    RUN_EXTENSION | RUN_EXTENSION_WASM => {
                        let mut body = Reader(reader.payload()?);
                        let entry = WorkerEvent::RunExtension {
                            allow_wasm: tag == RUN_EXTENSION_WASM,
                            bytes: body.number()?, preload_bytes: body.number()?, address: body.text()?,
                        };
                        body.finish()?;
                        entry
                    }
                    WORKER_MESSAGE => WorkerEvent::Message(reader.payload()?.to_vec()),
                    WORKER_STOP if reader.payload()?.is_empty() => WorkerEvent::Exit(WorkerExit::Closed),
                    WORKER_FAILURE if reader.payload()?.is_empty() => WorkerEvent::Exit(WorkerExit::Failed),
                    INVALID_SCRIPT_TYPE if reader.payload()?.is_empty() => WorkerEvent::Exit(WorkerExit::InvalidScriptType),
                    _ => return Err(Error::InvalidWorker),
                },
            },
            SOCKET_TEXT..=SOCKET_SENT => Self::Socket {
                id, serial: reader.request_serial()?,
                event: match tag {
                    SOCKET_TEXT => SocketEvent::Text(reader.text()?),
                    SOCKET_BINARY => SocketEvent::Binary(reader.payload()?.to_vec()),
                    SOCKET_CLOSE => SocketEvent::Closed(reader.socket_close()?),
                    SOCKET_OPEN if reader.payload()?.is_empty() => SocketEvent::Opened,
                    SOCKET_ABORT if reader.payload()?.is_empty() => SocketEvent::Failed,
                    SOCKET_SENT => {
                        let bytes = reader.payload()?.try_into().map_err(|_| Error::InvalidSocket)?;
                        SocketEvent::Sent(u32::from_le_bytes(bytes))
                    }
                    _ => return Err(Error::InvalidSocket),
                },
            },
            RESPONSE | WASM_RESPONSE | PNG_RESPONSE | JSON_RESPONSE | POST_REDIRECT => Self::Response {
                format: match tag {
                    POST_REDIRECT => ResponseFormat::Location,
                    WASM_RESPONSE => ResponseFormat::Wasm,
                    PNG_RESPONSE => ResponseFormat::Png,
                    JSON_RESPONSE => ResponseFormat::Json,
                    _ => ResponseFormat::Text,
                },
                id, serial: reader.request_serial()?, status: u16::from_le_bytes(reader.read()?), bytes: reader.number()?,
            },
            GET_VIEWPORT => Self::Viewport { id, width: reader.number()?, height: reader.number()? },
            SCROLL => Self::Scroll {
                id, width: reader.number()?, height: reader.number()?, x: reader.number()?, y: reader.number()?,
            },
            REVEAL => Self::Reveal { id, width: reader.number()?, height: reader.number()?, node: reader.number()? },
            AWAIT_VALUE => Self::AwaitValue { id, bytes: reader.number()? },
            RETAIN => Self::Retain { id, bytes: reader.number()? },
            RELEASE_OBJECT => Self::ReleaseObject { id, object: reader.request_serial()? },
            CALL_FUNCTION => {
                let receiver = NonZeroU64::new(u64::from_le_bytes(reader.read()?));
                let declaration = reader.number()?;
                let mode = match reader.byte()? {
                    0 => CallMode::Handle,
                    1 => CallMode::Value,
                    2 => CallMode::AwaitValue,
                    _ => return Err(Error::InvalidCall),
                };
                let count = usize::from(reader.byte()?);
                if count > MAX_CALL_ARGUMENTS { return Err(Error::InvalidCall); }
                let mut arguments = Vec::with_capacity(count);
                for _ in 0..count {
                    arguments.push(match reader.byte()? {
                        0 => CallArgument::Undefined,
                        1 => CallArgument::Object(reader.request_serial()?),
                        2 => CallArgument::Json { bytes: reader.number()? },
                        _ => return Err(Error::InvalidCall),
                    });
                }
                Self::CallFunction { id, receiver, declaration, mode, arguments }
            }
            POLL_EVALUATION => Self::PollEvaluation { id, evaluation: reader.request_serial()? },
            CANCEL_EVALUATION => Self::CancelEvaluation { id, evaluation: reader.request_serial()? },
            CHECK_REQUEST => Self::CheckRequest { id, serial: reader.request_serial()? },
            NETWORK_ERROR => Self::NetworkError { id, serial: reader.request_serial()? },
            FETCHED => Self::Fetched { id, serial: reader.serial()?, bytes: reader.number()?, path: reader.text()? },
            STORAGE_RESULT => Self::StorageResult {
                id, serial: reader.serial()?, result: StorageResult::read(&mut reader)?,
            },
            COOKIE_VALUE => Self::CookieValue { id, serial: reader.serial()?, bytes: reader.number()? },
            COOKIE_WRITTEN => Self::CookieWritten { id, serial: reader.serial()? },
            COOKIE_FAILED => Self::CookieFailed {
                id, serial: reader.serial()?, reason: CookieFailure::from_code(reader.byte()?)?,
            },
            FETCH_FAILED => Self::FetchFailed {
                id, serial: reader.serial()?, reason: FetchFailure::from_code(reader.byte()?)?,
            },
            _ => return Err(Error::UnknownTag(tag)),
        };
        reader.finish()?;
        request.attachment_len()?;
        Ok(request)
    }
}

impl FromPage {
    /// Encode one complete page message without its attachment.
    ///
    /// # Errors
    /// Returns the validation errors of [Self::attachment_len].
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.attachment_len()?;
        Ok(match *self {
            Self::Loaded { id, bytes } => word(Direction::From, LOADED, id, bytes),
            Self::Frame { id, width, height } => pair(Direction::From, FRAME, id, width, height),
            Self::Layer { id, layer } => {
                let mut out = header(Direction::From, LAYER, id, 16);
                out.extend_from_slice(&layer.width.to_le_bytes());
                out.extend_from_slice(&layer.height.to_le_bytes());
                out.extend_from_slice(&layer.left.to_le_bytes());
                out.extend_from_slice(&layer.top.to_le_bytes());
                out
            }
            Self::Failed { id, reason } => {
                let mut out = header(Direction::From, FAILED, id, 1);
                out.push(reason.code());
                out
            }
            Self::Stopped { id } => header(Direction::From, STOPPED, id, 0),
            Self::Changes { id, bytes } => word(Direction::From, CHANGES, id, bytes),
            Self::ChangesDisabled { id } => header(Direction::From, CHANGES_DISABLED, id, 0),
            Self::LocalFrames { id, ref frames } => {
                let mut out = header(Direction::From, LOCAL_FRAMES, id, 1);
                out.push(frames.len() as u8);
                for frame in frames {
                    out.extend_from_slice(&frame.key.get().to_le_bytes());
                    match frame.document {
                        FrameDocument::Blank => out.push(0),
                        FrameDocument::Inline => out.push(1),
                        FrameDocument::Fetched(serial) => {
                            out.push(2);
                            out.extend_from_slice(&serial.get().to_le_bytes());
                        }
                    }
                    append_text(&mut out, &frame.name)?;
                }
                out
            }
            Self::Snapshot { id, bytes } => word(Direction::From, SNAPSHOT, id, bytes),
            Self::Boxes { id, bytes } => word(Direction::From, BOXES, id, bytes),
            Self::FrameInput { id, x, y } => pair(Direction::From, FRAME_INPUT, id, x, y),
            Self::WheelProcessed { id } => header(Direction::From, WHEEL_PROCESSED, id, 0),
            Self::KeyboardProcessed { id } => header(Direction::From, KEYBOARD_PROCESSED, id, 0),
            Self::SelectionText { id, ref text } => {
                let mut out = header(Direction::From, SELECTION_TEXT, id, 2 + text.len());
                append_text(&mut out, text)?;
                out
            }
            Self::MouseProcessed { id } => header(Direction::From, MOUSE_PROCESSED, id, 0),
            Self::Selected { id, node } => word(Direction::From, SELECTED, id, node.map_or(0, NonZeroU32::get)),
            Self::Executed { id } => header(Direction::From, EXECUTED, id, 0),
            Self::WorldCreated { id, slot } => {
                let mut out = header(Direction::From, WORLD_CREATED, id, 1);
                out.push(slot.get());
                out
            }
            Self::Prepared { id } => header(Direction::From, PREPARED, id, 0),
            Self::ByValue { id, bytes } => word(Direction::From, BY_VALUE, id, bytes),
            Self::ValueError { id, reason } => {
                let mut out = header(Direction::From, VALUE_ERROR, id, 1);
                out.push(reason.code());
                out
            }
            Self::Evaluated { id, value } => value.reply(EVALUATED, id),
            Self::Title { id, bytes } => word(Direction::From, TITLE, id, bytes),
            Self::Thrown { id, value } => value.reply(THROWN, id),
            Self::Serialized { id, bytes } => word(Direction::From, SERIALIZED, id, bytes),
            Self::ClosePopup { id } => header(Direction::From, CLOSE_POPUP, id, 0),
            Self::Idle { id } => header(Direction::From, IDLE, id, 0),
            Self::WakeAfter { id, milliseconds } => word(Direction::From, WAKE_AFTER, id, milliseconds.get()),
            Self::Audio { id, milliseconds, ref pcm } => {
                let mut out = header(Direction::From, AUDIO, id, 4 + pcm.len());
                out.extend_from_slice(&milliseconds.get().to_le_bytes());
                out.extend_from_slice(pcm.as_slice());
                out
            }
            Self::HitTest { id, node } => word(Direction::From, HIT, id, node.map_or(0, NonZeroU32::get)),
            Self::ClientRects { id, bytes } => word(Direction::From, RECTS, id, bytes),
            Self::ContentQuads { id, bytes } => word(Direction::From, CONTENT_QUADS, id, bytes),
            Self::InspectorBounds { id, bytes } => word(Direction::From, INSPECTOR_BOUNDS, id, bytes),
            Self::Counters { id, nodes, listeners } => pair(Direction::From, COUNTERS, id, nodes, listeners),
            Self::HeapUsage { id, used, allocated } => pair(Direction::From, HEAP_USAGE, id, used, allocated),
            Self::LocalStorage { id, serial, request } => request.packet(LOCAL_STORAGE, id, serial),
            Self::SessionStorage { id, serial, request } => request.packet(SESSION_STORAGE, id, serial),
            Self::WebLock { id, serial, command } => command.packet(id, serial),
            Self::QueryActiveTab { id, serial } => word(Direction::From, QUERY_ACTIVE_TAB, id, serial.get()),
            Self::OpenExtensionOptions { id, serial } => word(Direction::From, OPEN_EXTENSION_OPTIONS, id, serial.get()),
            Self::ReadExtensionSetting { id, serial, bytes } => pair(Direction::From, READ_EXTENSION_SETTING, id, serial.get(), bytes),
            Self::WriteExtensionSettings { id, serial, bytes } => pair(Direction::From, WRITE_EXTENSION_SETTINGS, id, serial.get(), bytes),
            Self::ReadCookie { id, serial } => word(Direction::From, READ_COOKIE, id, serial.get()),
            Self::WriteCookie { id, serial, bytes } => pair(Direction::From, WRITE_COOKIE, id, serial.get(), bytes),
            Self::FragmentNavigated { id } => header(Direction::From, FRAGMENT_NAVIGATED, id, 0),
            Self::AddressSet { id } => header(Direction::From, ADDRESS_SET, id, 0),
            Self::IdentitySet { id } => header(Direction::From, IDENTITY_SET, id, 0),
            Self::Emulated { id } => header(Direction::From, EMULATED, id, 0),
            Self::EvaluationPending { id } => header(Direction::From, EVALUATION_PENDING, id, 0),
            Self::EvaluationCanceled { id } => header(Direction::From, EVALUATION_CANCELED, id, 0),
            Self::ObjectReleased { id } => header(Direction::From, RELEASE_OBJECT, id, 0),
            Self::Retained { id, kind } => {
                let mut out = header(Direction::From, RETAIN, id, 1);
                out.push(match kind {
                    ObjectKind::Object => 0, ObjectKind::Function => 1, ObjectKind::Array => 2,
                    ObjectKind::Node => 3, ObjectKind::Promise => 4,
                });
                out
            }
            Self::GarbageCollected { id } => header(Direction::From, GARBAGE_COLLECTED, id, 0),
            Self::Viewport { id, metrics } => {
                let ViewportMetrics { client_width, client_height, content_width, content_height, x, y } = metrics;
                let mut out = header(Direction::From, VIEWPORT, id, 24);
                for value in [client_width, client_height, content_width, content_height, x, y] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
                out
            }
            Self::RequestState { id, serial, state } => {
                let mut out = header(Direction::From, REQUEST_STATE, id, 9);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.push(state.code());
                out
            }
            Self::Completed { id } => header(Direction::From, COMPLETED, id, 0),
            Self::ClientPost { id, bytes } => {
                let mut out = header(Direction::From, CLIENT_POST, id, 4);
                out.extend_from_slice(&bytes.to_le_bytes());
                out
            }
            Self::ExtensionBlob { id, bytes } => {
                let mut out = header(Direction::From, EXTENSION_BLOB, id, 4);
                out.extend_from_slice(&bytes.to_le_bytes());
                out
            }
            Self::Download { id, bytes, ref address, ref filename } => {
                let mut out = header(Direction::From, DOWNLOAD, id, 8 + address.len() + filename.len());
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, address)?;
                append_text(&mut out, filename)?;
                out
            }
            Self::RemoteFrame { id, ref action } => match action {
                FrameAction::Open { address, viewport } => {
                    let mut out = header(Direction::From, FRAME_OPEN, id, 10 + address.len());
                    out.extend_from_slice(&viewport.width().to_le_bytes());
                    out.extend_from_slice(&viewport.height().to_le_bytes());
                    append_text(&mut out, address)?;
                    out
                }
                FrameAction::Remove => header(Direction::From, FRAME_REMOVE, id, 0),
                FrameAction::Reload => header(Direction::From, FRAME_RELOAD, id, 0),
                FrameAction::Post(message) => frame_post(Direction::From, id, message),
            },
            Self::Notify { id, serial, ref notification } => {
                let mut out = header(Direction::From, NOTIFY, id, 10 + notification.title.len()
                    + notification.message.len() + notification.icon_url.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                append_text(&mut out, &notification.title)?;
                append_text(&mut out, &notification.message)?;
                append_text(&mut out, &notification.icon_url)?;
                out
            }
            Self::Offscreen { id, serial, ref request } => {
                let tag = match request {
                    OffscreenRequest::Contexts => OFFSCREEN_CONTEXTS,
                    OffscreenRequest::Create(_) => OFFSCREEN_CREATE,
                    OffscreenRequest::Close => OFFSCREEN_CLOSE,
                    OffscreenRequest::Download { .. } => OFFSCREEN_DOWNLOAD,
                };
                let mut out = header(Direction::From, tag, id, 4);
                out.extend_from_slice(&serial.get().to_le_bytes());
                match request {
                    OffscreenRequest::Create(url) => append_text(&mut out, url)?,
                    OffscreenRequest::Download { address, filename } => {
                        append_text(&mut out, address)?;
                        append_text(&mut out, filename.as_str())?;
                    }
                    OffscreenRequest::Contexts | OffscreenRequest::Close => {}
                }
                out
            }
            Self::ManageTabs { id, serial, ref request } => {
                let tag = match request {
                    ExtensionTabs::Query => QUERY_TABS,
                    ExtensionTabs::OpenPage(_) => OPEN_EXTENSION_PAGE,
                    ExtensionTabs::Activate(_) => ACTIVATE_TAB,
                    ExtensionTabs::FocusWindow(_) => FOCUS_WINDOW,
                };
                let mut out = header(Direction::From, tag, id, 8);
                out.extend_from_slice(&serial.get().to_le_bytes());
                match request {
                    ExtensionTabs::Query => {}
                    ExtensionTabs::OpenPage(url) => append_text(&mut out, url)?,
                    ExtensionTabs::Activate(number) | ExtensionTabs::FocusWindow(number) => {
                        out.extend_from_slice(&number.get().to_le_bytes());
                    }
                }
                out
            }
            Self::TabAction { id, serial, tab, ref action } => {
                use ExtensionAction::*;
                let tag = match action {
                    GetTab => GET_EXTENSION_TAB,
                    GetTitle => GET_ACTION_TITLE,
                    SetTitle(_) => SET_TITLE,
                    GetBadgeText => GET_BADGE_TEXT,
                    SetBadgeText(_) => SET_BADGE_TEXT,
                    GetBadgeBackground => GET_BADGE_BACKGROUND,
                    SetBadgeBackground(_) => SET_BADGE_BACKGROUND,
                };
                let mut out = header(Direction::From, tag, id, 8);
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&tab.get().to_le_bytes());
                match action {
                    SetTitle(text) | SetBadgeText(text) => append_text(&mut out, text)?,
                    SetBadgeBackground(color) => out.extend_from_slice(color),
                    GetTab | GetTitle | GetBadgeText | GetBadgeBackground => {}
                }
                out
            }
            Self::InjectScript { id, serial, tab, ref script } => {
                let (tag, text) = match script {
                    ExtensionScript::File(name) => (INJECT_FILE, name),
                    ExtensionScript::AllFramesFile(name) => (INJECT_ALL_FRAMES_FILE, name),
                    ExtensionScript::MainFile(name) => (INJECT_MAIN_FILE, name),
                    ExtensionScript::Function(source) => (INJECT_FUNCTION, source),
                };
                let mut out = header(Direction::From, tag, id, 10 + text.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.extend_from_slice(&tab.get().to_le_bytes());
                append_text(&mut out, text)?;
                out
            }
            Self::ExtensionMessage { id, ref message } => extension_packet(Direction::From, id, message)?,
            Self::Worker { id, serial, ref action } => {
                let packet = |tag, body: &[u8]| serial_packet(Direction::From, id, serial, tag, body);
                match action {
                    WorkerAction::Start { reference, kind, environment } => {
                        let mut body = Vec::new();
                        append_text(&mut body, reference)?;
                        let tag = worker_tag(kind, &mut body)?;
                        body.extend_from_slice(environment);
                        packet(tag, &body)
                    }
                    WorkerAction::Registration(state) => packet(SERVICE_STATE, &[service_byte(*state)]),
                    WorkerAction::Message(bytes) => packet(WORKER_MESSAGE, bytes),
                    WorkerAction::Terminate => packet(WORKER_STOP, &[]),
                }
            }
            Self::Socket { id, serial, ref action } => {
                let packet = |tag, body: &[u8]| serial_packet(Direction::From, id, serial, tag, body);
                match action {
                    SocketAction::Open(reference) => packet(SOCKET_OPEN, reference.as_bytes()),
                    SocketAction::Text(text) => packet(SOCKET_TEXT, text.as_bytes()),
                    SocketAction::Binary(data) => packet(SOCKET_BINARY, data),
                    SocketAction::Close(close) => socket_close(Direction::From, id, serial, close),
                    SocketAction::Abort => packet(SOCKET_ABORT, &[]),
                }
            }
            Self::Navigate { id, mode, ref reference } | Self::NavigateUrl { id, mode, address: ref reference }
            | Self::FragmentChanged { id, mode, address: ref reference } => {
                let tag = match (mode, self) {
                    (NavigationMode::Push, Self::FragmentChanged { .. }) => FRAGMENT_CHANGED_PUSH,
                    (NavigationMode::Replace, Self::FragmentChanged { .. }) => FRAGMENT_CHANGED_REPLACE,
                    (NavigationMode::Push, Self::NavigateUrl { .. }) => NAVIGATION_URL_PUSH,
                    (NavigationMode::Replace, Self::NavigateUrl { .. }) => NAVIGATION_URL_REPLACE,
                    (NavigationMode::Push, _) => NAVIGATION_PUSH,
                    (NavigationMode::Replace, _) => NAVIGATION_REPLACE,
                };
                let mut out = header(Direction::From, tag, id, 2 + reference.len());
                append_text(&mut out, reference)?;
                out
            }
            Self::Post { id, serial, ref reference, content, bytes } => {
                let mut out = header(Direction::From, POST, id, 15 + reference.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.push(content as u8);
                out.extend_from_slice(&bytes.to_le_bytes());
                append_text(&mut out, reference)?;
                out
            }
            Self::InterceptExtensionRead { id, serial, ref reference } => {
                let mut out = header(Direction::From, INTERCEPT_EXTENSION_READ, id, 10 + reference.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                append_text(&mut out, reference)?;
                out
            }
            Self::Request { id, serial, kind, ref reference } => {
                let tag = match kind {
                    RequestKind::Fetch => REQUEST,
                    RequestKind::Style => STYLE_REQUEST,
                    RequestKind::Script => SCRIPT_REQUEST,
                };
                let mut out = header(Direction::From, tag, id, 10 + reference.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                append_text(&mut out, reference)?;
                out
            }
            Self::Fetch { id, serial, destination, ref reference } => {
                let mut out = header(Direction::From, FETCH, id, 7 + reference.len());
                out.extend_from_slice(&serial.get().to_le_bytes());
                out.push(destination.code());
                append_text(&mut out, reference)?;
                out
            }
        })
    }

    /// Decode and validate exactly one page message.
    ///
    /// Check nested requests with [`Self::validate_fetch`], [`Self::validate_cookie`]
    /// or [`Self::validate_storage`] and terminal replies with [`Self::validate_reply`].
    /// After verifying the seal and [`Self::attachment_len`], validate inspector
    /// attachments with [`Primitive::bigint_text`] for BigInts, [`crate::Utf16::decode`]
    /// for strings, [`crate::decode_value`] for [`Self::ByValue`] or
    /// [`crate::decode_rects`] for content quads and inspector bounds.
    ///
    /// # Errors
    /// Rejects malformed packets, other directions, unknown codes and invalid fields.
    pub fn decode(packet: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader(packet);
        let (tag, id) = reader.header(Direction::From)?;
        let reply = match tag {
            LOADED => Self::Loaded { id, bytes: reader.number()? },
            FRAME => Self::Frame { id, width: reader.number()?, height: reader.number()? },
            LAYER => Self::Layer { id, layer: FrameLayer {
                width: reader.number()?, height: reader.number()?,
                left: i32::from_le_bytes(reader.read()?), top: i32::from_le_bytes(reader.read()?),
            } },
            FAILED => {
                let reason = Failure::from_code(reader.byte()?)?;
                Self::Failed { id, reason }
            }
            STOPPED => Self::Stopped { id },
            CHANGES => Self::Changes { id, bytes: reader.number()? },
            CHANGES_DISABLED => Self::ChangesDisabled { id },
            SNAPSHOT => Self::Snapshot { id, bytes: reader.number()? },
            LOCAL_FRAMES => {
                let count = usize::from(reader.byte()?);
                if count > MAX_LOCAL_FRAMES { return Err(Error::InvalidFrame); }
                let mut frames = Vec::with_capacity(count);
                for _ in 0..count {
                    let key = reader.request_serial()?;
                    let document = match reader.byte()? {
                        0 => FrameDocument::Blank,
                        1 => FrameDocument::Inline,
                        2 => FrameDocument::Fetched(reader.serial()?),
                        _ => return Err(Error::InvalidFrame),
                    };
                    frames.push(LocalFrame { key, document, name: reader.text()? });
                }
                Self::LocalFrames { id, frames }
            }
            BOXES => Self::Boxes { id, bytes: reader.number()? },
            FRAME_INPUT => Self::FrameInput { id, x: reader.number()?, y: reader.number()? },
            WHEEL_PROCESSED => Self::WheelProcessed { id },
            KEYBOARD_PROCESSED => Self::KeyboardProcessed { id },
            SELECTION_TEXT => Self::SelectionText { id, text: reader.text()? },
            MOUSE_PROCESSED => Self::MouseProcessed { id },
            SELECTED => Self::Selected { id, node: NonZeroU32::new(reader.number()?) },
            EXECUTED => Self::Executed { id },
            WORLD_CREATED => Self::WorldCreated { id, slot: WorldSlot::new(reader.byte()?)? },
            PREPARED => Self::Prepared { id },
            BY_VALUE => Self::ByValue { id, bytes: reader.number()? },
            VALUE_ERROR => Self::ValueError { id, reason: ValueFailure::from_code(reader.byte()?)? },
            EVALUATED => Self::Evaluated { id, value: Primitive::read(&mut reader)? },
            TITLE => Self::Title { id, bytes: reader.number()? },
            THROWN => Self::Thrown { id, value: Primitive::read(&mut reader)? },
            SERIALIZED => Self::Serialized { id, bytes: reader.number()? },
            POST => Self::Post {
                id, serial: reader.request_serial()?, content: reader.byte()?.try_into()?,
                bytes: reader.number()?, reference: reader.text()?,
            },
            CLIENT_POST => Self::ClientPost { id, bytes: reader.number()? },
            EXTENSION_BLOB => Self::ExtensionBlob { id, bytes: reader.number()? },
            DOWNLOAD => Self::Download { id, bytes: reader.number()?, address: reader.text()?, filename: reader.text()? },
            FRAME_POST => Self::RemoteFrame { id, action: FrameAction::Post(FrameMessage::parse(reader.payload()?)?) },
            FRAME_OPEN => Self::RemoteFrame { id, action: FrameAction::Open {
                viewport: FrameViewport::new(reader.number()?, reader.number()?)?,
                address: reader.text()?,
            } },
            FRAME_REMOVE => Self::RemoteFrame { id, action: FrameAction::Remove },
            FRAME_RELOAD => Self::RemoteFrame { id, action: FrameAction::Reload },
            FRAGMENT_CHANGED_PUSH | FRAGMENT_CHANGED_REPLACE => {
                let mode = if tag == FRAGMENT_CHANGED_PUSH { NavigationMode::Push } else { NavigationMode::Replace };
                Self::FragmentChanged { id, mode, address: reader.text()? }
            }
            NAVIGATION_URL_PUSH | NAVIGATION_URL_REPLACE => {
                let mode = if tag == NAVIGATION_URL_PUSH { NavigationMode::Push } else { NavigationMode::Replace };
                Self::NavigateUrl { id, mode, address: reader.text()? }
            }
            NAVIGATION_PUSH | NAVIGATION_REPLACE => {
                let mode = if tag == NAVIGATION_PUSH { NavigationMode::Push } else { NavigationMode::Replace };
                Self::Navigate { id, mode, reference: reader.text()? }
            }
            INTERCEPT_EXTENSION_READ => Self::InterceptExtensionRead {
                id, serial: reader.request_serial()?, reference: reader.text()?,
            },
            REQUEST | STYLE_REQUEST | SCRIPT_REQUEST => {
                let kind = match tag {
                    STYLE_REQUEST => RequestKind::Style,
                    SCRIPT_REQUEST => RequestKind::Script,
                    _ => RequestKind::Fetch,
                };
                Self::Request { id, serial: reader.request_serial()?, kind, reference: reader.text()? }
            }
            CLOSE_POPUP => Self::ClosePopup { id },
            IDLE => Self::Idle { id },
            WAKE_AFTER => Self::WakeAfter { id, milliseconds: NonZeroU32::new(reader.number()?).ok_or(Error::ZeroWakeDelay)? },
            AUDIO => Self::Audio {
                id,
                milliseconds: NonZeroU32::new(reader.number()?).ok_or(Error::ZeroWakeDelay)?,
                pcm: Box::new(reader.read()?),
            },
            HIT => Self::HitTest { id, node: NonZeroU32::new(reader.number()?) },
            RECTS => Self::ClientRects { id, bytes: reader.number()? },
            CONTENT_QUADS => Self::ContentQuads { id, bytes: reader.number()? },
            INSPECTOR_BOUNDS => Self::InspectorBounds { id, bytes: reader.number()? },
            COUNTERS => Self::Counters { id, nodes: reader.number()?, listeners: reader.number()? },
            NOTIFY => Self::Notify {
                id, serial: reader.serial()?,
                notification: BasicNotification {
                    title: reader.text()?, message: reader.text()?, icon_url: reader.text()?,
                },
            },
            OFFSCREEN_CONTEXTS..=OFFSCREEN_DOWNLOAD => {
                let serial = reader.serial()?;
                let request = match tag {
                    OFFSCREEN_CONTEXTS => OffscreenRequest::Contexts,
                    OFFSCREEN_CREATE => OffscreenRequest::Create(reader.text()?),
                    OFFSCREEN_CLOSE => OffscreenRequest::Close,
                    _ => OffscreenRequest::Download { address: reader.text()?, filename: reader.text()?.try_into()? },
                };
                Self::Offscreen { id, serial, request }
            }
            QUERY_TABS..=FOCUS_WINDOW => {
                let serial = reader.serial()?;
                let request = match tag {
                    QUERY_TABS => ExtensionTabs::Query,
                    OPEN_EXTENSION_PAGE => ExtensionTabs::OpenPage(reader.text()?),
                    ACTIVATE_TAB => ExtensionTabs::Activate(NonZeroU32::new(reader.number()?).ok_or(Error::InvalidWorker)?),
                    _ => ExtensionTabs::FocusWindow(NonZeroU32::new(reader.number()?).ok_or(Error::InvalidWorker)?),
                };
                Self::ManageTabs { id, serial, request }
            }
            GET_ACTION_TITLE..=GET_EXTENSION_TAB => {
                let serial = reader.serial()?;
                let tab = NonZeroU32::new(reader.number()?).ok_or(Error::InvalidWorker)?;
                let action = match tag {
                    GET_EXTENSION_TAB => ExtensionAction::GetTab,
                    GET_ACTION_TITLE => ExtensionAction::GetTitle,
                    SET_TITLE => ExtensionAction::SetTitle(reader.text()?),
                    GET_BADGE_TEXT => ExtensionAction::GetBadgeText,
                    SET_BADGE_TEXT => ExtensionAction::SetBadgeText(reader.text()?),
                    GET_BADGE_BACKGROUND => ExtensionAction::GetBadgeBackground,
                    _ => ExtensionAction::SetBadgeBackground(reader.read()?),
                };
                Self::TabAction { id, serial, tab, action }
            }
            INJECT_FILE | INJECT_FUNCTION | INJECT_ALL_FRAMES_FILE | INJECT_MAIN_FILE => {
                let serial = reader.serial()?;
                let tab = NonZeroU32::new(reader.number()?).ok_or(Error::InvalidWorker)?;
                let text = reader.text()?;
                let script = match tag {
                    INJECT_FILE => ExtensionScript::File(text),
                    INJECT_MAIN_FILE => ExtensionScript::MainFile(text),
                    INJECT_ALL_FRAMES_FILE => ExtensionScript::AllFramesFile(text),
                    _ => ExtensionScript::Function(text),
                };
                Self::InjectScript { id, serial, tab, script }
            }
            HEAP_USAGE => Self::HeapUsage { id, used: reader.number()?, allocated: reader.number()? },
            EXTENSION_MESSAGE | UNANSWERED | BROADCAST | DOCUMENT_REPLY | WRITE_CLIPBOARD | ALARM_GET | ALARM_CREATE
            | HOST_CONTAINS | HOST_REQUEST | HOST_REMOVE | PORT_CONNECT..=PORT_DISCONNECT => {
                Self::ExtensionMessage { id, message: reader.extension_message(tag)? }
            }
            WEB_LOCK => Self::WebLock { id, serial: reader.serial()?, command: LockCommand::read(&mut reader)? },
            QUERY_ACTIVE_TAB => Self::QueryActiveTab { id, serial: reader.serial()? },
            OPEN_EXTENSION_OPTIONS => Self::OpenExtensionOptions { id, serial: reader.serial()? },
            READ_EXTENSION_SETTING => Self::ReadExtensionSetting { id, serial: reader.serial()?, bytes: reader.number()? },
            WRITE_EXTENSION_SETTINGS => Self::WriteExtensionSettings { id, serial: reader.serial()?, bytes: reader.number()? },
            SESSION_STORAGE => Self::SessionStorage {
                id, serial: reader.serial()?, request: StorageRequest::read(&mut reader)?,
            },
            LOCAL_STORAGE => Self::LocalStorage {
                id, serial: reader.serial()?, request: StorageRequest::read(&mut reader)?,
            },
            READ_COOKIE => Self::ReadCookie { id, serial: reader.serial()? },
            WRITE_COOKIE => Self::WriteCookie { id, serial: reader.serial()?, bytes: reader.number()? },
            FRAGMENT_NAVIGATED => Self::FragmentNavigated { id },
            ADDRESS_SET => Self::AddressSet { id },
            IDENTITY_SET => Self::IdentitySet { id },
            EMULATED => Self::Emulated { id },
            EVALUATION_PENDING => Self::EvaluationPending { id },
            EVALUATION_CANCELED => Self::EvaluationCanceled { id },
            RELEASE_OBJECT => Self::ObjectReleased { id },
            RETAIN => Self::Retained { id, kind: match reader.byte()? {
                0 => ObjectKind::Object,
                1 => ObjectKind::Function,
                2 => ObjectKind::Array,
                3 => ObjectKind::Node,
                4 => ObjectKind::Promise,
                _ => return Err(Error::InvalidCall),
            } },
            GARBAGE_COLLECTED => Self::GarbageCollected { id },
            VIEWPORT => Self::Viewport {
                id,
                metrics: ViewportMetrics {
                    client_width: reader.number()?, client_height: reader.number()?,
                    content_width: reader.number()?, content_height: reader.number()?,
                    x: reader.number()?, y: reader.number()?,
                },
            },
            REQUEST_STATE => Self::RequestState {
                id, serial: reader.request_serial()?, state: RequestState::from_code(reader.byte()?)?,
            },
            WORKER_START..=WORKER_STOP | MODULE_START | REGISTER_SERVICE | REGISTER_MODULE | SERVICE_STATE => Self::Worker {
                id, serial: reader.request_serial()?,
                action: match tag {
                    SERVICE_STATE => WorkerAction::Registration(service_state(reader.payload()?)?),
                    WORKER_START | MODULE_START | REGISTER_SERVICE | REGISTER_MODULE => {
                        let mut body = Reader(reader.payload()?);
                        WorkerAction::Start { reference: body.text()?, kind: worker_kind(tag, &mut body)?, environment: body.0.to_vec() }
                    }
                    WORKER_MESSAGE => WorkerAction::Message(reader.payload()?.to_vec()),
                    WORKER_STOP if reader.payload()?.is_empty() => WorkerAction::Terminate,
                    _ => return Err(Error::InvalidWorker),
                },
            },
            SOCKET_TEXT..=SOCKET_ABORT => Self::Socket {
                id, serial: reader.request_serial()?,
                action: match tag {
                    SOCKET_TEXT => SocketAction::Text(reader.text()?),
                    SOCKET_BINARY => SocketAction::Binary(reader.payload()?.to_vec()),
                    SOCKET_CLOSE => SocketAction::Close(reader.socket_close()?),
                    SOCKET_OPEN => SocketAction::Open(reader.text()?),
                    SOCKET_ABORT if reader.payload()?.is_empty() => SocketAction::Abort,
                    _ => return Err(Error::InvalidSocket),
                },
            },
            COMPLETED => Self::Completed { id },
            FETCH => Self::Fetch {
                id, serial: reader.serial()?, destination: Destination::from_code(reader.byte()?)?,
                reference: reader.text()?,
            },
            _ => return Err(Error::UnknownTag(tag)),
        };
        reader.finish()?;
        reply.attachment_len()?;
        Ok(reply)
    }
}
