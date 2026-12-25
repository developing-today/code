//! RFC 7797 "b64" critical-parameter enforcement for JWS verifiers
//! (issue #25049).
//!
//! Oracles: RFC 7797 §3 — when the "b64" Header Parameter is present
//! in a JWS Protected Header, "b64" MUST be listed in the "crit"
//! Header Parameter, and a verifier that does not understand it MUST
//! reject the input; the parameter fixes whether the payload is
//! base64url-encoded (the RFC 7515 default) or unencoded (detached
//! or in-line). RFC 7515 §4.3 — every name in "crit" MUST be present
//! as a Header Parameter, MUST be understood and processed, MUST
//! NOT be empty, and MUST NOT occur more than once; "crit" itself
//! MUST NOT be empty when present.
//!
//! This module is the pre-signature gate those rules define: a JWS
//! verifier supporting "b64" runs [`verify_b64_crit`] on the
//! protected-header facts before any signature computation, so a
//! token whose "b64" usage is not integrity-declared via "crit" is
//! rejected before signature checks. The endpoint profile fixes the
//! one "b64" mode the endpoint accepts, so the resolved mode is
//! never negotiated per token beyond that fixed profile. It is
//! deliberately parsing-free (the caller supplies the extracted
//! header facts) so the gate can be tested in the crate's normal
//! test path.

/// The "crit" name of the RFC 7797 unencoded-payload extension.
pub const B64_CRIT_NAME: &str = "b64";

/// The payload encoding a JWS verifier must use for one token,
/// resolved from the "b64" Header Parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum B64Mode {
    /// Payload is base64url-encoded ("b64": true, or the parameter
    /// is absent — the RFC 7515 default).
    Encoded,
    /// Payload is unencoded ("b64": false, RFC 7797).
    Unencoded,
}

impl B64Mode {
    /// Resolve the mode from the raw "b64" parameter value;
    /// `None` is the RFC 7515 default (encoded).
    pub fn from_param(b64: Option<bool>) -> Self {
        match b64 {
            Some(false) => B64Mode::Unencoded,
            _ => B64Mode::Encoded,
        }
    }
}

/// The fixed "b64" profile of one endpoint. A token whose resolved
/// mode the profile does not admit is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointProfile {
    /// The endpoint only accepts base64url-encoded payloads.
    EncodedOnly,
    /// The endpoint only accepts RFC 7797 unencoded payloads
    /// (detached or in-line).
    UnencodedOnly,
    /// The endpoint accepts either mode, as declared per token.
    Either,
}

impl EndpointProfile {
    /// Whether this profile admits `mode`.
    pub fn admits(self, mode: B64Mode) -> bool {
        match self {
            EndpointProfile::EncodedOnly => mode == B64Mode::Encoded,
            EndpointProfile::UnencodedOnly => mode == B64Mode::Unencoded,
            EndpointProfile::Either => true,
        }
    }
}

/// The protected-header facts the "b64"/"crit" gate decides on,
/// extracted by the caller's header parser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectedHeaderFacts<'a> {
    /// The "b64" Header Parameter value, when present.
    pub b64: Option<bool>,
    /// The "crit" Header Parameter entries, in header order.
    /// An absent "crit" is an empty slice.
    pub crit: &'a [&'a str],
}

/// Why the pre-signature gate rejected a token. Every variant is a
/// rejection before signature verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum B64CritError {
    /// "b64" is present but "crit" does not list it
    /// (RFC 7797 §3: the parameter MUST be integrity-declared).
    MissingB64InCrit,
    /// "crit" lists "b64" but the "b64" parameter is absent
    /// (RFC 7515 §4.3: crit names MUST be present parameters).
    CritListsB64WithoutParam,
    /// A "crit" entry is empty (RFC 7515 §4.3).
    EmptyCritEntry,
    /// A "crit" entry occurs more than once (RFC 7515 §4.3).
    DuplicateCritEntry(String),
    /// A "crit" entry names an extension this verifier does not
    /// understand (RFC 7515 §4.3: crit extensions MUST be
    /// understood and processed, else the input is rejected).
    UnknownCritEntry(String),
    /// The resolved mode is outside the endpoint's fixed profile.
    ProfileMismatch {
        /// The endpoint's fixed profile.
        profile: EndpointProfile,
        /// The mode the token resolved to.
        resolved: B64Mode,
    },
}

impl std::fmt::Display for B64CritError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            B64CritError::MissingB64InCrit => {
                write!(f, "\"b64\" header parameter is not listed in \"crit\"")
            }
            B64CritError::CritListsB64WithoutParam => {
                write!(f, "\"crit\" lists \"b64\" but the parameter is absent")
            }
            B64CritError::EmptyCritEntry => write!(f, "\"crit\" contains an empty entry"),
            B64CritError::DuplicateCritEntry(name) => {
                write!(f, "\"crit\" lists \"{name}\" more than once")
            }
            B64CritError::UnknownCritEntry(name) => {
                write!(f, "\"crit\" extension \"{name}\" is not understood")
            }
            B64CritError::ProfileMismatch { profile, resolved } => write!(
                f,
                "resolved b64 mode {resolved:?} is outside the endpoint profile {profile:?}"
            ),
        }
    }
}

impl std::error::Error for B64CritError {}

/// Run the RFC 7797 / RFC 7515 §4.3 pre-signature gate.
///
/// `extra_understood` names "crit" extensions other than "b64"
/// that this verifier understands and processes; any other "crit"
/// entry is rejected as unknown. On success, returns the one
/// payload mode the verifier must use for this token.
pub fn verify_b64_crit(
    header: ProtectedHeaderFacts<'_>,
    profile: EndpointProfile,
    extra_understood: &[&str],
) -> Result<B64Mode, B64CritError> {
    let mut b64_in_crit = false;
    for (i, entry) in header.crit.iter().enumerate() {
        if entry.is_empty() {
            return Err(B64CritError::EmptyCritEntry);
        }
        if header.crit[..i].contains(entry) {
            return Err(B64CritError::DuplicateCritEntry((*entry).to_string()));
        }
        if *entry == B64_CRIT_NAME {
            b64_in_crit = true;
        } else if !extra_understood.contains(entry) {
            return Err(B64CritError::UnknownCritEntry((*entry).to_string()));
        }
    }
    match (header.b64, b64_in_crit) {
        (Some(_), false) => return Err(B64CritError::MissingB64InCrit),
        (None, true) => return Err(B64CritError::CritListsB64WithoutParam),
        _ => {}
    }
    let resolved = B64Mode::from_param(header.b64);
    if !profile.admits(resolved) {
        return Err(B64CritError::ProfileMismatch { profile, resolved });
    }
    Ok(resolved)
}
