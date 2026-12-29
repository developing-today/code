//! Graph admission oracle: idempotency key conflict on different bytes.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

#[test]
fn reused_idempotency_key_with_different_bytes_conflicts() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let first = AttributeSubmission {
        id: "sub-1".to_owned(),
        idempotency_key: "shared-key".to_owned(),
        bytes: b"bytes-v1".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    adm.submit(first, policy.clone()).expect("first submit");

    let conflicting = AttributeSubmission {
        id: "sub-2".to_owned(),
        idempotency_key: "shared-key".to_owned(),
        bytes: b"bytes-v2".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    let err = adm.submit(conflicting, policy).expect_err("must conflict");
    assert_eq!(err, AdmissionError::IdempotencyConflict);
    assert_eq!(adm.accepted(), &["sub-1".to_owned()]);
}
