//! TLS record_size_limit bounds lint (#25580).
//!
//! Oracle: the issue's acceptance criteria, restating RFC 8449 —
//! endpoints negotiate the maximum record size with the
//! `record_size_limit` extension instead of the RFC 6066
//! `max_fragment_length` extension, which must be flagged
//! wherever it still appears. A `record_size_limit` value
//! smaller than 64 is invalid: the receiving endpoint aborts
//! with an `illegal_parameter` alert. In TLS 1.3 the inner
//! plaintext carries one extra byte of ContentType, so the
//! largest legal inner plaintext is 2^14 + 1 = 16385 bytes,
//! and record buffers must be sized for exactly that.
//!
//! The lint is pure: it consumes snapshots of TLS extension
//! configuration and emits findings. It performs no I/O.

/// Smallest legal `record_size_limit` value (RFC 8449 §4):
/// below this the peer aborts with `illegal_parameter`.
pub const MIN_RECORD_SIZE_LIMIT: u16 = 64;

/// Largest legal `record_size_limit` value: 2^14 + 1, the
/// TLS 1.3 maximum inner plaintext including the ContentType
/// byte (RFC 8446 §5.2, RFC 8449 §4).
pub const MAX_RECORD_SIZE_LIMIT: u16 = 16385;

/// Maximum TLS 1.3 inner plaintext length in bytes
/// (2^14 record payload + 1 ContentType byte).
pub const MAX_TLS13_INNER_PLAINTEXT: usize = 16385;

/// One TLS extension configuration snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionProfile {
    pub name: String,
    /// RFC 6066 `max_fragment_length` value when configured
    /// (512 / 1024 / 2048 / 4096).
    pub max_fragment_length: Option<u16>,
    /// RFC 8449 `record_size_limit` value when configured.
    pub record_size_limit: Option<u16>,
    /// True when the profile negotiates TLS 1.3.
    pub tls13: bool,
    /// The largest inner plaintext this endpoint is prepared
    /// to receive, when a fixed buffer size is configured.
    pub max_inner_plaintext: Option<usize>,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordSizeRule {
    /// RFC 6066 `max_fragment_length` is configured; use
    /// RFC 8449 `record_size_limit` instead.
    MaxFragmentLengthUsed,
    /// `record_size_limit` below the 64-byte minimum.
    RecordSizeLimitBelowMinimum,
    /// `record_size_limit` above the 16385 maximum.
    RecordSizeLimitExceedsMaximum,
    /// A TLS 1.3 receive buffer larger than the 16385-byte
    /// maximum inner plaintext (missing the ContentType byte
    /// accounting, or unbounded).
    InnerPlaintextExceedsMaximum,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSizeFinding {
    pub rule: RecordSizeRule,
    pub subject: String,
    pub detail: String,
}

/// Run the lint over extension profile snapshots. Findings
/// follow input order, so output is stable for scheduled diffs.
pub fn lint(profiles: &[ExtensionProfile]) -> Vec<RecordSizeFinding> {
    let mut findings = Vec::new();
    for p in profiles {
        if p.max_fragment_length.is_some() {
            findings.push(RecordSizeFinding {
                rule: RecordSizeRule::MaxFragmentLengthUsed,
                subject: p.name.clone(),
                detail: format!(
                    "profile {} configures RFC 6066 max_fragment_length; \
                     negotiate RFC 8449 record_size_limit instead",
                    p.name
                ),
            });
        }
        if let Some(v) = p.record_size_limit {
            if v < MIN_RECORD_SIZE_LIMIT {
                findings.push(RecordSizeFinding {
                    rule: RecordSizeRule::RecordSizeLimitBelowMinimum,
                    subject: p.name.clone(),
                    detail: format!(
                        "profile {} sets record_size_limit = {v}, below the \
                         64-byte minimum; peers abort with illegal_parameter \
                         (RFC 8449 §4)",
                        p.name
                    ),
                });
            }
            if v > MAX_RECORD_SIZE_LIMIT {
                findings.push(RecordSizeFinding {
                    rule: RecordSizeRule::RecordSizeLimitExceedsMaximum,
                    subject: p.name.clone(),
                    detail: format!(
                        "profile {} sets record_size_limit = {v}, above the \
                         16385 maximum (2^14 + 1 ContentType byte)",
                        p.name
                    ),
                });
            }
        }
        if p.tls13 {
            if let Some(n) = p.max_inner_plaintext {
                if n > MAX_TLS13_INNER_PLAINTEXT {
                    findings.push(RecordSizeFinding {
                        rule: RecordSizeRule::InnerPlaintextExceedsMaximum,
                        subject: p.name.clone(),
                        detail: format!(
                            "profile {} accepts inner plaintext up to {n} \
                             bytes; TLS 1.3 inner plaintext is at most \
                             16385 bytes including the 1-byte ContentType",
                            p.name
                        ),
                    });
                }
            }
        }
    }
    findings
}
