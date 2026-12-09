#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{
    AdmissionError, AdmissionOutcome, AdmissionPolicy, AppendAdmission, AttributeSubmission,
};

fn submission(id: &str, signer: &str, payload: &[u8], valid: bool) -> AttributeSubmission {
    AttributeSubmission {
        id: id.to_owned(),
        signer: signer.to_owned(),
        payload: payload.to_vec(),
        signature_valid: valid,
    }
}

fn policy(mode: AppendMode, rule: AdmissionRule) -> AdmissionPolicy {
    let mut members = BTreeSet::new();
    members.insert("member-1".to_owned());
    let mut admins = BTreeSet::new();
    admins.insert("admin-1".to_owned());
    AdmissionPolicy {
        mode,
        rule,
        members,
        admins,
        revoked: BTreeSet::new(),
        epoch: 1,
    }
}

#[test]
fn open_mode_accepts_eligible_signer_and_handles_idempotency() {
    let mut adm = AppendAdmission::default();
    let pol = policy(AppendMode::Open, AdmissionRule::Members);

    let sub = submission("sub-1", "member-1", b"payload-a", true);
    assert_eq!(
        adm.submit(sub.clone(), pol.clone()).unwrap(),
        AdmissionOutcome::Accepted
    );
    assert_eq!(adm.accepted(), &["sub-1"]);

    // Exact replay returns Accepted idempotently
    assert_eq!(
        adm.submit(sub, pol.clone()).unwrap(),
        AdmissionOutcome::Accepted
    );

    // Same ID with conflicting payload fails with IdempotencyConflict
    let conflict = submission("sub-1", "member-1", b"payload-b", true);
    assert_eq!(
        adm.submit(conflict, pol).unwrap_err(),
        AdmissionError::IdempotencyConflict
    );
}

#[test]
fn moderated_mode_queues_pending_until_approved_and_enforces_revocation() {
    let mut adm = AppendAdmission::default();
    let mut pol = policy(AppendMode::Moderated, AdmissionRule::AdminsAndMembers);

    let sub = submission("sub-2", "member-1", b"review-me", true);
    let outcome = adm.submit(sub, pol.clone()).unwrap();
    assert!(matches!(outcome, AdmissionOutcome::Pending(_)));
    assert_eq!(adm.pending().len(), 1);
    assert!(adm.accepted().is_empty());

    // Revoking signer before approval causes approve() to fail with Revoked
    pol.revoked.insert("member-1".to_owned());
    assert_eq!(adm.approve("sub-2", &pol).unwrap_err(), AdmissionError::Revoked);

    // Unrevoking allows approval to move submission into accepted
    pol.revoked.remove("member-1");
    adm.approve("sub-2", &pol).expect("approve succeeds");
    assert!(adm.pending().is_empty());
    assert_eq!(adm.accepted(), &["sub-2"]);
}

#[test]
fn closed_mode_and_invalid_signature_are_rejected() {
    let mut adm = AppendAdmission::default();
    let closed = policy(AppendMode::Closed, AdmissionRule::OwnerOnly);

    let bad_sig = submission("sub-3", "admin-1", b"x", false);
    assert_eq!(
        adm.submit(bad_sig, closed.clone()).unwrap_err(),
        AdmissionError::InvalidSignature
    );

    let valid_sig = submission("sub-4", "admin-1", b"x", true);
    assert_eq!(
        adm.submit(valid_sig, closed).unwrap_err(),
        AdmissionError::Closed
    );
}
