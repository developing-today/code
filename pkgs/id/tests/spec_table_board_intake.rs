//! Spec-derived table-driven integration tests for `id_core::graph::board_intake`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::board_intake::{
    DecisionFields, IntakeAction, IntakeDecision, IntakeError, IntakePolicy, IntakeQueue,
    MAX_URI_BYTES, SubmissionStatus,
};

fn fields(
    board_uri: &str,
    post_uri: &str,
    post_hash: [u8; 32],
    action: IntakeAction,
    revision: u64,
    decided_at: u64,
) -> DecisionFields {
    DecisionFields {
        board_uri: board_uri.to_owned(),
        post_uri: post_uri.to_owned(),
        post_hash,
        action,
        revision,
        decided_at,
    }
}

#[test]
fn intake_decision_validation_and_cbor_roundtrip_table() {
    let decider = [1_u8; 32];
    let hash = [2_u8; 32];
    let valid = IntakeDecision::new(
        decider,
        fields(
            "id://board/main",
            "id://post/1",
            hash,
            IntakeAction::Admit,
            1,
            1_700_000_000,
        ),
    )
    .unwrap();
    assert_eq!(valid.decider(), &decider);

    let encoded = valid.to_bytes().unwrap();
    let decoded = IntakeDecision::from_bytes(&encoded).unwrap();
    assert_eq!(decoded, valid);
    assert!(matches!(
        IntakeDecision::from_bytes(&[]),
        Err(IntakeError::Malformed(_))
    ));

    let oversized = format!("id://{}", "a".repeat(MAX_URI_BYTES));
    let invalid_cases: &[(&str, &str, u64)] = &[
        ("https://board/main", "id://post/1", 1),
        ("id://", "id://post/1", 1),
        ("id://board with space", "id://post/1", 1),
        (
            "id://board
newline",
            "id://post/1",
            1,
        ),
        (&oversized, "id://post/1", 1),
        ("id://board/main", "not-a-uri", 1),
        ("id://board/main", "id://post/1", 0),
    ];

    for &(board, post, rev) in invalid_cases {
        let err = IntakeDecision::new(
            decider,
            fields(board, post, hash, IntakeAction::Admit, rev, 1_700_000_000),
        )
        .unwrap_err();
        assert!(
            matches!(err, IntakeError::Malformed(_)),
            "expected Malformed for ({board:?}, {post:?}, {rev})"
        );
    }
}

#[test]
fn intake_policy_role_grant_revoke_truth_table() {
    let owner = [10_u8; 32];
    let curator = [20_u8; 32];
    let stranger = [30_u8; 32];

    assert!(matches!(
        IntakePolicy::new("http://bad", owner),
        Err(IntakeError::Malformed(_))
    ));

    let mut policy = IntakePolicy::new("id://board/tech", owner).unwrap();
    assert_eq!(policy.board_uri(), "id://board/tech");
    assert!(policy.may_decide(&owner));
    assert!(!policy.may_decide(&curator));
    assert!(!policy.may_decide(&stranger));

    policy.grant_intake_role(curator);
    assert!(policy.may_decide(&curator));
    assert!(policy.revoke_intake_role(&curator));
    assert!(!policy.revoke_intake_role(&curator));
    assert!(!policy.may_decide(&curator));
    assert!(policy.may_decide(&owner));
}

#[test]
fn intake_queue_lifecycle_and_refusal_table() {
    let owner = [1_u8; 32];
    let curator = [2_u8; 32];
    let stranger = [3_u8; 32];
    let h1 = [0xAA; 32];
    let h2 = [0xBB; 32];
    let board = "id://board/curated";

    let mut policy = IntakePolicy::new(board, owner).unwrap();
    policy.grant_intake_role(curator);
    let mut queue = IntakeQueue::new(policy);

    // Submit idempotency & version conflict
    let s1 = queue.submit("id://post/1", h1, 100).unwrap();
    assert_eq!(s1.queue_seq, 1);
    assert_eq!(s1.status, SubmissionStatus::Pending);
    assert_eq!(s1.last_revision(), 0);
    assert_eq!(s1.next_revision(), 1);

    let s1_repeat = queue.submit("id://post/1", h1, 200).unwrap();
    assert_eq!(s1_repeat.queue_seq, 1);
    assert_eq!(
        queue.submit("id://post/1", h2, 200).unwrap_err(),
        IntakeError::SubmissionChanged
    );

    queue.submit("id://post/2", h2, 105).unwrap();
    assert_eq!(queue.pending().len(), 2);

    // Refusal table before any transition
    let wrong_board = IntakeDecision::new(
        owner,
        fields(
            "id://board/other",
            "id://post/1",
            h1,
            IntakeAction::Admit,
            1,
            110,
        ),
    )
    .unwrap();
    assert_eq!(queue.apply(wrong_board), Err(IntakeError::WrongBoard));

    let not_role = IntakeDecision::new(
        stranger,
        fields(board, "id://post/1", h1, IntakeAction::Admit, 1, 110),
    )
    .unwrap();
    assert_eq!(queue.apply(not_role), Err(IntakeError::NotIntakeRole));

    let unknown = IntakeDecision::new(
        owner,
        fields(board, "id://post/999", h1, IntakeAction::Admit, 1, 110),
    )
    .unwrap();
    assert_eq!(queue.apply(unknown), Err(IntakeError::UnknownSubmission));

    let wrong_ver = IntakeDecision::new(
        owner,
        fields(board, "id://post/1", h2, IntakeAction::Admit, 1, 110),
    )
    .unwrap();
    assert_eq!(queue.apply(wrong_ver), Err(IntakeError::WrongVersion));

    // Admit -> NoChange -> StaleRevision -> Unadmit -> NoChange -> Readmit
    let admit1 = IntakeDecision::new(
        curator,
        fields(board, "id://post/1", h1, IntakeAction::Admit, 1, 120),
    )
    .unwrap();
    assert_eq!(queue.apply(admit1), Ok(SubmissionStatus::Admitted));
    assert_eq!(queue.admitted().len(), 1);
    assert_eq!(queue.pending().len(), 1);

    let stale = IntakeDecision::new(
        owner,
        fields(board, "id://post/1", h1, IntakeAction::Unadmit, 1, 125),
    )
    .unwrap();
    assert_eq!(
        queue.apply(stale),
        Err(IntakeError::StaleRevision { last: 1, got: 1 })
    );

    let no_change_admit = IntakeDecision::new(
        owner,
        fields(board, "id://post/1", h1, IntakeAction::Admit, 2, 126),
    )
    .unwrap();
    assert_eq!(queue.apply(no_change_admit), Err(IntakeError::NoChange));

    let unadmit = IntakeDecision::new(
        owner,
        fields(board, "id://post/1", h1, IntakeAction::Unadmit, 2, 130),
    )
    .unwrap();
    assert_eq!(queue.apply(unadmit), Ok(SubmissionStatus::Unadmitted));
    assert_eq!(queue.unadmitted().len(), 1);
    assert_eq!(queue.submission("id://post/1").unwrap().next_revision(), 3);

    let no_change_unadmit = IntakeDecision::new(
        owner,
        fields(board, "id://post/1", h1, IntakeAction::Unadmit, 3, 131),
    )
    .unwrap();
    assert_eq!(queue.apply(no_change_unadmit), Err(IntakeError::NoChange));
}
