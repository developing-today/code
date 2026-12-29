//! Graph admission oracle: open mode queues ineligible signer as pending.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn open_mode_queues_non_member_as_pending() {
    let mut members = BTreeSet::new();
    members.insert("bob".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Members,
        members,
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-guest".to_owned(),
        idempotency_key: "k-guest".to_owned(),
        bytes: b"guest-note".to_vec(),
        signer: "charlie".to_owned(),
        signature_valid: true,
    };

    let outcome = adm.submit(sub, policy).expect("submit succeeds");
    assert_eq!(
        outcome,
        AdmissionOutcome::Pending(PendingId::from("sub-guest"))
    );
    assert!(adm.accepted().is_empty());
    assert!(adm.pending().contains_key(&PendingId::from("sub-guest")));
}
