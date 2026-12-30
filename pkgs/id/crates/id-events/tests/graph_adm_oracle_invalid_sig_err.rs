//! Graph admission oracle: invalid signature refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AttributeSubmission;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

fn open_admin_policy() -> AdmissionPolicy {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    }
}

#[test]
fn invalid_signature_is_refused_without_state_change() {
    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-1".to_owned(),
        idempotency_key: "key-1".to_owned(),
        bytes: b"payload".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: false,
    };

    let err = adm
        .submit(sub, open_admin_policy())
        .expect_err("must refuse");
    assert_eq!(err, AdmissionError::InvalidSignature);
    assert!(adm.accepted().is_empty());
    assert!(adm.pending().is_empty());
}
