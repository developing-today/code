//! HTTP Expect: 100-continue policy audit (#25574).
//!
//! Oracle: the issue's acceptance criteria, restating RFC 9110
//! §10.1.1 and §15.5.18 — a client that sends `Expect:
//! 100-continue` waits for an interim 100 before sending the
//! body, so the wait MUST be bounded (an origin that never sends
//! 100 must not stall the request indefinitely); on a 417
//! (Expectation Failed) the client retries WITHOUT the Expect
//! header field; and a proxy forwards interim 1xx responses
//! rather than swallowing them.
//!
//! The audit is pure: it consumes a snapshot of a client/proxy
//! configuration's observable behaviour and emits findings.

/// Lint bound for the 100-continue wait: waits above this are
/// flagged as excessive even when technically bounded.
pub const MAX_WAIT_MS: u64 = 30_000;

/// One client/proxy configuration snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectConfig {
    pub name: String,
    /// True when the client sends `Expect: 100-continue`.
    pub sends_expect: bool,
    /// How long the client waits for 100 before sending the
    /// body anyway; `None` = waits indefinitely.
    pub wait_timeout_ms: Option<u64>,
    /// True when the client retries after a 417 response.
    pub retries_after_417: bool,
    /// True when that retry omits the `Expect` header field.
    pub retry_drops_expect: bool,
    /// True when interim 1xx responses (e.g. 100, 103) are
    /// forwarded to the downstream client.
    pub forwards_interim_1xx: bool,
}

/// The audit rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectRule {
    /// Sends Expect but waits for 100 with no timeout.
    UnboundedWait,
    /// Wait is bounded but above the lint bound.
    ExcessiveWait,
    /// Retries after 417 while keeping the Expect header.
    RetryKeepsExpect,
    /// Does not retry after 417 at all.
    NoRetryAfter417,
    /// Interim 1xx responses are not forwarded.
    Interim1xxSwallowed,
}

/// One audit finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectFinding {
    pub rule: ExpectRule,
    pub subject: String,
    pub detail: String,
}

/// Audit one configuration snapshot.
pub fn audit(cfg: &ExpectConfig) -> Vec<ExpectFinding> {
    let mut findings = Vec::new();
    if cfg.sends_expect {
        match cfg.wait_timeout_ms {
            None => findings.push(ExpectFinding {
                rule: ExpectRule::UnboundedWait,
                subject: cfg.name.clone(),
                detail: format!(
                    "{} sends Expect: 100-continue but waits for 100 with no \
                     timeout; an origin that omits 100 stalls it indefinitely \
                     (RFC 9110 §10.1.1)",
                    cfg.name
                ),
            }),
            Some(ms) if ms > MAX_WAIT_MS => findings.push(ExpectFinding {
                rule: ExpectRule::ExcessiveWait,
                subject: cfg.name.clone(),
                detail: format!(
                    "{} waits {ms} ms for 100, above the {MAX_WAIT_MS} ms lint bound",
                    cfg.name
                ),
            }),
            _ => {}
        }
        if cfg.retries_after_417 && !cfg.retry_drops_expect {
            findings.push(ExpectFinding {
                rule: ExpectRule::RetryKeepsExpect,
                subject: cfg.name.clone(),
                detail: format!(
                    "{} retries after 417 still sending Expect; the retry must \
                     omit Expect (RFC 9110 §15.5.18)",
                    cfg.name
                ),
            });
        }
        if !cfg.retries_after_417 {
            findings.push(ExpectFinding {
                rule: ExpectRule::NoRetryAfter417,
                subject: cfg.name.clone(),
                detail: format!(
                    "{} never retries after 417, so a server that cannot meet \
                     the expectation fails the request outright",
                    cfg.name
                ),
            });
        }
    }
    if !cfg.forwards_interim_1xx {
        findings.push(ExpectFinding {
            rule: ExpectRule::Interim1xxSwallowed,
            subject: cfg.name.clone(),
            detail: format!(
                "{} does not forward interim 1xx responses; proxies must \
                 forward 1xx to the downstream client (RFC 9110 §10.1.1)",
                cfg.name
            ),
        });
    }
    findings
}

/// Audit a set of configurations, preserving input order.
pub fn audit_all(cfgs: &[ExpectConfig]) -> Vec<ExpectFinding> {
    cfgs.iter().flat_map(audit).collect()
}
