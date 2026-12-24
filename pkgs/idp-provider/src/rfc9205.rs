//! RFC 9205 (BCP 56) API gateway conformance contract
//! (issue #24970). Oracles: RFC 9205 §3 — an HTTP application
//! must make its caching behaviour explicit rather than relying
//! on heuristic defaults, so a protocol endpoint's responses
//! carry an explicit `Cache-Control` header, and a response whose
//! content is selected by request headers names every such header
//! in `Vary`; RFC 9205 §3/§4 — status codes carry their registered
//! meaning: errors are reported with a 4xx/5xx status, never as a
//! 200 OK response wrapping an error envelope, and the status
//! codes an endpoint may emit are the ones registered for HTTP.
//! The registry oracle is RFC 9110 §16.2.1: the registered status
//! codes are 100–103, 200–208, 226, 300–305, 307, 308, 400–418,
//! 421–426, 428, 429, 431, 451, 500–508, 510 and 511.
//!
//! This module is the executable form of those rules: the status
//! registry test, a `Cache-Control` directive parser, and the
//! conformance check a gateway runs over one response profile.
//! It is deliberately transport-free (no sockets, no header I/O
//! beyond plain values) so the contract can be tested in the
//! crate's normal test path.

/// True when `status` is a status code registered for HTTP
/// (RFC 9110 §16.2.1). Unregistered codes — including the gaps
/// inside each class range, such as 209 or 419 — are not
/// registered, however plausible they look.
pub fn is_registered_status(status: u16) -> bool {
    matches!(
        status,
        100..=103
            | 200..=208
            | 226
            | 300..=305
            | 307..=308
            | 400..=418
            | 421..=426
            | 428
            | 429
            | 431
            | 451
            | 500..=508
            | 510..=511
    )
}

/// True when `status` is a client- or server-error status
/// (4xx/5xx): the statuses an error may be reported with.
pub fn is_error_status(status: u16) -> bool {
    (400..=599).contains(&status)
}

/// Parse a `Cache-Control` header value into its directives:
/// `(name, value)` pairs with the name lowercased and any quoted
/// value unquoted. Directive names are case-insensitive
/// (RFC 9110 §5.2); malformed fragments without a name are
/// dropped rather than aborting the parse.
pub fn parse_cache_control(header: &str) -> Vec<(String, Option<String>)> {
    header
        .split(',')
        .filter_map(|part| {
            let part = part.trim();
            if part.is_empty() {
                return None;
            }
            match part.split_once('=') {
                Some((name, value)) => {
                    let name = name.trim().to_ascii_lowercase();
                    if name.is_empty() {
                        return None;
                    }
                    let value = value.trim().trim_matches('"').to_string();
                    Some((name, Some(value)))
                }
                None => Some((part.to_ascii_lowercase(), None)),
            }
        })
        .collect()
}

/// True when a `Cache-Control` header value states at least one
/// directive — the explicit caching statement RFC 9205 §3 asks
/// for, as opposed to an absent header (heuristic caching) or an
/// empty one.
pub fn has_explicit_cache_control(header: Option<&str>) -> bool {
    match header {
        Some(value) => !parse_cache_control(value).is_empty(),
        None => false,
    }
}

/// One conformance failure found in a response profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Violation {
    /// No explicit `Cache-Control` directive on the response.
    MissingCacheControl,
    /// The response varies by a request header that `Vary` does
    /// not name (and `Vary` is not `*`).
    MissingVary,
    /// An error envelope carried on a 200 OK status instead of a
    /// 4xx/5xx status.
    ErrorAsOk,
    /// The status code is not in the RFC 9110 registry.
    UnregisteredStatus,
}

/// The facts about one endpoint response that the conformance
/// check judges.
#[derive(Clone, Debug)]
pub struct ResponseProfile {
    /// The response's HTTP status code.
    pub status: u16,
    /// The `Cache-Control` header value, if the header is present.
    pub cache_control: Option<String>,
    /// The header names listed in the response's `Vary` header.
    pub vary: Vec<String>,
    /// The request headers the response content is selected by
    /// (the gateway's routing record for this endpoint).
    pub varies_by: Vec<String>,
    /// True when the response body is an error envelope (a
    /// problem report), whatever the status line says.
    pub is_error_envelope: bool,
}

/// Run the RFC 9205 conformance check over one response profile.
/// Returns every violation found, in rule order; an empty result
/// is a conforming response.
pub fn check_response(profile: &ResponseProfile) -> Vec<Violation> {
    let mut violations = Vec::new();
    if !is_registered_status(profile.status) {
        violations.push(Violation::UnregisteredStatus);
    }
    if profile.is_error_envelope && !is_error_status(profile.status) {
        violations.push(Violation::ErrorAsOk);
    }
    if !has_explicit_cache_control(profile.cache_control.as_deref()) {
        violations.push(Violation::MissingCacheControl);
    }
    let vary_star = profile.vary.iter().any(|v| v.trim() == "*");
    if !vary_star {
        let named: Vec<String> = profile
            .vary
            .iter()
            .map(|v| v.trim().to_ascii_lowercase())
            .collect();
        let missing = profile
            .varies_by
            .iter()
            .any(|h| !named.contains(&h.trim().to_ascii_lowercase()));
        if missing {
            violations.push(Violation::MissingVary);
        }
    }
    violations
}
