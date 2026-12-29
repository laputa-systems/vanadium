use crate::{Error, FromPage, ToPage};

/// Destination of a queued, browser-mediated GET. The browser validates
/// the response type and status before forwarding live styles or scripts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestKind {
    /// A fetch or XMLHttpRequest, including non-success HTTP responses.
    Fetch,
    /// A UTF-8 CSS stylesheet.
    Style,
    /// A UTF-8 JavaScript resource.
    Script,
}

/// Bodies crossing from a document carry a fixed media type. The browser
/// supplies all other headers, including length and origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PostType {
    Untyped = 0,
    Text = 1,
    Binary = 2,
    Json = 3,
    Form = 4,
}

impl TryFrom<u8> for PostType {
    type Error = Error;
    fn try_from(value: u8) -> Result<Self, Error> {
        match value {
            0 => Ok(Self::Untyped),
            1 => Ok(Self::Text),
            2 => Ok(Self::Binary),
            3 => Ok(Self::Json),
            4 => Ok(Self::Form),
            _ => Err(Error::InvalidReference),
        }
    }
}

impl PostType {
    /// The value of Content-Type on the wire, absent for untyped bytes.
    pub fn media_type(self) -> Option<&'static str> {
        Some(match self {
            Self::Untyped => return None,
            Self::Text => "text/plain;charset=UTF-8",
            Self::Binary => "application/octet-stream",
            Self::Json => "application/json",
            Self::Form => "application/x-www-form-urlencoded;charset=UTF-8",
        })
    }
}

/// Current state of a taken asynchronous request awaiting one completion.
///
/// ```
/// use std::num::NonZeroU64;
/// use web_protocol::{FromPage, RequestState, ToPage};
/// let id = NonZeroU64::MIN;
/// let serial = NonZeroU64::MAX;
/// let check = ToPage::CheckRequest { id, serial };
/// let reply = FromPage::RequestState { id, serial, state: RequestState::Aborted };
/// reply.validate_reply(&check)?;
/// # Ok::<(), web_protocol::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestState {
    /// The page is still awaiting the transfer.
    Live,
    /// The request was aborted or reopened. Cancel the transfer and release
    /// the slot with [`ToPage::NetworkError`].
    Aborted,
}

/// The browser selects the representation from the HTTP response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponseFormat {
    /// A UTF-8 text response.
    Text,
    /// The raw bytes of an application/wasm response. The consumer
    /// still has to validate the WebAssembly module.
    Wasm,
    /// The raw bytes of an image/png response. The transport does not decode images.
    Png,
    /// UTF-8 application/json. The recipient parses the document.
    Json,
    /// A same-origin Location reference for the document's POST redirect.
    Location,
}

impl ToPage {
    /// Match a completion to a queued [`FromPage::Request`] by page-local serial.
    /// The poll and completion use independent message IDs. The
    /// embedder retains outstanding serials per page and consumes each once.
    ///
    /// ```
    /// use std::num::NonZeroU64;
    /// use web_protocol::{FromPage, RequestKind, ResponseFormat, ToPage};
    /// let id = NonZeroU64::MIN;
    /// let serial = NonZeroU64::new(7).unwrap();
    /// let pending = FromPage::Request { id, serial, kind: RequestKind::Fetch, reference: "/data".into() };
    /// pending.validate_reply(&ToPage::TakeRequest { id })?;
    /// let id = NonZeroU64::new(2).unwrap();
    /// let response = ToPage::Response { id, serial, status: 200, format: ResponseFormat::Text, bytes: 2 };
    /// response.validate_completion(&pending)?;
    /// assert_eq!(response.response_text(b"ok")?, "ok");
    /// FromPage::Completed { id }.validate_reply(&response)?;
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Rejects mismatched serials, unrelated operations and non-text, partial,
    /// bodyless-status or unsuccessful responses to style and script requests.
    /// A local extension read accepts a JSON 200 or a network error.
    pub fn validate_completion(&self, pending: &FromPage) -> Result<(), Error> {
        self.attachment_len()?;
        pending.attachment_len()?;
        let (serial, kind) = match pending {
            FromPage::Request { serial, kind, .. } => (serial, *kind),
            FromPage::Post { serial, .. } => (serial, RequestKind::Fetch),
            FromPage::InterceptExtensionRead { serial, .. } => return match self {
                Self::NetworkError { serial: number, .. }
                | Self::Response { serial: number, status: 200, format: ResponseFormat::Json, .. }
                    if serial == number => Ok(()),
                _ => Err(Error::UnexpectedReply),
            },
            _ => return Err(Error::UnexpectedReply),
        };
        match self {
            Self::NetworkError { serial: number, .. } if serial == number => Ok(()),
            Self::Response { serial: number, format, status, .. } if serial == number
                && (*format != ResponseFormat::Location || matches!(pending, FromPage::Post { .. }))
                && (kind == RequestKind::Fetch
                    || (*format == ResponseFormat::Text && matches!(status, 200..=203 | 207..=299))) => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    /// Validate a sealed response attachment and borrow its UTF-8 text.
    /// The transport checks the seal before passing the bytes here.
    ///
    /// # Errors
    /// Rejects messages other than text [`Self::Response`], invalid fields,
    /// mismatched lengths and invalid UTF-8.
    pub fn response_text<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        let text = self.exact_body(ResponseFormat::Text, body)?;
        std::str::from_utf8(text).map_err(|_| Error::InvalidUtf8)
    }

    /// Borrow the UTF-8 payload of a sealed application/json response.
    ///
    /// # Errors
    /// Rejects other formats, invalid fields, mismatched lengths or invalid UTF-8.
    pub fn json_text<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        let text = self.exact_body(ResponseFormat::Json, body)?;
        std::str::from_utf8(text).map_err(|_| Error::InvalidUtf8)
    }

    /// Borrow the Location header for a document POST redirect.
    ///
    /// # Errors
    /// Rejects invalid status, length, format and non-local references.
    pub fn redirect_location<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        let bytes = self.exact_body(ResponseFormat::Location, body)?;
        let location = std::str::from_utf8(bytes).map_err(|_| Error::InvalidUtf8)?;
        crate::validate_relative_url(location)?;
        Ok(location)
    }

    /// Borrow the sealed bytes of an image/png reply without decoding them.
    ///
    /// # Errors
    /// Rejects other messages and formats, invalid fields and mismatched lengths.
    pub fn png_bytes<'a>(&self, body: &'a [u8]) -> Result<&'a [u8], Error> {
        self.exact_body(ResponseFormat::Png, body)
    }

    /// Borrow the sealed bytes of an application/wasm reply without interpreting them.
    /// The transport checks the seal before passing the bytes here.
    ///
    /// # Errors
    /// Rejects other messages and formats, invalid fields and mismatched lengths.
    pub fn wasm_bytes<'a>(&self, body: &'a [u8]) -> Result<&'a [u8], Error> {
        self.exact_body(ResponseFormat::Wasm, body)
    }

    fn exact_body<'a>(&self, expected: ResponseFormat, body: &'a [u8]) -> Result<&'a [u8], Error> {
        if !matches!(self, Self::Response { format, .. } if *format == expected) {
            return Err(Error::UnexpectedReply);
        }
        let len = self.attachment_len()?.ok_or(Error::UnexpectedReply)?;
        if body.len() < len { return Err(Error::Truncated); }
        if body.len() > len { return Err(Error::TrailingData); }
        Ok(body)
    }
}
