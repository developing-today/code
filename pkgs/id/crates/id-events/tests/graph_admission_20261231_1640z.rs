//! Additive deterministic append-list admission state machine tests for
//! `id-events::graph_admission` (`Refs #10237`, `Refs #4405`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn policy(mode: AppendMode, rule: AdmissionRule, epoch: u64) -> AdmissionPolicy {
    AdmissionPolicy {
        mode,
        rule,
        members: set(&["member-a", "member-b"]),
        admins: set(&["admin-a"]),
        revoked: set(&["revoked-a"]),
        epoch,
    }
}

fn submission(
    id: &str,
    idem: &str,
    bytes: &[u8],
    signer: &str,
    signature_valid: bool,
) -> AttributeSubmission {
    AttributeSubmission {
        id: id.to_owned(),
        idempotency_key: idem.to_owned(),
        bytes: bytes.to_vec(),
        signer: signer.to_owned(),
        signature_valid,
    }
}

#[test]
fn invalid_signature_and_closed_mode_reject_without_mutating_state() {
    let mut admission = AppendAdmission::default();

    let bad_sig = submission("sub-1", "k-1", b"payload", "admin-a", false);
    assert_eq!(
        admission.submit(bad_sig, policy(AppendMode::Open, AdmissionRule::Admins, 1)),
        Err(AdmissionError::InvalidSignature)
    );
    assert!(admission.accepted().is_empty());
    assert!(admission.pending().is_empty());

    let valid = submission("sub-2", "k-2", b"payload", "admin-a", true);
    assert_eq!(
        admission.submit(valid, policy(AppendMode::Closed, AdmissionRule::Admins, 1)),
        Err(AdmissionError::Closed)
    );
    assert!(admission.accepted().is_empty());
    assert!(admission.pending().is_empty());
}

#[test]
fn open_and_moderated_routing_plus_idempotency_replay_and_conflict() {
    let mut admission = AppendAdmission::default();
    let open_members = policy(AppendMode::Open, AdmissionRule::Members, 1);

    // Eligible member under Open mode is accepted immediately.
    let s1 = submission("sub-1", "k-1", b"v1", "member-a", true);
    assert_eq!(
        admission.submit(s1.clone(), open_members.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(admission.accepted(), &["sub-1".to_owned()]);

    // Exact idempotent replay returns Accepted without duplicating.
    assert_eq!(
        admission.submit(s1, open_members.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(admission.accepted().len(), 1);

    // Reusing idempotency key with different bytes fails with IdempotencyConflict.
    let conflicting_bytes = submission("sub-1", "k-1", b"v2-tampered", "member-a", true);
    assert_eq!(
        admission.submit(conflicting_bytes, open_members.clone()),
        Err(AdmissionError::IdempotencyConflict)
    );

    // Moderated mode queues even an eligible admin submission as Pending.
    let moderated = policy(AppendMode::Moderated, AdmissionRule::Admins, 2);
    let s2 = submission("sub-2", "k-2", b"mod", "admin-a", true);
    assert_eq!(
        admission.submit(s2.clone(), moderated.clone()),
        Ok(AdmissionOutcome::Pending(PendingId::from("sub-2")))
    );
    // Replaying identical pending submission returns Pending without error.
    assert_eq!(
        admission.submit(s2, moderated),
        Ok(AdmissionOutcome::Pending(PendingId::from("sub-2")))
    );
    assert_eq!(admission.pending().len(), 1);
}

#[test]
fn approve_rechecks_live_revocation_and_eligibility_policy() {
    let mut admission = AppendAdmission::default();

    // Queue a submission from member-b under Moderated mode.
    let initial_policy = policy(AppendMode::Moderated, AdmissionRule::Members, 1);
    let queued = submission("sub-q", "k-q", b"queued", "member-b", true);
    assert_eq!(
        admission.submit(queued, initial_policy.clone()),
        Ok(AdmissionOutcome::Pending(PendingId::from("sub-q")))
    );

    // Unknown pending ID returns NotFound.
    assert_eq!(
        admission.approve("does-not-exist", &initial_policy),
        Err(AdmissionError::NotFound)
    );

    // Revoking member-b before approval blocks with Revoked and keeps item pending.
    let mut revoked_policy = initial_policy.clone();
    revoked_policy.revoked.insert("member-b".to_owned());
    revoked_policy.epoch = 2;
    assert_eq!(
        admission.approve("sub-q", &revoked_policy),
        Err(AdmissionError::Revoked)
    );
    assert!(admission.accepted().is_empty());
    assert!(admission.pending().contains_key(&PendingId::from("sub-q")));

    // Narrowing rule to OwnerOnly (admins only) blocks with NotEligible.
    let admin_only = policy(AppendMode::Moderated, AdmissionRule::OwnerOnly, 3);
    assert_eq!(
        admission.approve("sub-q", &admin_only),
        Err(AdmissionError::NotEligible)
    );
    assert!(admission.accepted().is_empty());

    // Approving under AdminsAndMembers with member-b unrevoked succeeds and moves to accepted.
    let allow_both = policy(AppendMode::Moderated, AdmissionRule::AdminsAndMembers, 4);
    assert_eq!(admission.approve("sub-q", &allow_both), Ok(()));
    assert_eq!(admission.accepted(), &["sub-q".to_owned()]);
    assert!(admission.pending().is_empty());
}
