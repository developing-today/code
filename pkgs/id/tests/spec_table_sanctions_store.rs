//! Spec-derived test table: Sanctions List Version Store (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/sanctions_store.rs` (#8201).
//!
//! - `canonical_list_bytes` serializes a `ListVersion` with an empty
//!   `signature` field so signing and verification cover identical bytes.
//! - `ListVersionStore::stage` rejects duplicate `(id, version)` pairs and
//!   non-monotone versions without mutating stored state.
//! - `ListVersionStore::validate` checks schema invariants (non-empty, unique
//!   entry keys), decodes the 64-byte hex Ed25519 signature, verifies strictly
//!   against the supplier key, and records `entry_count_delta` against the
//!   highest lower stored version. Any refusal leaves the version `Staged`.
//! - `ListVersionStore::activate` accepts only `Validated` versions, marks the
//!   version `Activated`, and closes any previously `Activated` version as
//!   `Superseded` with `effective_to = Some(new.effective_from)`.
//! - `ListVersionStore::evaluate_active` evaluates against the version in force
//!   at `now` and returns `NoActiveVersion` when none applies.
//! - `ListVersionStore::save` / `load` persist and restore full lifecycle state
//!   losslessly.
//!
//! Coverage statement: covers `canonical_list_bytes`, `sign_list`,
//! `ListVersionStore::{stage, validate, activate, active_version, version,
//! state_of, evaluate_active, save, load}`, and `ListStoreError` variants.
//! Does not cover external supplier transport or multi-process file locking.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry,
};
use id_core::sanctions_store::{
    ListStoreError, ListVersionState, ListVersionStore, canonical_list_bytes, sign_list,
};

fn supplier_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn country_entry(code: &str) -> SanctionsEntry {
    SanctionsEntry::Country {
        code: code.to_owned(),
    }
}

fn build_signed_list(
    key: &SigningKey,
    id: &str,
    version: u64,
    effective_from: u64,
    entries: Vec<SanctionsEntry>,
) -> ListVersion {
    let mut list = ListVersion {
        id: id.to_owned(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "spec-table test list".to_owned(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: String::new(),
    };
    list.signature = sign_list(key, &list);
    list
}

fn make_boundary(list_id: &str) -> SanctionsBoundary {
    SanctionsBoundary::new(
        list_id.to_owned(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact operator review desk".to_owned(),
    )
    .unwrap()
}

#[test]
fn canonical_list_bytes_ignores_signature_and_sign_list_is_deterministic() {
    let key = supplier_key(7);
    let list_a = build_signed_list(&key, "ofac-local", 1, 1_000, vec![country_entry("CU")]);
    let mut list_b = list_a.clone();
    list_b.signature = "deadbeef".to_owned();

    assert_eq!(canonical_list_bytes(&list_a), canonical_list_bytes(&list_b));
    assert_eq!(list_a.signature.len(), 128);
    assert_eq!(sign_list(&key, &list_a), list_a.signature);
    assert_eq!(sign_list(&key, &list_b), list_a.signature);
}

#[test]
fn stage_enforces_duplicate_and_monotone_version_rules() {
    let key = supplier_key(11);
    let mut store = ListVersionStore::new();

    let v2 = build_signed_list(&key, "list-a", 2, 200, vec![country_entry("CU")]);
    store.stage(v2.clone()).unwrap();
    assert_eq!(store.state_of("list-a", 2), Some(ListVersionState::Staged));
    assert_eq!(store.state_of("list-a", 99), None);
    assert_eq!(store.state_of("missing", 2), None);

    assert_eq!(
        store.stage(v2),
        Err(ListStoreError::DuplicateVersion {
            id: "list-a".to_owned(),
            version: 2,
        })
    );

    let v1 = build_signed_list(&key, "list-a", 1, 100, vec![country_entry("IR")]);
    assert_eq!(
        store.stage(v1),
        Err(ListStoreError::NonMonotoneVersion {
            id: "list-a".to_owned(),
            version: 1,
            highest: 2,
        })
    );

    let v3 = build_signed_list(&key, "list-a", 3, 300, vec![country_entry("KP")]);
    store.stage(v3).unwrap();
    assert_eq!(store.state_of("list-a", 3), Some(ListVersionState::Staged));
}

#[test]
fn validate_checks_schema_signature_and_records_entry_delta() {
    let good_key = supplier_key(13);
    let wrong_key = supplier_key(14);
    let mut store = ListVersionStore::new();

    // Unknown list and unknown version refusals.
    assert_eq!(
        store.validate("absent", 1, &good_key.verifying_key()),
        Err(ListStoreError::UnknownList {
            id: "absent".to_owned(),
        })
    );

    // Schema refusal: empty entry key leaves version staged.
    let empty_key_list =
        build_signed_list(&good_key, "schema-test", 1, 100, vec![country_entry("")]);
    store.stage(empty_key_list).unwrap();
    assert!(matches!(
        store.validate("schema-test", 1, &good_key.verifying_key()),
        Err(ListStoreError::Schema { version: 1, .. })
    ));
    assert_eq!(
        store.state_of("schema-test", 1),
        Some(ListVersionState::Staged)
    );

    // Schema refusal: duplicate entry key leaves version staged.
    let dup_key_list = build_signed_list(
        &good_key,
        "schema-test",
        2,
        200,
        vec![country_entry("CU"), country_entry("CU")],
    );
    store.stage(dup_key_list).unwrap();
    assert!(matches!(
        store.validate("schema-test", 2, &good_key.verifying_key()),
        Err(ListStoreError::Schema { version: 2, .. })
    ));

    // Malformed signature refusal.
    let mut malformed = build_signed_list(&good_key, "sig-test", 1, 100, vec![country_entry("CU")]);
    malformed.signature = "not-valid-hex".to_owned();
    store.stage(malformed).unwrap();
    assert_eq!(
        store.validate("sig-test", 1, &good_key.verifying_key()),
        Err(ListStoreError::MalformedSignature {
            id: "sig-test".to_owned(),
            version: 1,
        })
    );
    assert_eq!(
        store.validate("sig-test", 99, &good_key.verifying_key()),
        Err(ListStoreError::UnknownVersion {
            id: "sig-test".to_owned(),
            version: 99,
        })
    );

    // Bad signature against wrong key leaves version staged, then good key succeeds.
    let v1 = build_signed_list(
        &good_key,
        "delta-list",
        1,
        100,
        vec![country_entry("CU"), country_entry("IR")],
    );
    store.stage(v1).unwrap();
    assert_eq!(
        store.validate("delta-list", 1, &wrong_key.verifying_key()),
        Err(ListStoreError::BadSignature {
            id: "delta-list".to_owned(),
            version: 1,
        })
    );
    assert_eq!(
        store.state_of("delta-list", 1),
        Some(ListVersionState::Staged)
    );

    let rec1 = store
        .validate("delta-list", 1, &good_key.verifying_key())
        .unwrap();
    assert_eq!(rec1.previous_version, None);
    assert_eq!(rec1.entry_count_delta, 2);
    assert_eq!(
        store.state_of("delta-list", 1),
        Some(ListVersionState::Validated)
    );

    // Re-validating an already validated version fails with WrongState.
    assert_eq!(
        store.validate("delta-list", 1, &good_key.verifying_key()),
        Err(ListStoreError::WrongState {
            id: "delta-list".to_owned(),
            version: 1,
            expected: ListVersionState::Staged,
            actual: ListVersionState::Validated,
        })
    );

    // Second version with 1 entry records delta -1 against previous_version = Some(1).
    let v2 = build_signed_list(&good_key, "delta-list", 2, 200, vec![country_entry("CU")]);
    store.stage(v2).unwrap();
    let rec2 = store
        .validate("delta-list", 2, &good_key.verifying_key())
        .unwrap();
    assert_eq!(rec2.previous_version, Some(1));
    assert_eq!(rec2.entry_count_delta, -1);
}

#[test]
fn activate_transitions_and_supersedes_prior_version() {
    let key = supplier_key(21);
    let mut store = ListVersionStore::new();

    let v1 = build_signed_list(&key, "op-list", 1, 100, vec![country_entry("CU")]);
    store.stage(v1).unwrap();

    // Cannot activate while Staged.
    assert_eq!(
        store.activate("op-list", 1, 105),
        Err(ListStoreError::WrongState {
            id: "op-list".to_owned(),
            version: 1,
            expected: ListVersionState::Validated,
            actual: ListVersionState::Staged,
        })
    );

    store.validate("op-list", 1, &key.verifying_key()).unwrap();
    assert!(store.active_version("op-list", 150).is_none());

    store.activate("op-list", 1, 105).unwrap();
    assert_eq!(
        store.state_of("op-list", 1),
        Some(ListVersionState::Activated)
    );
    assert!(store.active_version("op-list", 99).is_none());
    assert_eq!(
        store.active_version("op-list", 100).map(|v| v.version),
        Some(1)
    );

    // Stage, validate, and activate v2 starting at effective_from = 500.
    let v2 = build_signed_list(&key, "op-list", 2, 500, vec![country_entry("KP")]);
    store.stage(v2).unwrap();
    store.validate("op-list", 2, &key.verifying_key()).unwrap();
    store.activate("op-list", 2, 450).unwrap();

    assert_eq!(
        store.state_of("op-list", 1),
        Some(ListVersionState::Superseded)
    );
    assert_eq!(
        store.state_of("op-list", 2),
        Some(ListVersionState::Activated)
    );
    assert_eq!(
        store.version("op-list", 1).and_then(|v| v.effective_to),
        Some(500)
    );
    // Before 500, v1 is still in force; at 500+, v2 is in force.
    assert_eq!(
        store.active_version("op-list", 499).map(|v| v.version),
        Some(1)
    );
    assert_eq!(
        store.active_version("op-list", 500).map(|v| v.version),
        Some(2)
    );
}

#[test]
fn evaluate_active_and_snapshot_persistence_round_trip() {
    let key = supplier_key(33);
    let boundary = make_boundary("op-list");
    let empty_set = BTreeSet::new();
    let mut store = ListVersionStore::new();

    // No active version yet.
    assert_eq!(
        store.evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("CU"),
            &empty_set,
            &empty_set,
            false,
            1_000,
        ),
        Err(ListStoreError::NoActiveVersion {
            id: "op-list".to_owned(),
        })
    );

    let v1 = build_signed_list(&key, "op-list", 1, 500, vec![country_entry("CU")]);
    store.stage(v1).unwrap();
    store.validate("op-list", 1, &key.verifying_key()).unwrap();
    store.activate("op-list", 1, 500).unwrap();

    // Non-matching subject -> Allow.
    let allow = store
        .evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("US"),
            &empty_set,
            &empty_set,
            false,
            1_000,
        )
        .unwrap();
    assert_eq!(allow.outcome, DecisionOutcome::Allow);
    assert_eq!(allow.list.version, 1);

    // Strong match without existing access -> Deny with appeal_path.
    let deny = store
        .evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("CU"),
            &empty_set,
            &empty_set,
            false,
            1_000,
        )
        .unwrap();
    assert_eq!(deny.outcome, DecisionOutcome::Deny);
    assert!(deny.appeal_path.is_some());

    // Strong match with existing access -> FlagForReview (grandfathering).
    let flag = store
        .evaluate_active(
            &boundary,
            EnforcementPoint::Login,
            Some("CU"),
            &empty_set,
            &empty_set,
            true,
            1_000,
        )
        .unwrap();
    assert_eq!(flag.outcome, DecisionOutcome::FlagForReview);

    // Snapshot save/load round-trip.
    let dir = tempfile::tempdir().unwrap();
    let snap = dir.path().join("sanctions_store.json");
    store.save(&snap).unwrap();
    let loaded = ListVersionStore::load(&snap).unwrap();
    assert_eq!(loaded, store);

    let replayed = loaded
        .evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("CU"),
            &empty_set,
            &empty_set,
            false,
            1_000,
        )
        .unwrap();
    assert_eq!(replayed, deny);

    // Missing file -> Io error; corrupt JSON -> Codec error.
    let missing = dir.path().join("does_not_exist.json");
    assert!(matches!(
        ListVersionStore::load(&missing),
        Err(ListStoreError::Io(_))
    ));
    let corrupt = dir.path().join("corrupt.json");
    std::fs::write(&corrupt, b"{not valid json").unwrap();
    assert!(matches!(
        ListVersionStore::load(&corrupt),
        Err(ListStoreError::Codec(_))
    ));
}
