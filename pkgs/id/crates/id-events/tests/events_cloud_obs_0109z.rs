//! Cloud admission observability and multi-pending revocation tests for `id-events`.
//! Refs #5855, #5781.

use std::collections::BTreeSet;

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

fn make_submission(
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
fn admins_only_open_mode_separates_admin_and_member_paths_with_idempotent_replay() {
    let mut admission = AppendAdmission::default();
    let admins_only = AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Admins,
        members: BTreeSet::from(["alice".to_owned()]),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    let admin_sub = make_submission("adm-1", "k-adm-1", b"ops-event", "root", true);
    assert_eq!(
        admission.submit(admin_sub.clone(), admins_only.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    // Exact replay stays idempotent and does not duplicate accepted records.
    assert_eq!(
        admission.submit(admin_sub, admins_only.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(admission.accepted(), &["adm-1".to_owned()]);
    assert!(admission.pending().is_empty());

    // Member is queued as pending under an Admins-only rule.
    assert_eq!(
        admission.submit(
            make_submission("mem-1", "k-mem-1", b"member-note", "alice", true),
            admins_only
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("mem-1")))
    );
    assert_eq!(admission.pending().len(), 1);

    // Expanding eligibility to AdminsAndMembers allows approving the queued member item.
    let expanded = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::AdminsAndMembers,
        members: BTreeSet::from(["alice".to_owned()]),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 2,
    };
    assert_eq!(admission.approve("mem-1", &expanded), Ok(()));
    assert_eq!(
        admission.accepted(),
        &["adm-1".to_owned(), "mem-1".to_owned()]
    );
    assert!(admission.pending().is_empty());
}

#[test]
fn moderated_queue_handles_multiple_pending_items_and_selective_revocation_audit() {
    let mut admission = AppendAdmission::default();
    let moderated = AdmissionPolicy {
        mode: AppendMode::Moderated,
        rule: AdmissionRule::AdminsAndMembers,
        members: BTreeSet::from(["alice".to_owned(), "bob".to_owned()]),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 1,
    };

    assert_eq!(
        admission.submit(
            make_submission("p1", "kp1", b"alpha", "alice", true),
            moderated.clone()
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("p1")))
    );
    assert_eq!(
        admission.submit(
            make_submission("p2", "kp2", b"beta", "bob", true),
            moderated.clone()
        ),
        Ok(AdmissionOutcome::Pending(PendingId::from("p2")))
    );
    assert_eq!(admission.pending().len(), 2);

    // Invalid signature is rejected without altering pending or accepted state.
    assert_eq!(
        admission.submit(
            make_submission("p3", "kp3", b"forged", "alice", false),
            moderated.clone()
        ),
        Err(AdmissionError::InvalidSignature)
    );
    assert_eq!(admission.pending().len(), 2);

    // Revoking bob blocks approval of p2 while leaving alice's p1 approvable.
    let mut bob_revoked = moderated.clone();
    bob_revoked.revoked.insert("bob".to_owned());
    assert_eq!(
        admission.approve("p2", &bob_revoked),
        Err(AdmissionError::Revoked)
    );
    assert_eq!(admission.approve("p1", &bob_revoked), Ok(()));
    assert_eq!(admission.accepted(), &["p1".to_owned()]);
    assert_eq!(admission.pending().len(), 1);

    // Unknown pending IDs return NotFound; closed mode refuses new writes.
    assert_eq!(
        admission.approve("does-not-exist", &moderated),
        Err(AdmissionError::NotFound)
    );
    let closed = AdmissionPolicy {
        mode: AppendMode::Closed,
        rule: AdmissionRule::Admins,
        members: BTreeSet::new(),
        admins: BTreeSet::from(["root".to_owned()]),
        revoked: BTreeSet::new(),
        epoch: 3,
    };
    assert_eq!(
        admission.submit(
            make_submission("p4", "kp4", b"after-close", "root", true),
            closed
        ),
        Err(AdmissionError::Closed)
    );
    assert_eq!(admission.accepted(), &["p1".to_owned()]);
}
