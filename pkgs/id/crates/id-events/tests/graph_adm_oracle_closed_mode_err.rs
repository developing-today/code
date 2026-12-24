//! Graph admission oracle: closed append mode refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

#[test]
fn closed_mode_refuses_valid_admin_submission() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Closed,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-closed".to_owned(),
        idempotency_key: "key-closed".to_owned(),
        bytes: b"data".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };

    let err = adm
        .submit(sub, policy)
        .expect_err("closed mode must refuse");
    assert_eq!(err, AdmissionError::Closed);
    assert!(adm.accepted().is_empty());
    assert!(adm.pending().is_empty());
}
