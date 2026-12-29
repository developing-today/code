//! JWE header policy contract (issue #25031).
//! Oracles: RFC 7516 (JWE) — `alg` and `enc` are the
//! security-critical JOSE header parameters of a JWE: `alg`
//! names the key management mode that protects the CEK and
//! `enc` the content-encryption algorithm. RFC 8725 (the JWT
//! best-current-practice) §3.1 removes RSAES-PKCS1-v1_5
//! (`RSA1_5`) from the usable set, and §3.7's lesson generalises:
//! an algorithm a deployment did not explicitly choose must not
//! become usable because a token asked for it. RFC 7516 §4.6
//! defines exactly one `zip` value, `DEF`, and decompression of
//! attacker-controlled input is the classic zip-bomb surface, so
//! this deployment disables `zip` rather than capping it.
//!
//! The policy: `alg` and `enc` are accepted only from the
//! explicit allowlists below; `RSA1_5` is reported as the
//! deprecated value it is, distinctly from an unknown value.
//! The security-critical parameters (`alg`, `enc`, `zip`) must
//! live in the integrity-protected header: the same parameter
//! arriving in a shared or per-recipient *unprotected* header
//! is a finding, because an attacker who can rewrite the
//! unprotected header can rewrite the parameter. Any `zip`
//! parameter at all is a finding — compression is disabled.
//!
//! The module is deliberately transport-free: it evaluates the
//! decoded JOSE header JSON values of a JWE JSON serialization
//! (`protected`, `unprotected`, and each recipient's `header`),
//! so the contract can be tested in the crate's normal test
//! path. Base64url decoding of the compact/JSON wire forms is
//! the caller's job and happens before this evaluator runs.

use serde_json::Value;

/// The key-management algorithms this deployment accepts.
/// Anything else a token names is refused, however well-formed.
pub const ALLOWED_ALGS: [&str; 9] = [
    "RSA-OAEP",
    "RSA-OAEP-256",
    "ECDH-ES",
    "ECDH-ES+A128KW",
    "ECDH-ES+A192KW",
    "ECDH-ES+A256KW",
    "A128KW",
    "A192KW",
    "A256KW",
];

/// The content-encryption algorithms this deployment accepts.
pub const ALLOWED_ENCS: [&str; 6] = [
    "A128CBC-HS256",
    "A192CBC-HS384",
    "A256CBC-HS512",
    "A128GCM",
    "A192GCM",
    "A256GCM",
];

/// Algorithms that were once standard and are now refused on
/// sight: `RSA1_5` is the RSAES-PKCS1-v1_5 key transport
/// RFC 8725 §3.1 prohibits (the Bleichenbacher oracle surface).
pub const DEPRECATED_ALGS: [&str; 1] = ["RSA1_5"];

/// The header parameters whose value decides the cryptography.
/// They are only meaningful inside the integrity-protected
/// header; in an unprotected header they are attacker input.
pub const PROTECTED_PARAMETERS: [&str; 3] = ["alg", "enc", "zip"];

/// One way a JWE's headers fail the policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// No `alg` in the effective header.
    MissingAlg,
    /// `alg` is a defined-but-prohibited value (`RSA1_5`);
    /// carries the value.
    DeprecatedAlg(String),
    /// `alg` names no allowlisted algorithm; carries the
    /// offending value's JSON rendering.
    UnknownAlg(String),
    /// No `enc` in the effective header.
    MissingEnc,
    /// `enc` names no allowlisted algorithm; carries the
    /// offending value's JSON rendering.
    UnknownEnc(String),
    /// A security-critical parameter arrived in an unprotected
    /// header; carries the parameter name.
    UnprotectedSecurityParameter(String),
    /// A `zip` parameter is present; compression is disabled,
    /// whatever value it carries (rendered here).
    ZipCompressionEnabled(String),
}

/// One recipient context's policy findings (`None` recipient
/// for the single-recipient JSON / flattened form).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// Index into the `recipients` array, when the JWE uses
    /// the general JSON serialization.
    pub recipient: Option<usize>,
    /// Every problem found, unprotected-parameter problems
    /// first, then `alg`, `enc`, and `zip`.
    pub problems: Vec<Problem>,
}

/// The string form of a header parameter, or its JSON
/// rendering when it is not a string at all.
fn parameter_string(value: &Value) -> String {
    match value.as_str() {
        Some(s) => s.to_string(),
        None => value.to_string(),
    }
}

/// Check one recipient context: the protected header merged
/// (for lookup only) with the context's unprotected headers.
/// The protected header wins every lookup — an unprotected
/// copy of a parameter is a finding, never an override.
fn lint_context(
    recipient: Option<usize>,
    protected: Option<&Value>,
    unprotected: &[&Value],
) -> Option<Finding> {
    let mut problems = Vec::new();
    for header in unprotected {
        for name in PROTECTED_PARAMETERS {
            if header.get(name).is_some() {
                problems.push(Problem::UnprotectedSecurityParameter(name.to_string()));
            }
        }
    }
    let lookup = |name: &str| -> Option<&Value> {
        protected
            .and_then(|h| h.get(name))
            .or_else(|| unprotected.iter().find_map(|h| h.get(name)))
    };
    match lookup("alg") {
        None => problems.push(Problem::MissingAlg),
        Some(value) => {
            let alg = parameter_string(value);
            if DEPRECATED_ALGS.contains(&alg.as_str()) {
                problems.push(Problem::DeprecatedAlg(alg));
            } else if !ALLOWED_ALGS.contains(&alg.as_str()) {
                problems.push(Problem::UnknownAlg(alg));
            }
        }
    }
    match lookup("enc") {
        None => problems.push(Problem::MissingEnc),
        Some(value) => {
            let enc = parameter_string(value);
            if !ALLOWED_ENCS.contains(&enc.as_str()) {
                problems.push(Problem::UnknownEnc(enc));
            }
        }
    }
    if let Some(value) = lookup("zip") {
        problems.push(Problem::ZipCompressionEnabled(parameter_string(value)));
    }
    if problems.is_empty() {
        None
    } else {
        Some(Finding {
            recipient,
            problems,
        })
    }
}

/// Evaluate a JWE's decoded headers against the policy. The
/// input is the JSON-serialization shape: `protected` (the
/// decoded protected header), optional shared `unprotected`,
/// and either a flattened `header` or a `recipients` array
/// whose entries carry their own `header`. Compliant input
/// yields no findings.
pub fn evaluate(jwe: &Value) -> Vec<Finding> {
    let protected = jwe.get("protected");
    let shared = jwe.get("unprotected");
    match jwe.get("recipients") {
        Some(Value::Array(recipients)) => recipients
            .iter()
            .enumerate()
            .filter_map(|(i, recipient)| {
                let mut unprotected: Vec<&Value> = Vec::new();
                if let Some(h) = shared {
                    unprotected.push(h);
                }
                if let Some(h) = recipient.get("header") {
                    unprotected.push(h);
                }
                lint_context(Some(i), protected, &unprotected)
            })
            .collect(),
        _ => {
            let mut unprotected: Vec<&Value> = Vec::new();
            if let Some(h) = shared {
                unprotected.push(h);
            }
            if let Some(h) = jwe.get("header") {
                unprotected.push(h);
            }
            lint_context(None, protected, &unprotected)
                .into_iter()
                .collect()
        }
    }
}
