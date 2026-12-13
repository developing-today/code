//! RFC 9396 `authorization_details` parser and JAR/PAR enforcement
//! gate (issue #25091).
//!
//! Oracles: RFC 9396 §2 — `authorization_details` is a JSON array of
//! objects; every object carries a `type` field whose value is a
//! string identifying the authorization-details type, and this
//! issue requires the `type` discriminators in one array to be
//! unique. String comparison is the RFC 8259 exact comparison:
//! two strings are equal only when their code point sequences are
//! identical — no case folding, no Unicode normalization — so
//! `"Payment"` and `"payment"` are different types, and a composed
//! `é` (U+00E9) differs from `e` + combining acute (U+0301).
//! RFC 9396 §7 (Security Considerations) together with RFC 9126
//! (PAR) and RFC 9101 (JAR): authorization details for sensitive
//! transactions must travel over an integrity-protected channel —
//! a pushed authorization request or a signed request object —
//! never as plain query parameters of a front-channel request,
//! where they can be logged, leaked, and tampered with.
//!
//! The parser consumes the already-decoded JSON value (or its JSON
//! text) so it can be tested in the crate's normal test path; the
//! gate consumes the parsed details plus the request-channel facts
//! the caller extracted, and is parsing-free beyond that.

use std::collections::HashSet;
use std::fmt;

/// One validated `authorization_details` entry (RFC 9396 §2).
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorizationDetail {
    /// The `type` discriminator, compared by exact string equality.
    pub detail_type: String,
    /// The entry object as decoded, preserved verbatim for the
    /// type-specific fields (`locations`, `actions`, `identifier`,
    /// `datatypes`, and type-defined extensions).
    pub raw: serde_json::Value,
}

/// Why an `authorization_details` value was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The top-level value is not a JSON array.
    NotAnArray,
    /// The array is present but empty: it requests no authorization
    /// and is rejected rather than silently ignored.
    EmptyArray,
    /// Entry at this index is not a JSON object.
    EntryNotObject(usize),
    /// Entry at this index has no `type` field.
    MissingType(usize),
    /// Entry at this index has a `type` that is not a string.
    TypeNotString(usize),
    /// Entry at this index has an empty `type` string, which cannot
    /// discriminate anything.
    EmptyType(usize),
    /// This `type` value already occurred earlier in the array
    /// (exact string comparison); discriminators must be unique.
    DuplicateType(String),
    /// The JSON text form did not decode.
    InvalidJson(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::NotAnArray => write!(f, "authorization_details is not an array"),
            ParseError::EmptyArray => write!(f, "authorization_details array is empty"),
            ParseError::EntryNotObject(i) => {
                write!(f, "authorization_details[{i}] is not an object")
            }
            ParseError::MissingType(i) => {
                write!(f, "authorization_details[{i}] has no \"type\" field")
            }
            ParseError::TypeNotString(i) => {
                write!(f, "authorization_details[{i}].type is not a string")
            }
            ParseError::EmptyType(i) => {
                write!(f, "authorization_details[{i}].type is empty")
            }
            ParseError::DuplicateType(t) => {
                write!(f, "duplicate authorization_details type {t:?}")
            }
            ParseError::InvalidJson(e) => write!(f, "invalid JSON: {e}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parse and validate an `authorization_details` value that the
/// caller has already decoded from JSON. Uniqueness of `type`
/// discriminators uses exact string comparison (RFC 8259): the
/// strings Rust compares here are the decoded code point sequences,
/// so JSON escape forms of the same string compare equal, while
/// case variants and normalization variants compare different.
pub fn parse_authorization_details(
    value: &serde_json::Value,
) -> Result<Vec<AuthorizationDetail>, ParseError> {
    let entries = value.as_array().ok_or(ParseError::NotAnArray)?;
    if entries.is_empty() {
        return Err(ParseError::EmptyArray);
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(entries.len());
    let mut out = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let object = entry.as_object().ok_or(ParseError::EntryNotObject(i))?;
        let raw_type = object.get("type").ok_or(ParseError::MissingType(i))?;
        let detail_type = raw_type.as_str().ok_or(ParseError::TypeNotString(i))?;
        if detail_type.is_empty() {
            return Err(ParseError::EmptyType(i));
        }
        if !seen.insert(detail_type) {
            return Err(ParseError::DuplicateType(detail_type.to_string()));
        }
        out.push(AuthorizationDetail {
            detail_type: detail_type.to_string(),
            raw: entry.clone(),
        });
    }
    Ok(out)
}

/// Parse and validate `authorization_details` from its JSON text
/// form (as carried, URL-decoded, in a request). Decoding follows
/// RFC 8259, so `"\u0070ayment"` and `"payment"` are the same
/// string for the uniqueness check.
pub fn parse_authorization_details_str(
    text: &str,
) -> Result<Vec<AuthorizationDetail>, ParseError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
    parse_authorization_details(&value)
}

/// How the authorization request reached the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestChannel {
    /// Plain front-channel authorization request: parameters ride
    /// the redirect URI query — visible, loggable, tamperable.
    Plain,
    /// Pushed authorization request (RFC 9126): parameters were
    /// posted directly to the PAR endpoint; the front channel
    /// carries only the opaque `request_uri`.
    PushedPar,
    /// Signed request object (RFC 9101, JAR): parameters are inside
    /// a JWS whose signature the server verified.
    SignedRequestObject,
}

impl RequestChannel {
    /// Whether this channel integrity-protects the request
    /// parameters against front-channel tampering and leakage.
    pub fn is_protected(self) -> bool {
        match self {
            RequestChannel::Plain => false,
            RequestChannel::PushedPar | RequestChannel::SignedRequestObject => true,
        }
    }
}

/// Why the enforcement gate rejected a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateError {
    /// A detail whose `type` the profile marks sensitive arrived
    /// over an unprotected channel.
    UnprotectedSensitiveType(String),
}

impl fmt::Display for GateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GateError::UnprotectedSensitiveType(t) => write!(
                f,
                "sensitive authorization_details type {t:?} requires PAR or JAR protection"
            ),
        }
    }
}

impl std::error::Error for GateError {}

/// Enforce the PAR/JAR protection requirement: if any detail's
/// `type` is in `sensitive_types` (exact string comparison), the
/// request must have arrived over a protected channel
/// ([`RequestChannel::PushedPar`] or
/// [`RequestChannel::SignedRequestObject`]). Details whose types
/// are not marked sensitive, and requests with no details at all,
/// pass on any channel.
pub fn enforce_protection(
    details: &[AuthorizationDetail],
    channel: RequestChannel,
    sensitive_types: &[&str],
) -> Result<(), GateError> {
    if channel.is_protected() {
        return Ok(());
    }
    for detail in details {
        if sensitive_types.iter().any(|t| *t == detail.detail_type) {
            return Err(GateError::UnprotectedSensitiveType(
                detail.detail_type.clone(),
            ));
        }
    }
    Ok(())
}
