//! Graph admission oracle: idempotent replay with identical bytes.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionPolicy, AppendAdmission};

#[test]
fn identical_replay_does_not_duplicate_accepted_or_pending() {
    let mut admins = BTreeSet::new();
    admins.insert("alice".to_owned());
    let open_policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins: admins.clone(),
        revoked: BTreeSet::new(),
        epoch: 1,
    };
    let mod_policy = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let mut adm = AppendAdmission::default();
    let accepted_sub = AttributeSubmission {
        id: "sub-a".to_owned(),
        idempotency_key: "key-a".to_owned(),
        bytes: b"same-a".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    assert_eq!(
        adm.submit(accepted_sub.clone(), open_policy.clone())
            .expect("first"),
        AdmissionOutcome::Accepted
    );
    assert_eq!(
        adm.submit(accepted_sub, open_policy).expect("replay"),
        AdmissionOutcome::Accepted
    );
    assert_eq!(adm.accepted().len(), 1);

    let pending_sub = AttributeSubmission {
        id: "sub-p".to_owned(),
        idempotency_key: "key-p".to_owned(),
        bytes: b"same-p".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
    };
    assert_eq!(
        adm.submit(pending_sub.clone(), mod_policy.clone())
            .expect("first"),
        AdmissionOutcome::Pending(PendingId::from("sub-p"))
    );
    assert_eq!(
        adm.submit(pending_sub, mod_policy).expect("replay"),
        AdmissionOutcome::Pending(PendingId::from("sub-p"))
    );
    assert_eq!(adm.pending().len(), 1);
}
