//! WWW-Authenticate challenge lint (#25563).
//!
//! Oracle: the issue's acceptance criteria, restating RFC 9110
//! Section 11 — a server generating a 401 (Unauthorized) response
//! MUST send a WWW-Authenticate header field containing at least
//! one challenge applicable to the target resource; when no
//! challenge applies, 403 (Forbidden) is the appropriate status
//! instead. The 407 proxy analogue MUST carry Proxy-Authenticate.
//!
//! The lint is pure: it consumes snapshots of handler responses
//! (status, headers, and whether an authentication challenge
//! applies to the route) and emits findings. It performs no I/O.

/// One handler response snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseSnapshot {
    pub route: String,
    pub status: u16,
    /// `(name, value)` header pairs, names in any case.
    pub headers: Vec<(String, String)>,
    /// True when the route has an authentication scheme a
    /// challenge could name; false when no challenge applies
    /// (the 403 case).
    pub challenge_applies: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthRule {
    /// 401 with no WWW-Authenticate header at all.
    MissingChallenge,
    /// WWW-Authenticate present but not a well-formed challenge
    /// (empty, or the auth-scheme is not a valid token).
    MalformedChallenge,
    /// 401 where no challenge applies: 403 should be used.
    ForbiddenSuggested,
    /// 407 with no Proxy-Authenticate header.
    MissingProxyChallenge,
    /// Proxy-Authenticate present but malformed.
    MalformedProxyChallenge,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthFinding {
    pub rule: AuthRule,
    pub subject: String,
    pub detail: String,
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Whether a challenge header value is a well-formed challenge:
/// a comma-separated list whose first entry starts with a valid
/// auth-scheme token (RFC 9110 §11.6: `challenge = auth-scheme
/// [ 1*SP ( token68 / #auth-param ) ]`).
pub fn challenge_well_formed(value: &str) -> bool {
    let first = value.split(',').next().unwrap_or("").trim();
    let scheme = first.split_whitespace().next().unwrap_or("");
    is_token(scheme)
}

/// Run the lint over response snapshots. Findings follow input
/// order, so output is stable for scheduled diffs.
pub fn lint(responses: &[ResponseSnapshot]) -> Vec<AuthFinding> {
    let mut findings = Vec::new();
    for r in responses {
        match r.status {
            401 => {
                if !r.challenge_applies {
                    findings.push(AuthFinding {
                        rule: AuthRule::ForbiddenSuggested,
                        subject: r.route.clone(),
                        detail: format!(
                            "route {} answers 401 but no authentication challenge \
                             applies; use 403 Forbidden instead (RFC 9110 §11)",
                            r.route
                        ),
                    });
                }
                match header(&r.headers, "WWW-Authenticate") {
                    None => findings.push(AuthFinding {
                        rule: AuthRule::MissingChallenge,
                        subject: r.route.clone(),
                        detail: format!(
                            "route {} answers 401 without a WWW-Authenticate \
                             challenge header (RFC 9110 §11 MUST)",
                            r.route
                        ),
                    }),
                    Some(v) if !challenge_well_formed(v) => findings.push(AuthFinding {
                        rule: AuthRule::MalformedChallenge,
                        subject: r.route.clone(),
                        detail: format!(
                            "route {} sends WWW-Authenticate: {v:?}, which does not \
                             start with a valid auth-scheme token",
                            r.route
                        ),
                    }),
                    _ => {}
                }
            }
            407 => match header(&r.headers, "Proxy-Authenticate") {
                None => findings.push(AuthFinding {
                    rule: AuthRule::MissingProxyChallenge,
                    subject: r.route.clone(),
                    detail: format!(
                        "route {} answers 407 without a Proxy-Authenticate \
                         challenge header (RFC 9110 §11)",
                        r.route
                    ),
                }),
                Some(v) if !challenge_well_formed(v) => findings.push(AuthFinding {
                    rule: AuthRule::MalformedProxyChallenge,
                    subject: r.route.clone(),
                    detail: format!(
                        "route {} sends Proxy-Authenticate: {v:?}, which does not \
                         start with a valid auth-scheme token",
                        r.route
                    ),
                }),
                _ => {}
            },
            _ => {}
        }
    }
    findings
}
