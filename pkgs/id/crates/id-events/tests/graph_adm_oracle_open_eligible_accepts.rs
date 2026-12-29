//! Graph admission oracle: open mode direct acceptance for eligible signer.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn open_mode_directly_accepts_eligible_admin() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 2,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-open-1".to_owned(),
        idempotency_key: "k-open-1".to_owned(),
        bytes: b"entry-1".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };

    let outcome = adm.submit(sub, policy).expect("submit succeeds");
    assert_eq!(outcome, AdmissionOutcome::Accepted);
    assert_eq!(adm.accepted(), &["sub-open-1".to_owned()]);
    assert!(adm.pending().is_empty());
}
