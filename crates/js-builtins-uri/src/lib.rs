//! Intrinsic tables for uri.

use js_runtime::{Entry, unsupported_method};

pub const GLOBALS: &[Entry] = &[
    unsupported_method("decodeURI", 1, "decodeURI"),
    unsupported_method("decodeURIComponent", 1, "decodeURIComponent"),
    unsupported_method("encodeURI", 1, "encodeURI"),
    unsupported_method("encodeURIComponent", 1, "encodeURIComponent"),
    unsupported_method("escape", 1, "escape"),
    unsupported_method("unescape", 1, "unescape"),
];
