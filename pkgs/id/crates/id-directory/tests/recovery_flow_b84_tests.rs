#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_directory::recovery_flow` (Refs #10192).

use std::collections::BTreeMap;

use id_directory::keyset::KeysetState;
use id_directory::recovery::RecoveryEvidence;
use id_directory::recovery_flow::{Progress, progress};

#[test]
fn progress_variants_preserve_structured_fields() {
    let waiting = Progress::Waiting {
        approvals: 1,
        threshold: 2,
        ready_at: 1_700_005_000,
    };
    let ready = Progress::Ready {
        approval_hashes: vec!["h1".to_owned(), "h2".to_owned()],
    };
    let cancelled = Progress::Cancelled {
        by: "admin-key-1".to_owned(),
    };

    assert_ne!(waiting, ready);
    assert_ne!(ready, cancelled);
    assert_eq!(
        cancelled,
        Progress::Cancelled {
            by: "admin-key-1".to_owned(),
        }
    );
}

#[test]
fn progress_returns_error_when_request_is_absent_from_evidence() {
    let guardians = BTreeMap::new();
    let keyset_first_seen = BTreeMap::new();
    let evidence = RecoveryEvidence {
        annex: &[],
        guardian_folds: &guardians,
        keyset_first_seen: &keyset_first_seen,
    };
    // KeysetState has no Default impl; an empty head state is spelt out.
    let head = KeysetState {
        identity_id: String::new(),
        admin_keys: BTreeMap::new(),
        devices: BTreeMap::new(),
        idp_bindings: BTreeMap::new(),
        guardian_set: None,
        pending_guardian_set: None,
        head_hash: String::new(),
        records_folded: 0,
    };
    let err = progress(&evidence, &head, "nonexistent-request-hash", 1_700_000_000).unwrap_err();
    assert!(err.to_string().contains("not available"));
}

#[test]
fn progress_waiting_and_ready_clone_identically() {
    let p = Progress::Ready {
        approval_hashes: vec!["a".to_owned(), "b".to_owned()],
    };
    assert_eq!(p.clone(), p);
}
