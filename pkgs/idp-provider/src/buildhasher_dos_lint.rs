//! Custom BuildHasher HashDoS audit lint (#25583).
//!
//! Oracle: the issue's acceptance criteria — hash maps
//! keyed by attacker-controlled input must not use
//! unkeyed / deterministic hashers (FxHash, FnvHash,
//! `BuildHasherDefault` over a non-keyed algorithm):
//! an attacker who can predict bucket placement can
//! force O(n^2) collision behaviour (HashDoS). Separately,
//! `std::collections::hash_map::DefaultHasher` output is
//! explicitly not stable across runs or releases, so
//! persisting it or asserting on it is a latent bug.
//!
//! The lint is pure: it consumes snapshots of hash-map
//! uses and emits findings. It performs no I/O.

/// One hash-map use snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashUseSnapshot {
    pub path: String,
    /// Hasher type name, e.g. `"FxHasher"`,
    /// `"RandomState"`, `"DefaultHasher"`.
    pub hasher: String,
    /// True when keys come from the network, HTTP
    /// handlers, or other attacker-controlled input.
    pub untrusted_input_keys: bool,
    /// True when hash outputs are written to durable
    /// storage.
    pub persists_hasher_output: bool,
    /// True when tests or logic assert on concrete
    /// hash output values.
    pub asserts_on_hasher_output: bool,
}

/// Whether a hasher name denotes an unkeyed,
/// deterministic hasher (predictable bucket placement).
pub fn is_unkeyed_deterministic(hasher: &str) -> bool {
    let h = hasher.trim();
    h.contains("FxHash")
        || h.contains("FnvHash")
        || h.contains("BuildHasherDefault")
        || h == "NoHashHasher"
}

/// Whether a hasher name denotes the std
/// `DefaultHasher`, whose output is not stable
/// across runs.
pub fn is_default_hasher(hasher: &str) -> bool {
    hasher.trim().contains("DefaultHasher") && !hasher.contains("BuildHasherDefault")
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashDosRule {
    /// An unkeyed deterministic hasher on
    /// attacker-controlled keys.
    UnkeyedHasherOnUntrustedInput,
    /// `DefaultHasher` output persisted or asserted on.
    DefaultHasherOutputDependedOn,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashDosFinding {
    pub rule: HashDosRule,
    pub subject: String,
    pub detail: String,
}

/// Run the lint over hash-use snapshots. Findings
/// follow input order, so output is stable for
/// scheduled diffs.
pub fn lint(uses: &[HashUseSnapshot]) -> Vec<HashDosFinding> {
    let mut findings = Vec::new();
    for u in uses {
        if u.untrusted_input_keys && is_unkeyed_deterministic(&u.hasher) {
            findings.push(HashDosFinding {
                rule: HashDosRule::UnkeyedHasherOnUntrustedInput,
                subject: u.path.clone(),
                detail: format!(
                    "{} keys a hash map with unkeyed deterministic hasher {} \
                     over attacker-controlled input: predictable bucket \
                     placement lets an attacker force O(n^2) collisions \
                     (HashDoS); use a keyed hasher (e.g. RandomState / SipHash)",
                    u.path, u.hasher
                ),
            });
        }
        if is_default_hasher(&u.hasher) && (u.persists_hasher_output || u.asserts_on_hasher_output)
        {
            findings.push(HashDosFinding {
                rule: HashDosRule::DefaultHasherOutputDependedOn,
                subject: u.path.clone(),
                detail: format!(
                    "{} depends on DefaultHasher output (persisted: {}, \
                     asserted: {}): std DefaultHasher output is not stable \
                     across runs or releases and must not be stored or \
                     asserted on",
                    u.path, u.persists_hasher_output, u.asserts_on_hasher_output
                ),
            });
        }
    }
    findings
}
