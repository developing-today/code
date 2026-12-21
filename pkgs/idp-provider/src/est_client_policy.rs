//! RFC 7030 EST client security policy (#25269).
//!
//! Oracle: RFC 7030 (Enrollment over Secure Transport). An EST
//! client conforms when it
//! - terminates on HTTP 3xx responses instead of following
//!   redirects (§3.2.1: "Clients MUST NOT follow redirects
//!   automatically" for EST endpoints — a redirect is surfaced as
//!   an error, never silently chased to a different origin);
//! - pins an explicit Trust Anchor (§3.1 / §4.1.3): the EST CA's
//!   trust anchor is configured explicitly and the default OS
//!   root store is NOT trusted for EST server authentication;
//! - enforces the `id-kp-cmcRA` extended key usage (§4.1.3 /
//!   RFC 6403) when a Registration Authority certificate is
//!   presented: a certificate claiming the RA role must carry
//!   the cmcRA EKU (OID 1.3.6.1.5.5.7.3.28), and a certificate
//!   without it must not be accepted as an RA.
//!
//! The policy check is pure: it consumes the client's declared
//! configuration and, for the EKU rule, a presented certificate's
//! EKU OID list.

/// OID of `id-kp-cmcRA` (RFC 6403 §2).
pub const ID_KP_CMC_RA_OID: &str = "1.3.6.1.5.5.7.3.28";
/// OID of `id-kp-serverAuth`, for contrast in tests and audits.
pub const ID_KP_SERVER_AUTH_OID: &str = "1.3.6.1.5.5.7.3.1";

/// How the client treats an HTTP 3xx from an EST endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectPolicy {
    /// Surface the 3xx as an error and stop (§3.2.1 conforming).
    Terminate,
    /// Follow up to N redirects (non-conforming for EST).
    Follow(u32),
}

/// The EST client's declared security configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstClientConfig {
    pub redirect_policy: RedirectPolicy,
    /// SHA-256 fingerprint (hex) of the explicitly pinned EST CA
    /// trust anchor; `None` when no anchor is pinned.
    pub pinned_trust_anchor: Option<String>,
    /// True when the default OS root store is also trusted for
    /// EST server authentication.
    pub trusts_default_os_roots: bool,
    /// True when the client checks the cmcRA EKU on RA certs.
    pub enforces_cmc_ra_eku: bool,
}

/// Policy rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstRule {
    /// Redirects are followed automatically.
    RedirectFollowed,
    /// No explicit trust anchor is pinned.
    TrustAnchorNotPinned,
    /// The default OS root store is trusted alongside (or
    /// instead of) the pinned anchor.
    DefaultRootsTrusted,
    /// The cmcRA EKU is not enforced for RA certificates.
    CmcRaEkuNotEnforced,
    /// A presented RA certificate lacks the cmcRA EKU.
    CmcRaEkuMissing,
}

/// One policy finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstFinding {
    pub rule: EstRule,
    pub detail: String,
}

/// Audit a client configuration against RFC 7030.
pub fn audit_config(config: &EstClientConfig) -> Vec<EstFinding> {
    let mut findings = Vec::new();
    if let RedirectPolicy::Follow(n) = config.redirect_policy {
        findings.push(EstFinding {
            rule: EstRule::RedirectFollowed,
            detail: format!(
                "client follows up to {n} redirects; RFC 7030 §3.2.1 requires \
                 termination on 3xx responses from EST endpoints"
            ),
        });
    }
    match &config.pinned_trust_anchor {
        None => findings.push(EstFinding {
            rule: EstRule::TrustAnchorNotPinned,
            detail: "no explicit EST CA trust anchor is pinned; RFC 7030 \
                     requires the trust anchor to be configured explicitly"
                .to_string(),
        }),
        Some(fp) if !is_sha256_hex(fp) => findings.push(EstFinding {
            rule: EstRule::TrustAnchorNotPinned,
            detail: format!(
                "pinned trust anchor {fp:?} is not a SHA-256 hex fingerprint \
                 (64 hex characters); the pin cannot be matched reliably"
            ),
        }),
        Some(_) => {}
    }
    if config.trusts_default_os_roots {
        findings.push(EstFinding {
            rule: EstRule::DefaultRootsTrusted,
            detail: "default OS roots are trusted for EST server authentication; \
                     the pinned trust anchor must be the only root"
                .to_string(),
        });
    }
    if !config.enforces_cmc_ra_eku {
        findings.push(EstFinding {
            rule: EstRule::CmcRaEkuNotEnforced,
            detail: "client does not enforce the id-kp-cmcRA EKU \
                     (1.3.6.1.5.5.7.3.28) on Registration Authority certificates"
                .to_string(),
        });
    }
    findings
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Decide whether a response status terminates EST processing:
/// every 3xx terminates (§3.2.1), as does any non-2xx; only 2xx
/// proceeds.
pub fn response_terminates(status: u16) -> bool {
    !(200..300).contains(&status)
}

/// Check a presented Registration Authority certificate's EKU OID
/// list. Returns a finding when the cmcRA EKU is absent.
pub fn check_ra_certificate(eku_oids: &[&str]) -> Option<EstFinding> {
    if eku_oids.iter().any(|oid| *oid == ID_KP_CMC_RA_OID) {
        None
    } else {
        Some(EstFinding {
            rule: EstRule::CmcRaEkuMissing,
            detail: format!(
                "Registration Authority certificate carries EKUs {eku_oids:?} \
                 without id-kp-cmcRA (1.3.6.1.5.5.7.3.28); it must not be \
                 accepted in the RA role"
            ),
        })
    }
}
