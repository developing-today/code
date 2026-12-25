//! TLS legacy renegotiation lint (#25592).
//!
//! Oracle: the issue's acceptance criteria, restating RFC 5746 —
//! TLS 1.2 servers/proxies must reject unsafe legacy
//! renegotiation: the OpenSSL option
//! `SSL_OP_ALLOW_UNSAFE_LEGACY_RENEGOTIATION` (and its
//! equivalents in other stacks) must never be set, the
//! `renegotiation_info` extension must be enforced (peers that
//! do not send it, or that send an incorrect `renegotiated_connection`,
//! are refused), and profiles should be TLS 1.3-only where
//! possible (TLS 1.3 removed renegotiation entirely).
//!
//! The lint is pure: it consumes snapshots of TLS server/proxy
//! configuration profiles and emits findings. It performs no I/O.

/// A TLS protocol version, ordered oldest to newest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TlsVersion {
    Tls10,
    Tls11,
    Tls12,
    Tls13,
}

/// One TLS server/proxy configuration profile snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsProfile {
    pub name: String,
    pub min_version: TlsVersion,
    pub max_version: TlsVersion,
    /// Option / flag names as written in the stack's config
    /// (e.g. OpenSSL `SSL_OP_*` names), in any case.
    pub options: Vec<String>,
    /// True when RFC 5746 `renegotiation_info` is enforced:
    /// connections without a correct extension are refused.
    pub renegotiation_info_enforced: bool,
}

/// Option spellings that enable unsafe legacy renegotiation,
/// across stacks: OpenSSL, its config-file form, and common
/// proxy / binding equivalents.
pub const UNSAFE_LEGACY_RENEGOTIATION_OPTIONS: &[&str] = &[
    "SSL_OP_ALLOW_UNSAFE_LEGACY_RENEGOTIATION",
    "UnsafeLegacyRenegotiation",
    "AllowUnsafeLegacyRenegotiation",
    "allow_unsafe_legacy_renegotiation",
    "unsafe_legacy_renegotiation",
    "SSL_OP_LEGACY_SERVER_CONNECT",
];

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenegotiationRule {
    /// An option allowing unsafe legacy renegotiation is set.
    UnsafeLegacyRenegotiationAllowed,
    /// The profile negotiates TLS 1.2 (or below) without
    /// enforcing RFC 5746 `renegotiation_info`.
    RenegotiationInfoNotEnforced,
    /// The profile still permits pre-1.3 versions; TLS 1.3-only
    /// is recommended (advisory).
    Tls13OnlyRecommended,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenegotiationFinding {
    pub rule: RenegotiationRule,
    pub subject: String,
    pub detail: String,
}

fn allows_pre_tls13(p: &TlsProfile) -> bool {
    p.min_version < TlsVersion::Tls13 && p.max_version >= TlsVersion::Tls12
        || p.max_version < TlsVersion::Tls13
}

/// Run the lint over TLS profile snapshots. Findings follow
/// input order, so output is stable for scheduled diffs.
pub fn lint(profiles: &[TlsProfile]) -> Vec<RenegotiationFinding> {
    let mut findings = Vec::new();
    for p in profiles {
        for opt in &p.options {
            if UNSAFE_LEGACY_RENEGOTIATION_OPTIONS
                .iter()
                .any(|bad| opt.eq_ignore_ascii_case(bad))
            {
                findings.push(RenegotiationFinding {
                    rule: RenegotiationRule::UnsafeLegacyRenegotiationAllowed,
                    subject: p.name.clone(),
                    detail: format!(
                        "profile {} sets {opt}, allowing unsafe legacy \
                         renegotiation; RFC 5746 secure renegotiation must \
                         be the only renegotiation path",
                        p.name
                    ),
                });
            }
        }
        let negotiates_tls12 =
            p.min_version <= TlsVersion::Tls12 && p.max_version >= TlsVersion::Tls12;
        if negotiates_tls12 && !p.renegotiation_info_enforced {
            findings.push(RenegotiationFinding {
                rule: RenegotiationRule::RenegotiationInfoNotEnforced,
                subject: p.name.clone(),
                detail: format!(
                    "profile {} negotiates TLS 1.2 without enforcing the \
                     RFC 5746 renegotiation_info extension",
                    p.name
                ),
            });
        }
        if allows_pre_tls13(p) {
            findings.push(RenegotiationFinding {
                rule: RenegotiationRule::Tls13OnlyRecommended,
                subject: p.name.clone(),
                detail: format!(
                    "profile {} permits pre-TLS 1.3 versions; prefer a \
                     TLS 1.3-only profile, which removes renegotiation \
                     entirely",
                    p.name
                ),
            });
        }
    }
    findings
}
