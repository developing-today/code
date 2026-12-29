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

fn normalize_etag(etag: &str) -> &str {
    etag.trim()
}

fn normalize_coding(coding: &str) -> String {
    coding.trim().to_ascii_lowercase()
}

fn is_strong(etag: &str) -> bool {
    let trimmed = normalize_etag(etag);
    !trimmed.is_empty() && !trimmed.starts_with("W/")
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
        let mut seen_dims = Vec::with_capacity(handler.negotiates.len());
        for dim in &handler.negotiates {
            if seen_dims.contains(dim) {
                continue;
            }
            seen_dims.push(*dim);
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
        let norm_etag_a = normalize_etag(etag_a);
        if !is_strong(norm_etag_a) {
            continue;
        }
        let norm_coding_a = normalize_coding(coding_a);
        for (coding_b, etag_b) in handler.etags_by_coding.iter().skip(i + 1) {
            let norm_etag_b = normalize_etag(etag_b);
            if !is_strong(norm_etag_b) {
                continue;
            }
            let norm_coding_b = normalize_coding(coding_b);
            if norm_coding_a != norm_coding_b && norm_etag_a == norm_etag_b {
                findings.push(NegotiationFinding {
                    rule: NegotiationRule::SharedStrongEtagAcrossCodings,
                    detail: format!(
                        "{} serves codings {coding_a} and {coding_b} under the same strong ETag {norm_etag_a}",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn base_profile() -> HandlerProfile {
        HandlerProfile {
            name: "token".to_string(),
            negotiates: vec![NegotiatedDimension::AcceptEncoding],
            vary: Some("Accept-Encoding".to_string()),
            etags_by_coding: vec![],
        }
    }

    #[test]
    fn ows_padded_strong_etag_across_codings_is_flagged() {
        let mut h = base_profile();
        h.etags_by_coding = vec![
            ("identity".to_string(), "\"v1\"".to_string()),
            ("gzip".to_string(), " \"v1\" ".to_string()),
        ];
        let found = audit_handler(&h);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].rule,
            NegotiationRule::SharedStrongEtagAcrossCodings
        );
    }

    #[test]
    fn ows_padded_weak_etag_is_exempt() {
        let mut h = base_profile();
        h.etags_by_coding = vec![
            ("identity".to_string(), " W/\"v1\"".to_string()),
            ("gzip".to_string(), "W/\"v1\" ".to_string()),
        ];
        assert!(audit_handler(&h).is_empty());
    }

    #[test]
    fn empty_or_blank_etag_is_not_treated_as_strong() {
        let mut h = base_profile();
        h.etags_by_coding = vec![
            ("identity".to_string(), "   ".to_string()),
            ("gzip".to_string(), "".to_string()),
        ];
        assert!(audit_handler(&h).is_empty());
    }

    #[test]
    fn same_coding_different_case_is_not_flagged() {
        let mut h = base_profile();
        h.etags_by_coding = vec![
            ("gzip".to_string(), "\"v1\"".to_string()),
            (" GZIP ".to_string(), "\"v1\"".to_string()),
        ];
        assert!(audit_handler(&h).is_empty());
    }

    #[test]
    fn duplicate_negotiated_dimension_emits_single_finding() {
        let mut h = base_profile();
        h.negotiates = vec![
            NegotiatedDimension::AcceptEncoding,
            NegotiatedDimension::AcceptEncoding,
        ];
        h.vary = None;
        let found = audit_handler(&h);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, NegotiationRule::MissingVaryDimension);
    }
}
