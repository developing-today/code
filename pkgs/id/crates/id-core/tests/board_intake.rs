//! Curated-board intake queues with signed, reversible admission
//! (#23192, IDEA-0366).
//!
//! Oracle: **invariant**. IDEA-0366 says a submission is a real post
//! plus a signed intake decision by a board-scoped intake role,
//! reversible by a signed unadmit. Each case below spells out by hand
//! which keys may decide, which status a decision leads to, and which
//! decisions must be refused without changing the queue. The envelope
//! signature is checked independently with `ed25519-dalek` over the
//! signed-body preimage.
//!
//! This suite includes the modules it needs by path.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/canonical_cbor.rs"]
#[allow(dead_code)]
mod canonical_cbor;

#[path = "../src/id_shape.rs"]
#[allow(dead_code)]
mod id_shape;

#[path = "../src/hash_profile.rs"]
#[allow(dead_code)]
mod hash_profile;

#[path = "../src/signed_envelope.rs"]
#[allow(dead_code)]
mod signed_envelope;

#[path = "../src/graph/board_intake.rs"]
#[allow(dead_code)]
mod board_intake;

use board_intake::{
    DecisionFields, INTAKE_CONTEXT, INTAKE_DOMAIN, IntakeAction, IntakeDecision, IntakeError,
    IntakePolicy, IntakeQueue, SubmissionStatus,
};
use canonical_cbor::{Value, encode_canonical};
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use hash_profile::ProfileDispatch;
use signed_envelope::signature_preimage;

const BOARD: &str = "id://example/board/gardening";
const POST: &str = "id://example/post/7";
const NOW: u64 = 1_796_860_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public(key: &SigningKey) -> [u8; 32] {
    key.verifying_key().to_bytes()
}

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

fn decision(
    by: &SigningKey,
    post_hash: [u8; 32],
    action: IntakeAction,
    revision: u64,
) -> IntakeDecision {
    IntakeDecision::new(
        public(by),
        DecisionFields {
            board_uri: BOARD.to_owned(),
            post_uri: POST.to_owned(),
            post_hash,
            action,
            revision,
            decided_at: NOW + revision,
        },
    )
    .unwrap()
}

/// Owner key 1, curator key 2 (intake role), stranger key 3; one post
/// submitted at version [7; 32].
fn board() -> (IntakeQueue, SigningKey, SigningKey, SigningKey) {
    let owner = key(1);
    let curator = key(2);
    let stranger = key(3);
    let mut policy = IntakePolicy::new(BOARD, public(&owner)).unwrap();
    policy.grant_intake_role(public(&curator));
    let mut queue = IntakeQueue::new(policy);
    queue.submit(POST, [7; 32], NOW).unwrap();
    (queue, owner, curator, stranger)
}

#[test]
fn a_submission_waits_in_the_queue_until_admitted() {
    let (mut queue, _owner, curator, _stranger) = board();
    assert_eq!(queue.pending().len(), 1);
    assert_eq!(queue.admitted(), [] as [&board_intake::Submission; 0]);

    let status = queue
        .apply(decision(&curator, [7; 32], IntakeAction::Admit, 1))
        .unwrap();
    assert_eq!(status, SubmissionStatus::Admitted);
    assert_eq!(queue.pending(), [] as [&board_intake::Submission; 0]);
    assert_eq!(queue.admitted()[0].post_uri, POST);
}

#[test]
fn unadmit_reverses_admission_and_keeps_the_history() {
    let (mut queue, owner, curator, _stranger) = board();
    queue
        .apply(decision(&curator, [7; 32], IntakeAction::Admit, 1))
        .unwrap();
    assert_eq!(
        queue
            .apply(decision(&owner, [7; 32], IntakeAction::Unadmit, 2))
            .unwrap(),
        SubmissionStatus::Unadmitted
    );
    assert_eq!(queue.admitted(), [] as [&board_intake::Submission; 0]);
    assert_eq!(queue.unadmitted().len(), 1);
    // And back again: unadmit is reversible too.
    assert_eq!(
        queue
            .apply(decision(&curator, [7; 32], IntakeAction::Admit, 3))
            .unwrap(),
        SubmissionStatus::Admitted
    );
    let submission = queue.submission(POST).unwrap();
    let trail: Vec<(u64, IntakeAction, [u8; 32])> = submission
        .history
        .iter()
        .map(|d| (d.revision, d.action, *d.decider()))
        .collect();
    assert_eq!(
        trail,
        vec![
            (1, IntakeAction::Admit, public(&curator)),
            (2, IntakeAction::Unadmit, public(&owner)),
            (3, IntakeAction::Admit, public(&curator)),
        ]
    );
    assert_eq!(submission.next_revision(), 4);
}

#[test]
fn unadmit_while_pending_declines() {
    let (mut queue, _owner, curator, _stranger) = board();
    assert_eq!(
        queue
            .apply(decision(&curator, [7; 32], IntakeAction::Unadmit, 1))
            .unwrap(),
        SubmissionStatus::Unadmitted
    );
    assert_eq!(queue.pending(), [] as [&board_intake::Submission; 0]);
}

#[test]
fn only_the_owner_and_intake_role_decide() {
    let (mut queue, _owner, curator, stranger) = board();
    let before = queue.clone();
    assert_eq!(
        queue.apply(decision(&stranger, [7; 32], IntakeAction::Admit, 1)),
        Err(IntakeError::NotIntakeRole)
    );
    assert_eq!(queue, before);

    // A revoked curator can make no new decisions, but the decisions it
    // made before stay in the history.
    queue
        .apply(decision(&curator, [7; 32], IntakeAction::Admit, 1))
        .unwrap();
    assert!(queue.policy_mut().revoke_intake_role(&public(&curator)));
    assert_eq!(
        queue.apply(decision(&curator, [7; 32], IntakeAction::Unadmit, 2)),
        Err(IntakeError::NotIntakeRole)
    );
    assert_eq!(queue.submission(POST).unwrap().history.len(), 1);
    assert_eq!(queue.admitted().len(), 1);
}

#[test]
fn replayed_or_reordered_decisions_are_refused() {
    let (mut queue, owner, curator, _stranger) = board();
    let admit = decision(&curator, [7; 32], IntakeAction::Admit, 1);
    queue.apply(admit.clone()).unwrap();
    queue
        .apply(decision(&owner, [7; 32], IntakeAction::Unadmit, 2))
        .unwrap();
    // Replaying the first admit would put the post back without anyone
    // deciding so now.
    assert_eq!(
        queue.apply(admit),
        Err(IntakeError::StaleRevision { last: 2, got: 1 })
    );
    assert_eq!(
        queue.submission(POST).unwrap().status,
        SubmissionStatus::Unadmitted
    );
}

#[test]
fn decisions_bind_the_board_and_the_pinned_version() {
    let (mut queue, _owner, curator, _stranger) = board();
    assert_eq!(
        queue.apply(decision(&curator, [8; 32], IntakeAction::Admit, 1)),
        Err(IntakeError::WrongVersion)
    );
    let other_board = IntakeDecision::new(
        public(&curator),
        DecisionFields {
            board_uri: "id://example/board/other".to_owned(),
            post_uri: POST.to_owned(),
            post_hash: [7; 32],
            action: IntakeAction::Admit,
            revision: 1,
            decided_at: NOW,
        },
    )
    .unwrap();
    assert_eq!(queue.apply(other_board), Err(IntakeError::WrongBoard));
    let unknown = IntakeDecision::new(
        public(&curator),
        DecisionFields {
            board_uri: BOARD.to_owned(),
            post_uri: "id://example/post/unknown".to_owned(),
            post_hash: [7; 32],
            action: IntakeAction::Admit,
            revision: 1,
            decided_at: NOW,
        },
    )
    .unwrap();
    assert_eq!(queue.apply(unknown), Err(IntakeError::UnknownSubmission));
}

#[test]
fn no_op_decisions_are_refused() {
    let (mut queue, _owner, curator, _stranger) = board();
    queue
        .apply(decision(&curator, [7; 32], IntakeAction::Admit, 1))
        .unwrap();
    assert_eq!(
        queue.apply(decision(&curator, [7; 32], IntakeAction::Admit, 2)),
        Err(IntakeError::NoChange)
    );
    assert_eq!(queue.submission(POST).unwrap().history.len(), 1);
}

#[test]
fn resubmitting_keeps_one_entry_and_another_version_is_refused() {
    let (mut queue, _owner, _curator, _stranger) = board();
    assert_eq!(queue.submit(POST, [7; 32], NOW + 50).unwrap().queue_seq, 1);
    assert_eq!(
        queue.submit(POST, [9; 32], NOW + 60).err(),
        Some(IntakeError::SubmissionChanged)
    );
    queue
        .submit("id://example/post/8", [8; 32], NOW + 70)
        .unwrap();
    let order: Vec<&str> = queue
        .pending()
        .iter()
        .map(|s| s.post_uri.as_str())
        .collect();
    assert_eq!(order, vec![POST, "id://example/post/8"]);
    assert!(matches!(
        queue.submit("https://example/post", [0; 32], NOW),
        Err(IntakeError::Malformed(_))
    ));
}

#[test]
fn signed_envelopes_round_trip_and_verify_independently() {
    let (mut queue, _owner, curator, stranger) = board();
    let admit = decision(&curator, [7; 32], IntakeAction::Admit, 1);
    let envelope = admit.sign("curator", &curator).unwrap();
    assert_eq!(envelope.body.domain, INTAKE_DOMAIN);
    assert_eq!(envelope.body.context, INTAKE_CONTEXT);

    // Independent check: ed25519 over the signed-body preimage.
    VerifyingKey::from_bytes(&public(&curator))
        .unwrap()
        .verify_strict(
            &signature_preimage(&envelope.body).unwrap(),
            &Signature::from_bytes(&envelope.signature),
        )
        .unwrap();

    assert_eq!(
        IntakeDecision::verify(&envelope, &dispatch()).unwrap(),
        admit
    );
    assert_eq!(
        queue.apply_envelope(&envelope, &dispatch()).unwrap(),
        SubmissionStatus::Admitted
    );

    // A decision cannot be signed in another decider's name.
    assert_eq!(
        admit.sign("stranger", &stranger).err(),
        Some(IntakeError::WrongSigner)
    );
}

#[test]
fn payload_is_canonical_and_strict() {
    let admit = decision(&key(2), [7; 32], IntakeAction::Admit, 1);
    let bytes = admit.to_bytes().unwrap();
    assert_eq!(IntakeDecision::from_bytes(&bytes).unwrap(), admit);

    let expected = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Text(INTAKE_DOMAIN.to_owned()),
        Value::Bytes(public(&key(2)).to_vec()),
        Value::Text(BOARD.to_owned()),
        Value::Text(POST.to_owned()),
        Value::Bytes(vec![7; 32]),
        Value::Text("admit".to_owned()),
        Value::UInt(1),
        Value::UInt(NOW + 1),
    ]))
    .unwrap();
    assert_eq!(bytes, expected);

    let bad_action = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Text(INTAKE_DOMAIN.to_owned()),
        Value::Bytes(public(&key(2)).to_vec()),
        Value::Text(BOARD.to_owned()),
        Value::Text(POST.to_owned()),
        Value::Bytes(vec![7; 32]),
        Value::Text("approve".to_owned()),
        Value::UInt(1),
        Value::UInt(NOW),
    ]))
    .unwrap();
    assert!(matches!(
        IntakeDecision::from_bytes(&bad_action),
        Err(IntakeError::Malformed(_))
    ));

    let zero_revision = IntakeDecision::new(
        public(&key(2)),
        DecisionFields {
            board_uri: BOARD.to_owned(),
            post_uri: POST.to_owned(),
            post_hash: [7; 32],
            action: IntakeAction::Admit,
            revision: 0,
            decided_at: NOW,
        },
    );
    assert!(matches!(zero_revision, Err(IntakeError::Malformed(_))));
}
