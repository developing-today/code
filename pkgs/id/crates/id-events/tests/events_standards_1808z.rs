//! Integration tests for `id-events` deterministic append-list admission standards.

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

fn submission(id: &str, key: &str, bytes: &[u8], signer: &str, valid: bool) -> AttributeSubmission {
    AttributeSubmission {
        id: id.to_owned(),
        idempotency_key: key.to_owned(),
        bytes: bytes.to_vec(),
        signer: signer.to_owned(),
        signature_valid: valid,
    }
}

#[test]
fn open_and_closed_modes_enforce_signature_eligibility_and_idempotent_replay() {
    let mut admission = AppendAdmission::default();
    let open_policy = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Members,
        members: BTreeSet::from(["alice".to_owned()]),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    // Invalid signature is always refused without mutating state.
    assert_eq!(
        admission.submit(
            submission("s0", "k0", b"bad", "alice", false),
            open_policy.clone()
        ),
        Err(AdmissionError::InvalidSignature)
    );
    assert!(admission.accepted().is_empty());
    assert!(admission.pending().is_empty());

    // Eligible member under Open mode is accepted immediately; exact replay is idempotent.
    let sub1 = submission("s1", "k1", b"hello", "alice", true);
    assert_eq!(
        admission.submit(sub1.clone(), open_policy.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(
        admission.submit(sub1, open_policy.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(admission.accepted(), &["s1".to_owned()]);

    // Non-member under Open mode is queued as pending rather than accepted.
    assert_eq!(
        admission.submit(submission("s2", "k2", b"guest", "bob", true), open_policy),
        Ok(AdmissionOutcome::Pending(PendingId::from("s2")))
    );
    assert_eq!(admission.pending().len(), 1);

    // Closed mode rejects new submissions while leaving existing state intact.
    let closed_policy = AdmissionPolicy {
        mode: AppendMode::Closed,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 2,
    };
    assert_eq!(
        admission.submit(submission("s3", "k3", b"late", "root", true), closed_policy),
        Err(AdmissionError::Closed)
    );
    assert_eq!(admission.accepted(), &["s1".to_owned()]);
}

#[test]
fn approve_rechecks_live_revocation_and_eligibility_before_accepting() {
    let mut admission = AppendAdmission::default();
    let moderated = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::AdminsAndMembers,
        members: BTreeSet::from(["carol".to_owned()]),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    assert_eq!(
        admission.submit(
            submission("p1", "kp1", b"note", "carol", true),
            moderated.clone()
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("p1")))
    );

    // Missing pending ID returns NotFound.
    assert_eq!(
        admission.approve("missing", &moderated),
        Err(AdmissionError::NotFound)
    );

    // If signer is revoked after submit, approval fails with Revoked and does not accept.
    let mut revoked_policy = moderated.clone();
    revoked_policy.revoked.insert("carol".to_owned());
    assert_eq!(
        admission.approve("p1", &revoked_policy),
        Err(AdmissionError::Revoked)
    );
    assert!(admission.accepted().is_empty());

    // Under live eligible policy, approval moves item from pending to accepted.
    assert_eq!(admission.approve("p1", &moderated), Ok(()));
    assert_eq!(admission.accepted(), &["p1".to_owned()]);
    assert!(admission.pending().is_empty());
}
