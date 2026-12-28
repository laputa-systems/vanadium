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

/// Current state of a taken asynchronous GET awaiting one completion.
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

/// The browser selects the representation from the final HTTP response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponseFormat {
    /// A UTF-8 text response.
    Text,
    /// The raw bytes of an application/wasm response. The consumer
    /// still has to validate the WebAssembly module.
    Wasm,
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
    pub fn validate_completion(&self, pending: &FromPage) -> Result<(), Error> {
        self.attachment_len()?;
        pending.attachment_len()?;
        let FromPage::Request { serial, kind, .. } = pending else { return Err(Error::UnexpectedReply) };
        match self {
            Self::NetworkError { serial: number, .. } if serial == number => Ok(()),
            Self::Response { serial: number, format, status, .. } if serial == number
                && (*kind == RequestKind::Fetch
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
