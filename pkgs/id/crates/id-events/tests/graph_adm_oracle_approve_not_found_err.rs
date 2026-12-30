//! Graph admission oracle: approving unknown or already-approved pending id.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

#[test]
fn approve_missing_or_already_approved_returns_not_found() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    assert_eq!(
        adm.approve("missing-id", &policy),
        Err(AdmissionError::NotFound)
    );

    let sub = AttributeSubmission {
        id: "sub-once".to_owned(),
        idempotency_key: "k-once".to_owned(),
        bytes: b"once".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    adm.submit(sub, policy.clone()).expect("queued");
    adm.approve("sub-once", &policy).expect("first approve");
    assert_eq!(
        adm.approve("sub-once", &policy),
        Err(AdmissionError::NotFound)
    );
}
