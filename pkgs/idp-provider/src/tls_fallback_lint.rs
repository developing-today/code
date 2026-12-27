//! TLS downgrade / TLS_FALLBACK_SCSV policy lint (issue #25457).
//!
//! Oracles: RFC 8996 deprecates TLS 1.0 and TLS 1.1 — a terminator
//! pool that still enables either is non-compliant outright. RFC
//! 7507's TLS_FALLBACK_SCSV exists so a server can abort a
//! handshake in which a client was downgraded below the server's
//! best version: the protection only works if every pool with a
//! downgrade surface (more than one enabled version, so a lower
//! version is reachable) evaluates the SCSV uniformly. A pool
//! that enables a fallback range but does not enforce the SCSV
//! check silently accepts inappropriate fallback.

/// A TLS protocol version, ordered oldest to newest.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum TlsVersion {
    Tls10,
    Tls11,
    Tls12,
    Tls13,
}

/// One TLS terminator pool, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TlsPool {
    pub name: String,
    /// Protocol versions the pool will negotiate.
    pub enabled_versions: Vec<TlsVersion>,
    /// Whether the pool aborts on TLS_FALLBACK_SCSV when the
    /// signalled version is below the pool's maximum (RFC 7507).
    pub scsv_enforced: bool,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsFallbackRule {
    /// TLS 1.0 or TLS 1.1 is enabled; RFC 8996 forbids both.
    LegacyVersionEnabled,
    /// The pool has a downgrade surface but does not enforce
    /// TLS_FALLBACK_SCSV, so inappropriate fallback is accepted.
    ScsvNotEnforced,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TlsFallbackFinding {
    pub rule: TlsFallbackRule,
    pub detail: String,
}

/// Lint one TLS pool.
#[must_use]
pub fn lint_tls_pool(p: &TlsPool) -> Vec<TlsFallbackFinding> {
    let mut out = Vec::new();
    if let Some(legacy) = p
        .enabled_versions
        .iter()
        .find(|v| **v < TlsVersion::Tls12)
    {
        out.push(TlsFallbackFinding {
            rule: TlsFallbackRule::LegacyVersionEnabled,
            detail: format!(
                "{}: {legacy:?} is enabled; RFC 8996 requires TLS 1.0/1.1 to be disabled",
                p.name
            ),
        });
    }
    let has_downgrade_surface = match (
        p.enabled_versions.iter().min(),
        p.enabled_versions.iter().max(),
    ) {
        (Some(min), Some(max)) => min < max,
        _ => false,
    };
    if has_downgrade_surface && !p.scsv_enforced {
        out.push(TlsFallbackFinding {
            rule: TlsFallbackRule::ScsvNotEnforced,
            detail: format!(
                "{}: multiple TLS versions are enabled but TLS_FALLBACK_SCSV is not enforced; inappropriate fallback (RFC 7507) would be accepted",
                p.name
            ),
        });
    }
    out
}

/// Lint a whole terminator configuration.
#[must_use]
pub fn lint_tls_pools(ps: &[TlsPool]) -> Vec<TlsFallbackFinding> {
    ps.iter().flat_map(lint_tls_pool).collect()
}
