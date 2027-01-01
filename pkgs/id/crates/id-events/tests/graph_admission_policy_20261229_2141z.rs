//! Contract tests for `id_events::graph_admission::AppendAdmission` covering
//! signature/closed guards, open-vs-moderated admission rules, idempotency
//! replay/conflict semantics, and live policy rechecks on approval.
//!
//! Refs #10237.

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

fn policy(mode: AppendMode, rule: AdmissionRule) -> AdmissionPolicy {
    AdmissionPolicy {
        mode,
        rule,
        members: BTreeSet::from([String::from("bob")]),
        admins: BTreeSet::from([String::from("alice")]),
        revoked: BTreeSet::new(),
        epoch: 1,
    }
}

fn submission(
    id: &str,
    key: &str,
    bytes: &[u8],
    signer: &str,
    signature_valid: bool,
) -> AttributeSubmission {
    AttributeSubmission {
        id: id.to_owned(),
        idempotency_key: key.to_owned(),
        bytes: bytes.to_vec(),
        signer: signer.to_owned(),
        signature_valid,
    }
}

#[test]
fn invalid_signature_and_closed_mode_fail_without_mutating_state() {
    let mut adm = AppendAdmission::default();
    let open = policy(AppendMode::Open, AdmissionRule::AdminsAndMembers);

    assert_eq!(
        adm.submit(submission("s1", "k1", b"v1", "alice", false), open),
        Err(AdmissionError::InvalidSignature)
    );
    assert!(adm.accepted().is_empty());
    assert!(adm.pending().is_empty());

    let closed = policy(AppendMode::Closed, AdmissionRule::AdminsAndMembers);
    assert_eq!(
        adm.submit(submission("s1", "k1", b"v1", "alice", true), closed),
        Err(AdmissionError::Closed)
    );
    assert!(adm.accepted().is_empty());
    assert!(adm.pending().is_empty());
}

#[test]
fn open_mode_accepts_eligible_signers_and_queues_ineligible_with_idempotent_replay() {
    let mut adm = AppendAdmission::default();
    let members_only = policy(AppendMode::Open, AdmissionRule::Members);

    // Eligible member is accepted immediately in Open mode.
    assert_eq!(
        adm.submit(
            submission("s1", "k1", b"hello", "bob", true),
            members_only.clone()
        ),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(adm.accepted(), &[String::from("s1")]);

    // Identical replay returns Accepted; altered bytes conflict.
    assert_eq!(
        adm.submit(
            submission("s1", "k1", b"hello", "bob", true),
            members_only.clone()
        ),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(
        adm.submit(
            submission("s1", "k1", b"tampered", "bob", true),
            members_only.clone()
        ),
        Err(AdmissionError::IdempotencyConflict)
    );

    // Non-member in Members-only Open mode enters pending queue.
    assert_eq!(
        adm.submit(
            submission("s2", "k2", b"queued", "carol", true),
            members_only.clone()
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("s2")))
    );
    // Identical replay while pending returns Pending(PendingId).
    assert_eq!(
        adm.submit(
            submission("s2", "k2", b"queued", "carol", true),
            members_only
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("s2")))
    );
}

#[test]
fn approval_rechecks_live_revocation_and_membership_before_appending() {
    let mut adm = AppendAdmission::default();
    let mut pol = policy(AppendMode::Moderated, AdmissionRule::AdminsAndMembers);

    assert_eq!(
        adm.submit(submission("p1", "kp1", b"a", "bob", true), pol.clone()),
        Ok(AdmissionOutcome::Pending(PendingId::from("p1")))
    );
    assert_eq!(
        adm.submit(submission("p2", "kp2", b"b", "alice", true), pol.clone()),
        Ok(AdmissionOutcome::Pending(PendingId::from("p2")))
    );

    // Revoking bob after submit blocks approval with Revoked and keeps p1 pending.
    pol.revoked.insert(String::from("bob"));
    assert_eq!(adm.approve("p1", &pol), Err(AdmissionError::Revoked));
    assert!(adm.pending().contains_key(&PendingId::from("p1")));

    // Dropping bob from members (without revocation) blocks approval with NotEligible.
    pol.revoked.clear();
    pol.members.clear();
    assert_eq!(adm.approve("p1", &pol), Err(AdmissionError::NotEligible));

    // Approving missing ID returns NotFound.
    assert_eq!(
        adm.approve("unknown-id", &pol),
        Err(AdmissionError::NotFound)
    );

    // Approving eligible alice moves p2 into accepted order and clears it from pending.
    assert_eq!(adm.approve("p2", &pol), Ok(()));
    assert_eq!(adm.accepted(), &[String::from("p2")]);
    assert!(!adm.pending().contains_key(&PendingId::from("p2")));
}
