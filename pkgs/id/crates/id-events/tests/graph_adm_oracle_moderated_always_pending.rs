//! Graph admission oracle: moderated mode always queues pending.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn moderated_mode_queues_admin_until_explicit_approval() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 3,
    };

    let mut adm = AppendAdmission::default();
    let sub = AttributeSubmission {
        id: "sub-mod-1".to_owned(),
        idempotency_key: "k-mod-1".to_owned(),
        bytes: b"moderated".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };

    let outcome = adm.submit(sub, policy).expect("submit succeeds");
    assert_eq!(
        outcome,
        AdmissionOutcome::Pending(PendingId::from("sub-mod-1"))
    );
    assert!(adm.accepted().is_empty());
    assert_eq!(adm.pending().len(), 1);
}
