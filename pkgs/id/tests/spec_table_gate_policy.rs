//! Spec-derived test table: `GatePolicy` evaluation (issue #20793).
//!
//! The `GatePolicy` contract in `crates/id-core/src/admission_gate.rs`
//! requires a nonempty signing domain made of graphic ASCII bytes.
//! The domain set restricts valid names. Its empty form admits all
//! valid names, and explicit membership cannot admit an invalid name.
//! Stage 5 checks domain admission before the payload budget and
//! returns `AdmissionRejection::Policy` for either refusal. See also
//! `crates/id-core/src/hash_profile.rs`
//! (`DEFAULT_MAX_CONTENT_BYTES = 64 << 30` is the default budget a
//! deployment may only narrow — "Mechanism, not behaviour — a
//! deployment narrows it, never widens it past the hard budget").
//!
//! Every row's expectation is derivable from that text alone:
//! a nonempty allowlist uses exact membership (no wildcard, prefix or
//! case-folding rule exists in the contract, so none is expected),
//! and the size budget admits `payload_length == max` and refuses
//! `payload_length == max + 1` (the stage-5 comparison is `>`).
//!
//! Coverage statement: this table covers the GatePolicy clauses
//! above — admitted-domain sets, empty-set semantics, exact domain
//! matching, budget defaulting and narrowing, and the stage-5
//! boundary. It does not cover profile-dispatch budgets inside
//! `ProfileDispatch` (a different mechanism with its own tests) or
//! signer/tenant stages (covered by the gate's own suites).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::hash_profile::DEFAULT_MAX_CONTENT_BYTES;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

/// (policy domains, queried domain, expected admission, contract note)
const DOMAIN_ROWS: &[(&[&str], &str, bool, &str)] = &[
    // An empty allowlist still enforces domain syntax.
    (&[], "id/anything", true, "valid wildcard match"),
    (&[], "", false, "empty domain"),
    (&[], "!~", true, "graphic ASCII endpoints"),
    (&[], "id/a b", false, "embedded space"),
    (&[], "id/é", false, "non-ASCII domain"),
    (&[""], "", false, "listed empty domain"),
    (&["id/a\n"], "id/a\n", false, "listed control character"),
    (&[], "id/a", true, "valid wildcard match"),
    // Singleton set: exact membership only.
    (&["id/a"], "id/a", true, "exact member"),
    (
        &["id/a"],
        "id/A",
        false,
        "matching is exact: no case folding",
    ),
    (
        &["id/a"],
        "id/a/b",
        false,
        "matching is exact: no prefix rule",
    ),
    (&["id/a"], "id/", false, "matching is exact: no prefix rule"),
    (
        &["id/a"],
        "",
        false,
        "empty string is not a member of a non-empty set",
    ),
    (&["id/a"], "id/a ", false, "matching is exact: no trimming"),
    // Multi-member set.
    (&["id/a", "id/b"], "id/a", true, "first member"),
    (&["id/a", "id/b"], "id/b", true, "second member"),
    (&["id/a", "id/b"], "id/c", false, "non-member"),
    // Duplicate registrations collapse into the set.
    (
        &["id/a", "id/a"],
        "id/a",
        true,
        "set semantics: duplicates collapse",
    ),
    (
        &["id/a", "id/a"],
        "id/b",
        false,
        "set semantics: duplicates add nothing",
    ),
];

#[test]
fn gate_policy_domain_table() {
    for (domains, query, expected, note) in DOMAIN_ROWS {
        let policy = GatePolicy::admitting(domains.iter().map(ToString::to_string));
        assert_eq!(
            policy.admits_domain(query),
            *expected,
            "domains {domains:?}, query {query:?}: {note}"
        );
    }
    // The default policy is the empty-set policy.
    let default = GatePolicy::default();
    assert!(default.admits_domain("id/anything"));
    assert!(!default.admits_domain(""));
}

#[test]
fn gate_policy_budget_table() {
    // (policy, expected max_payload_bytes, contract note)
    let rows: Vec<(GatePolicy, u64, &str)> = vec![
        (
            GatePolicy::default(),
            DEFAULT_MAX_CONTENT_BYTES,
            "default budget is the profile dispatch's default content budget",
        ),
        (
            GatePolicy::admitting(["id/a".to_string()]),
            DEFAULT_MAX_CONTENT_BYTES,
            "admitting() keeps the default budget",
        ),
        (
            GatePolicy::default().with_max_payload_bytes(0),
            0,
            "with_max_payload_bytes narrows to zero",
        ),
        (
            GatePolicy::default().with_max_payload_bytes(7),
            7,
            "with_max_payload_bytes narrows the budget",
        ),
        (
            GatePolicy::admitting(["id/a".to_string()]).with_max_payload_bytes(16),
            16,
            "narrowing composes with admitting()",
        ),
    ];
    for (policy, expected, note) in rows {
        assert_eq!(policy.max_payload_bytes(), expected, "{note}");
    }
    // The compiled-in default is the documented 64 GiB hard budget.
    assert_eq!(DEFAULT_MAX_CONTENT_BYTES, 64 << 30);
}

fn signed(domain: &str, payload_len: usize) -> Envelope {
    let alice = key(11);
    let payload = vec![7u8; payload_len];
    let body = Body {
        domain: domain.to_string(),
        context: TENANT.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: alice.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &alice).unwrap()
}

/// Stage-5 integration rows: every earlier stage is satisfied, so
/// the outcome is decided by policy alone.
/// (budget, policy domains, envelope domain, payload len, admitted?, note)
const STAGE5_ROWS: &[(&str, u64, &[&str], &str, usize, bool, &str)] = &[
    (
        "at-budget",
        16,
        &["id/a", "id/b"],
        "id/a",
        16,
        true,
        "payload_length == max fits",
    ),
    (
        "over-budget",
        16,
        &["id/a", "id/b"],
        "id/a",
        17,
        false,
        "payload_length == max + 1 refuses",
    ),
    (
        "empty-payload",
        16,
        &["id/a"],
        "id/a",
        0,
        true,
        "zero-length payload fits any budget",
    ),
    (
        "zero-budget-empty",
        0,
        &["id/a"],
        "id/a",
        0,
        true,
        "zero budget admits zero payload",
    ),
    (
        "zero-budget-one",
        0,
        &["id/a"],
        "id/a",
        1,
        false,
        "zero budget refuses one byte",
    ),
    (
        "domain-not-admitted",
        16,
        &["id/a"],
        "id/c",
        1,
        false,
        "domain outside the admitted set",
    ),
    (
        "domain-case",
        16,
        &["id/a"],
        "id/A",
        1,
        false,
        "domain match is exact at the gate too",
    ),
    (
        "empty-set-any-domain",
        16,
        &[],
        "id/unlisted",
        16,
        true,
        "empty admitted set admits every valid domain at the gate too",
    ),
    (
        "both-violations",
        16,
        &["id/a"],
        "id/c",
        17,
        false,
        "domain and budget both violated: still a policy refusal",
    ),
];

#[test]
fn gate_policy_stage5_table() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    let ctx = AdmissionContext::new("alice", TENANT, "admission:write").unwrap();
    for (name, budget, domains, domain, payload_len, admitted, note) in STAGE5_ROWS {
        let policy = GatePolicy::admitting(domains.iter().map(ToString::to_string))
            .with_max_payload_bytes(*budget);
        let gate = AdmissionGate::new(policy, dir.clone(), ScopeBindingAuthorizer);
        let env = signed(domain, *payload_len);
        match gate.admit(&env, &ctx) {
            Ok(receipt) => {
                assert!(
                    admitted,
                    "row {name}: admitted but expected refusal ({note})"
                );
                assert_eq!(receipt.payload_length(), *payload_len as u64, "row {name}");
            }
            Err(err) => {
                assert!(
                    !admitted,
                    "row {name}: refused ({err}) but expected admission ({note})"
                );
                assert_eq!(err.class(), "policy", "row {name}: {note}");
            }
        }
    }
}
