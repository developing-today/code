//! RFC 7797 `b64` verifier policy contract (issue #25049).
//! Oracles: RFC 7797 §3 — the `b64` header parameter selects
//! unencoded (possibly detached) payload processing, and a
//! verifier that honours it takes on three obligations:
//! the parameter's value MUST be a boolean; `"b64"` MUST be
//! listed in the `crit` header parameter (so a verifier that
//! does not understand the extension refuses the token instead
//! of silently applying default encoding rules); and `crit`
//! MUST NOT list `"b64"` when the parameter itself is absent.
//! RFC 7515 §4.3 adds the standing `crit` rule: every listed
//! extension must be understood and processed, so an extension
//! this verifier does not know is a refusal, not a warning.
//!
//! The policy: evaluate one JWS JOSE header (already decoded
//! to a JSON value by the caller) against those obligations
//! and, when the endpoint profile fixes a `b64` mode, against
//! the profile. RFC 7797's default is encoded payload
//! processing — an absent `b64` means `true` — so a profile
//! that fixes detached/unencoded processing (`false`) is
//! violated by every header that does not say `b64: false`
//! explicitly, and a profile that fixes encoded processing is
//! violated by `b64: false`. Fixing the mode per endpoint is
//! what stops one endpoint's tokens being replayed against
//! another endpoint with different payload rules.
//!
//! The module is deliberately transport-free: it evaluates
//! decoded header JSON values, so the contract can be tested
//! in the crate's normal test path.

use serde_json::Value;

/// The `crit` extensions this verifier understands and
/// processes. Anything else listed in `crit` is a refusal
/// (RFC 7515 §4.3); `b64` is the one extension this module
/// exists to honour.
pub const KNOWN_CRIT_EXTENSIONS: [&str; 1] = ["b64"];

/// One way a JWS header fails the `b64` verifier policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// `b64` is used but `"b64"` is not listed in `crit`:
    /// the critical-extension binding RFC 7797 §3 requires
    /// before any signature check is missing.
    B64NotInCrit,
    /// `crit` lists `"b64"` but the header carries no `b64`
    /// parameter: RFC 7797 §3 prohibits listing an extension
    /// that is not present.
    B64InCritButParameterAbsent,
    /// The `b64` value is not a boolean; carries the
    /// offending value's JSON rendering.
    B64NotBoolean(String),
    /// `crit` is present but is not an array of strings.
    CritNotAnArray,
    /// `crit` lists an extension this verifier does not
    /// understand; carries the listed name (or the JSON
    /// rendering of a non-string entry).
    UnknownCritExtension(String),
    /// The header's effective `b64` mode differs from the
    /// mode the endpoint profile fixes.
    ProfileB64Mismatch {
        /// The mode the profile fixes.
        expected: bool,
        /// The header's effective mode (absent `b64` is the
        /// RFC 7797 default, `true`).
        actual: bool,
    },
}

/// Evaluate one decoded JOSE header against the RFC 7797
/// verifier policy. `profile_b64` is the endpoint profile's
/// fixed mode: `Some(false)` for a detached/unencoded
/// endpoint, `Some(true)` for an encoded-payload endpoint,
/// `None` when the profile leaves the mode to the token.
/// Compliant input yields no problems.
pub fn evaluate(header: &Value, profile_b64: Option<bool>) -> Vec<Problem> {
    let mut problems = Vec::new();
    let crit_entries: Option<Vec<String>> = match header.get("crit") {
        None => None,
        Some(Value::Array(entries)) => {
            let mut names = Vec::new();
            let mut well_formed = true;
            for entry in entries {
                match entry.as_str() {
                    Some(name) => names.push(name.to_string()),
                    None => {
                        well_formed = false;
                        problems.push(Problem::UnknownCritExtension(entry.to_string()));
                    }
                }
            }
            if well_formed {
                Some(names)
            } else {
                None
            }
        }
        Some(_) => {
            problems.push(Problem::CritNotAnArray);
            None
        }
    };
    if let Some(names) = &crit_entries {
        for name in names {
            if !KNOWN_CRIT_EXTENSIONS.contains(&name.as_str()) {
                problems.push(Problem::UnknownCritExtension(name.clone()));
            }
        }
    }
    let crit_lists_b64 = crit_entries
        .as_ref()
        .is_some_and(|names| names.iter().any(|n| n == "b64"));
    let b64 = header.get("b64");
    let b64_bool: Option<bool> = match b64 {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(other) => {
            problems.push(Problem::B64NotBoolean(other.to_string()));
            None
        }
    };
    match b64 {
        Some(_) => {
            if !crit_lists_b64 {
                problems.push(Problem::B64NotInCrit);
            }
        }
        None => {
            if crit_lists_b64 {
                problems.push(Problem::B64InCritButParameterAbsent);
            }
        }
    }
    if let Some(expected) = profile_b64 {
        // A non-boolean `b64` is already refused above; the
        // profile check compares effective modes only when
        // the header's mode is well-defined.
        if b64.is_none() || b64_bool.is_some() {
            let actual = b64_bool.unwrap_or(true);
            if actual != expected {
                problems.push(Problem::ProfileB64Mismatch { expected, actual });
            }
        }
    }
    problems
}
