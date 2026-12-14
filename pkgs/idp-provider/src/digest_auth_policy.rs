//! HTTP Digest Authentication policy audit (#25324).
//!
//! Oracle: RFC 7616. An adapter conforms when it
//! - prefers SHA-256 (§3.4.3 algorithm values `SHA-256`) and
//!   SHA-512-256 over legacy MD5, and never silently accepts MD5
//!   when a stronger algorithm was offered;
//! - enforces `qop=auth` strictly (§3.4.3: when the challenge
//!   offers qop, the response must use one of the offered values;
//!   this policy requires `auth`, rejecting `auth-int`-only or
//!   qop-less challenges for protected resources);
//! - supports `userhash=true` (§3.4.4): the username is sent as
//!   `username*` carrying the hash of the username, and a server
//!   challenge advertising `userhash=true` must not be answered
//!   with a cleartext username.
//!
//! The audit consumes a parsed `WWW-Authenticate: Digest ...`
//! challenge plus the adapter's declared capabilities and emits
//! findings; it performs no I/O and computes no hashes.

/// Digest algorithms, strongest first in preference order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Algorithm {
    Md5,
    Sha256,
    Sha512_256,
}

impl Algorithm {
    /// Parse an RFC 7616 §3.4.3 algorithm token (the `-sess`
    /// variants map to their base algorithm for preference).
    pub fn parse(token: &str) -> Option<Self> {
        let base = token.trim().trim_end_matches("-sess");
        match base.to_ascii_uppercase().as_str() {
            "MD5" => Some(Self::Md5),
            "SHA-256" => Some(Self::Sha256),
            "SHA-512-256" => Some(Self::Sha512_256),
            _ => None,
        }
    }

    pub fn is_legacy(self) -> bool {
        matches!(self, Self::Md5)
    }
}

/// A parsed Digest challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    pub realm: String,
    pub nonce: String,
    /// Algorithms the server offered (a challenge carries one
    /// `algorithm` value; adapters that probe several challenges
    /// accumulate the offered set here).
    pub algorithms: Vec<Algorithm>,
    /// qop values offered, if the `qop` directive was present.
    pub qop_options: Option<Vec<String>>,
    /// The challenge's `userhash` directive (§3.4.4).
    pub userhash_offered: bool,
}

/// What the adapter under audit declares it can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterCaps {
    /// Accepts MD5-only challenges without surfacing a warning.
    pub accepts_md5_silently: bool,
    /// Sends a response when the challenge offers no usable qop.
    pub allows_qop_less: bool,
    /// Can answer `userhash=true` with a hashed username.
    pub supports_userhash: bool,
    /// Sends the cleartext username even when userhash was offered.
    pub sends_cleartext_username_despite_userhash: bool,
}

/// Policy rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestRule {
    /// A stronger algorithm was offered but MD5 was selected.
    StrongerAlgorithmIgnored,
    /// MD5 is the only offered algorithm and the adapter accepts
    /// it silently.
    LegacyMd5AcceptedSilently,
    /// No qop offered, or `auth` not among the offered qop values,
    /// while the adapter proceeds anyway.
    QopAuthNotEnforced,
    /// The challenge offers `userhash=true` but the adapter cannot
    /// honour it.
    UserhashUnsupported,
    /// The adapter leaks the cleartext username despite userhash.
    UserhashBypassed,
}

/// One audit finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestFinding {
    pub rule: DigestRule,
    pub detail: String,
}

/// The algorithm an adapter should select: the strongest offered.
pub fn preferred_algorithm(challenge: &Challenge) -> Option<Algorithm> {
    challenge.algorithms.iter().copied().max()
}

/// Audit one challenge against the adapter's capabilities.
pub fn audit(challenge: &Challenge, caps: &AdapterCaps, selected: Algorithm) -> Vec<DigestFinding> {
    let mut findings = Vec::new();
    if let Some(best) = preferred_algorithm(challenge) {
        if selected < best {
            findings.push(DigestFinding {
                rule: DigestRule::StrongerAlgorithmIgnored,
                detail: format!(
                    "challenge offered {best:?} but the adapter selected {selected:?}; \
                     RFC 7616 adapters must prefer SHA-256 / SHA-512-256 over legacy MD5"
                ),
            });
        }
    }
    if challenge.algorithms.iter().all(|a| a.is_legacy()) && caps.accepts_md5_silently {
        findings.push(DigestFinding {
            rule: DigestRule::LegacyMd5AcceptedSilently,
            detail: "MD5-only challenge accepted without surfacing the legacy \
                     algorithm to the caller"
                .to_string(),
        });
    }
    let qop_ok = challenge
        .qop_options
        .as_ref()
        .map(|opts| opts.iter().any(|o| o.trim().eq_ignore_ascii_case("auth")))
        .unwrap_or(false);
    if !qop_ok && caps.allows_qop_less {
        findings.push(DigestFinding {
            rule: DigestRule::QopAuthNotEnforced,
            detail: "challenge does not offer qop=auth and the adapter proceeds; \
                     strict qop=auth enforcement is required"
                .to_string(),
        });
    }
    if challenge.userhash_offered && !caps.supports_userhash {
        findings.push(DigestFinding {
            rule: DigestRule::UserhashUnsupported,
            detail: "challenge advertises userhash=true but the adapter cannot \
                     send a hashed username (RFC 7616 §3.4.4)"
                .to_string(),
        });
    }
    if challenge.userhash_offered && caps.sends_cleartext_username_despite_userhash {
        findings.push(DigestFinding {
            rule: DigestRule::UserhashBypassed,
            detail: "adapter sends the cleartext username even though the \
                     challenge offered userhash=true"
                .to_string(),
        });
    }
    findings
}

/// Parse a `WWW-Authenticate: Digest ...` header value into a
/// [`Challenge`]. Returns `None` when the value is not a Digest
/// challenge or lacks the mandatory realm/nonce (§3.4).
pub fn parse_challenge(header: &str) -> Option<Challenge> {
    let rest = header.trim().strip_prefix("Digest ")?;
    let mut realm = None;
    let mut nonce = None;
    let mut algorithms = Vec::new();
    let mut qop_options = None;
    let mut userhash_offered = false;
    for part in split_auth_params(rest) {
        let (key, value) = part.split_once('=')?;
        let value = value.trim().trim_matches('"');
        match key.trim().to_ascii_lowercase().as_str() {
            "realm" => realm = Some(value.to_string()),
            "nonce" => nonce = Some(value.to_string()),
            "algorithm" => algorithms.push(Algorithm::parse(value)?),
            "qop" => {
                qop_options = Some(value.split(',').map(|s| s.trim().to_string()).collect())
            }
            "userhash" => userhash_offered = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    Some(Challenge {
        realm: realm?,
        nonce: nonce?,
        algorithms,
        qop_options,
        userhash_offered,
    })
}

/// Split an auth-param list on commas that are outside quotes.
fn split_auth_params(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in s.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            ',' if !quoted => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    parts
}
