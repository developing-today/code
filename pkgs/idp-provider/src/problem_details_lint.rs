//! RFC 9457 problem-details lint (#25584).
//!
//! Oracle: the issue's acceptance criteria, restating RFC 9457 —
//! a problem-details response uses the `application/problem+json`
//! media type; the body's `status` member, when present, matches
//! the HTTP status line; `type` is an absolute URI or the default
//! `about:blank`; `detail` is human-readable and must not leak
//! implementation internals such as stack traces; and clients
//! MUST NOT automatically dereference the `type` or `instance`
//! URIs.
//!
//! The lint is pure: it consumes a snapshot of one problem
//! response plus the consuming client's behaviour flags.

/// One problem-details response snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemResponse {
    pub route: String,
    /// The HTTP status line code.
    pub status: u16,
    /// The response Content-Type header value.
    pub content_type: String,
    /// The body's `status` member, if present.
    pub body_status: Option<u16>,
    /// The body's `type` member (RFC 9457 defaults to
    /// `about:blank` when absent — pass `"about:blank"` then).
    pub type_uri: String,
    /// The body's `detail` member, if present.
    pub detail: Option<String>,
    /// True when the consuming client automatically dereferences
    /// the `type` URI.
    pub client_dereferences_type: bool,
    /// True when the consuming client automatically dereferences
    /// the `instance` URI.
    pub client_dereferences_instance: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemRule {
    /// Content-Type is not application/problem+json.
    WrongContentType,
    /// Body `status` disagrees with the status line.
    StatusMismatch,
    /// `type` is neither `about:blank` nor an absolute URI.
    TypeNotAbsolute,
    /// `detail` carries stack-trace / panic markers.
    StackTraceInDetail,
    /// Client automatically dereferences `type`/`instance`.
    ClientDereferencesUri,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemFinding {
    pub rule: ProblemRule,
    pub subject: String,
    pub detail: String,
}

/// The media type of a Content-Type value, lowercased, without
/// parameters.
pub fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// Whether `uri` is an absolute URI: a valid scheme followed by
/// `:` (RFC 3986 §4.3). `about:blank` qualifies by this test and
/// is also the RFC 9457 default.
pub fn is_absolute_uri(uri: &str) -> bool {
    let Some(colon) = uri.find(':') else {
        return false;
    };
    let scheme = &uri[..colon];
    !scheme.is_empty()
        && scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

const STACK_MARKERS: &[&str] = &[
    "stack backtrace",
    "stack trace:",
    "traceback (most recent call last)",
    "goroutine ",
    "panic:",
    "\n\tat ",
    "org.springframework",
    "at java.",
    "at com.",
];

/// Whether a `detail` string leaks implementation internals.
pub fn detail_leaks_internals(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    STACK_MARKERS.iter().any(|m| lower.contains(m))
}

/// Run the lint over one problem response.
pub fn lint(resp: &ProblemResponse) -> Vec<ProblemFinding> {
    let mut findings = Vec::new();
    if media_type(&resp.content_type) != "application/problem+json" {
        findings.push(ProblemFinding {
            rule: ProblemRule::WrongContentType,
            subject: resp.route.clone(),
            detail: format!(
                "route {} returns problem details as {:?}; RFC 9457 requires \
                 application/problem+json",
                resp.route, resp.content_type
            ),
        });
    }
    if let Some(body_status) = resp.body_status {
        if body_status != resp.status {
            findings.push(ProblemFinding {
                rule: ProblemRule::StatusMismatch,
                subject: resp.route.clone(),
                detail: format!(
                    "route {} status line is {} but the problem body's status \
                     member is {body_status}; they must agree (RFC 9457 §3.1)",
                    resp.route, resp.status
                ),
            });
        }
    }
    if resp.type_uri != "about:blank" && !is_absolute_uri(&resp.type_uri) {
        findings.push(ProblemFinding {
            rule: ProblemRule::TypeNotAbsolute,
            subject: resp.route.clone(),
            detail: format!(
                "route {} problem type {:?} is not an absolute URI or \
                 about:blank (RFC 9457 §3.1)",
                resp.route, resp.type_uri
            ),
        });
    }
    if let Some(detail) = &resp.detail {
        if detail_leaks_internals(detail) {
            findings.push(ProblemFinding {
                rule: ProblemRule::StackTraceInDetail,
                subject: resp.route.clone(),
                detail: format!(
                    "route {} problem detail leaks a stack trace / internal \
                     marker; detail must be a human-readable explanation only",
                    resp.route
                ),
            });
        }
    }
    if resp.client_dereferences_type || resp.client_dereferences_instance {
        findings.push(ProblemFinding {
            rule: ProblemRule::ClientDereferencesUri,
            subject: resp.route.clone(),
            detail: format!(
                "client of route {} automatically dereferences problem \
                 type/instance URIs; RFC 9457 forbids automatic dereferencing",
                resp.route
            ),
        });
    }
    findings
}
