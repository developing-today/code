//! Graph admission oracle: approval rechecks current eligibility.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

#[test]
fn approve_refuses_signer_removed_from_members() {
    let mut members = BTreeSet::new();
    members.insert("bob".to_owned());
    let submit_policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Members,
        members,
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-elig".to_owned(),
        idempotency_key: "k-elig".to_owned(),
        bytes: b"item".to_vec(),
        signer: "bob".to_owned(),
        signature_valid: true,
    };
    adm.submit(sub, submit_policy).expect("queued pending");

    let tightened_policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Members,
        members: BTreeSet::new(),
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch: 2,
    };

    let err = adm
        .approve("sub-elig", &tightened_policy)
        .expect_err("ineligible signer must fail");
    assert_eq!(err, AdmissionError::NotEligible);
    assert!(adm.accepted().is_empty());
}
