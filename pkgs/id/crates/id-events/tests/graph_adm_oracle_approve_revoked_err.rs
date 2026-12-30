//! Graph admission oracle: approval rechecks revocation.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

#[test]
fn approve_refuses_signer_revoked_after_submission() {
    let mut members = BTreeSet::new();
    members.insert("bob".to_owned());
    let submit_policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Members,
        members: members.clone(),
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-rev".to_owned(),
        idempotency_key: "k-rev".to_owned(),
        bytes: b"hello".to_vec(),
        signer: "bob".to_owned(),
        signature_valid: true,
    };
    adm.submit(sub, submit_policy).expect("queued pending");

    let mut revoked = BTreeSet::new();
    revoked.insert("bob".to_owned());
    let approve_policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Members,
        members,
        admins: BTreeSet::new(),
        revoked,
        epoch: 2,
    };

    let err = adm
        .approve("sub-rev", &approve_policy)
        .expect_err("revoked signer must be refused");
    assert_eq!(err, AdmissionError::Revoked);
    assert!(adm.accepted().is_empty());
    assert_eq!(adm.pending().len(), 1);
}
