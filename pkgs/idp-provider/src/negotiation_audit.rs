//! HTTP content-negotiation audit (issue #25425).
//!
//! Oracles: RFC 9110 — when a response is selected by proactive
//! negotiation over a request header field, the origin must send a
//! `Vary` header naming that field, or a shared cache may replay the
//! selected representation to a client that never asked for it
//! (§12.5.5, §13.4). A strong `ETag` is a validator for one exact
//! representation: two different content codings of a resource must
//! not carry the same strong ETag, or a conditional request can be
//! answered with a representation in a coding the client cannot use
//! (§8.8.3). Weak ETags (`W/…`) make no such promise and are exempt.
//! `Vary: *` marks the response uncacheable by construction and is
//! reported so the handler can be checked for intent.

/// A request header a handler can negotiate over.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NegotiatedDimension {
    Accept,
    AcceptEncoding,
    AcceptLanguage,
    AcceptCharset,
}

impl NegotiatedDimension {
    /// The header field name, as it must appear in `Vary`.
    #[must_use]
    pub const fn header_name(self) -> &'static str {
        match self {
            Self::Accept => "Accept",
            Self::AcceptEncoding => "Accept-Encoding",
            Self::AcceptLanguage => "Accept-Language",
            Self::AcceptCharset => "Accept-Charset",
        }
    }
}

/// One handler, reduced to what the audit inspects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandlerProfile {
    pub name: String,
    /// The dimensions this handler actually negotiates over.
    pub negotiates: Vec<NegotiatedDimension>,
    /// The handler's `Vary` header value, when it sends one.
    pub vary: Option<String>,
    /// `(content-coding, ETag)` pairs the handler serves for one
    /// resource; the identity coding is `"identity"`.
    pub etags_by_coding: Vec<(String, String)>,
}

/// The audit rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NegotiationRule {
    /// A negotiated dimension is not named in `Vary`.
    MissingVaryDimension,
    /// Two codings share one strong ETag.
    SharedStrongEtagAcrossCodings,
    /// The handler sends `Vary: *`.
    VaryStar,
}

/// One audit finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegotiationFinding {
    pub rule: NegotiationRule,
    pub detail: String,
}

fn vary_tokens(vary: &str) -> Vec<String> {
    vary.split(',')
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

fn is_strong(etag: &str) -> bool {
    !etag.starts_with("W/")
}

/// Audit one handler against every rule.
#[must_use]
pub fn audit_handler(handler: &HandlerProfile) -> Vec<NegotiationFinding> {
    let mut findings = Vec::new();
    let tokens = handler.vary.as_deref().map(vary_tokens).unwrap_or_default();
    if tokens.iter().any(|t| t == "*") {
        findings.push(NegotiationFinding {
            rule: NegotiationRule::VaryStar,
            detail: format!(
                "{} sends Vary: *; the response is uncacheable by construction",
                handler.name
            ),
        });
    } else {
        for dim in &handler.negotiates {
            if !tokens
                .iter()
                .any(|t| t == &dim.header_name().to_ascii_lowercase())
            {
                findings.push(NegotiationFinding {
                    rule: NegotiationRule::MissingVaryDimension,
                    detail: format!(
                        "{} negotiates on {} but Vary does not name it",
                        handler.name,
                        dim.header_name()
                    ),
                });
            }
        }
    }
    for (i, (coding_a, etag_a)) in handler.etags_by_coding.iter().enumerate() {
        if !is_strong(etag_a) {
            continue;
        }
        for (coding_b, etag_b) in handler.etags_by_coding.iter().skip(i + 1) {
            if coding_a != coding_b && etag_a == etag_b {
                findings.push(NegotiationFinding {
                    rule: NegotiationRule::SharedStrongEtagAcrossCodings,
                    detail: format!(
                        "{} serves codings {coding_a} and {coding_b} under the same strong ETag {etag_a}",
                        handler.name
                    ),
                });
            }
        }
    }
    findings
}

/// Audit a set of handlers, concatenating findings.
#[must_use]
pub fn audit_handlers(handlers: &[HandlerProfile]) -> Vec<NegotiationFinding> {
    handlers.iter().flat_map(audit_handler).collect()
}
