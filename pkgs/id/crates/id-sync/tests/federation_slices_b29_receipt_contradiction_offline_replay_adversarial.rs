//! Defensive offline-replay adversarial verification tests for
//! `id_sync::federation::slices::b29_receipt_contradiction` (Refs #10266, #9106).
//!
//! Exercises commitment signature/binding/interval/cardinality fail-closed gates,
//! Merkle-root membership witness tamper rejection, exact dimension-precedence
//! classification in `evaluate_admission` / `evaluate_receipts` /
//! `evaluate_commitments`, replay-order invariance, collusion-counter
//! deduplication and retention expiry, and B27 claim publication bounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Digest32, KeyBytes, ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt,
    verify as verify_receipt,
};
use id_sync::federation::slices::b27_claim_log::{ClaimLog, EventKind, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    AuthorizationDigest, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, DEFAULT_COLLUSION_THRESHOLD, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MAX_RECIPIENTS, MembershipProof, MismatchDimension, RecipientSet,
    SignedCommitment, TransferId, Verdict, evaluate_admission, evaluate_commitments,
    evaluate_receipts, finding_statement, publish_finding, sign_commitment, verify_commitment,
};

const NOW: u64 = 10_000;
const TRANSFER: TransferId = [0x42; 32];
const DIGEST: Digest32 = [0xD1; 32];
const POLICY: Digest32 = [0x50; 32];
const AUTH: AuthorizationDigest = [0xA0; 32];
const RETENTION_POLICY: Digest32 = [0x72; 32];
const RETENTION_EXPIRES: u64 = 50_000;
const SCOPE: &str = "sync/offline-replay";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn verifying_key(seed: u8) -> KeyBytes {
    signing_key(seed).verifying_key().to_bytes()
}

fn bound_registry() -> BindingRegistry {
    let mut registry = BindingRegistry::new();
    registry.bind("node:committer", verifying_key(11)).unwrap();
    registry.bind("node:alice", verifying_key(21)).unwrap();
    registry.bind("node:bob", verifying_key(22)).unwrap();
    registry.bind("node:carol", verifying_key(23)).unwrap();
    registry.bind("node:relay", verifying_key(77)).unwrap();
    registry
}

fn base_commitment_body(recipients: RecipientSet) -> CommitmentBody {
    CommitmentBody {
        transfer_id: TRANSFER,
        payload_digest: DIGEST,
        recipients,
        scope: SCOPE.to_owned(),
        policy_digest: POLICY,
        authorization: AUTH,
        issued_at: 1_000,
        valid_from: 5_000,
        valid_until: 20_000,
        retention_policy: RETENTION_POLICY,
        retention_expires: RETENTION_EXPIRES,
        signer: "node:committer".to_owned(),
        signer_key: verifying_key(11),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_verified_receipt(
    registry: &BindingRegistry,
    signer_name: &str,
    signer_seed: u8,
    recipient_key: KeyBytes,
    claim: ReceiptClaim,
    payload_digest: Digest32,
    scope: &str,
    policy_digest: Digest32,
    valid_from: u64,
    valid_until: u64,
) -> VerifiedReceipt {
    let body = ReceiptBody {
        receipt_id: [signer_seed; 32],
        claim,
        payload_digest,
        signer: signer_name.to_owned(),
        signer_key: verifying_key(signer_seed),
        recipient_key,
        scope: scope.to_owned(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = signing_key(signer_seed)
        .sign(&body.canonical_bytes())
        .to_bytes();
    verify_receipt(registry, &SignedReceipt { body, signature }, valid_from).unwrap()
}

#[test]
fn offline_replay_commitment_verify_rejects_shape_binding_tamper_and_time_bounds() {
    let registry = bound_registry();
    let committer = signing_key(11);

    // Empty recipient set fails closed.
    let empty_signed = sign_commitment(
        &base_commitment_body(RecipientSet::Exact(Vec::new())),
        &committer,
    );
    assert!(matches!(
        verify_commitment(&registry, &empty_signed, NOW),
        Err(CommitmentError::EmptyRecipients)
    ));

    // Oversized exact recipient set (> MAX_RECIPIENTS) fails closed.
    let mut oversized = Vec::with_capacity(MAX_RECIPIENTS + 1);
    for idx in 0..=MAX_RECIPIENTS {
        let mut key = [0u8; 32];
        key[..8].copy_from_slice(&(idx as u64).to_be_bytes());
        oversized.push(key);
    }
    let oversized_signed = sign_commitment(
        &base_commitment_body(RecipientSet::Exact(oversized)),
        &committer,
    );
    assert!(matches!(
        verify_commitment(&registry, &oversized_signed, NOW),
        Err(CommitmentError::TooManyRecipients { len }) if len == MAX_RECIPIENTS + 1
    ));

    // Inverted validity interval fails closed.
    let mut inverted = base_commitment_body(RecipientSet::Exact(vec![verifying_key(21)]));
    inverted.valid_from = 25_000;
    inverted.valid_until = 20_000;
    let inverted_signed = sign_commitment(&inverted, &committer);
    assert!(matches!(
        verify_commitment(&registry, &inverted_signed, 22_000),
        Err(CommitmentError::InvalidInterval)
    ));

    // Unbound signer fails closed with Binding error.
    let mut unbound = base_commitment_body(RecipientSet::Exact(vec![verifying_key(21)]));
    unbound.signer = "node:unknown".to_owned();
    unbound.signer_key = verifying_key(99);
    let unbound_signed = sign_commitment(&unbound, &signing_key(99));
    assert!(matches!(
        verify_commitment(&registry, &unbound_signed, NOW),
        Err(CommitmentError::Binding(_))
    ));

    // Valid commitment verifies at exact inclusive bounds, fails outside them.
    let valid_body = base_commitment_body(RecipientSet::Exact(vec![
        verifying_key(21),
        verifying_key(22),
    ]));
    let valid_signed = sign_commitment(&valid_body, &committer);
    assert!(verify_commitment(&registry, &valid_signed, 5_000).is_ok());
    assert!(verify_commitment(&registry, &valid_signed, 20_000).is_ok());
    assert!(matches!(
        verify_commitment(&registry, &valid_signed, 4_999),
        Err(CommitmentError::NotYetValid)
    ));
    assert!(matches!(
        verify_commitment(&registry, &valid_signed, 20_001),
        Err(CommitmentError::Expired)
    ));

    // Single-bit signature mutation fails closed.
    let mut bad_sig: SignedCommitment = valid_signed.clone();
    bad_sig.signature[0] ^= 0x01;
    assert!(matches!(
        verify_commitment(&registry, &bad_sig, NOW),
        Err(CommitmentError::BadSignature)
    ));

    // Post-signature payload_digest mutation fails closed.
    let mut tampered_body = valid_signed;
    tampered_body.body.payload_digest[31] ^= 0x80;
    assert!(matches!(
        verify_commitment(&registry, &tampered_body, NOW),
        Err(CommitmentError::BadSignature)
    ));
}

#[test]
fn offline_replay_merkle_root_commitment_rejects_forged_root_and_non_member() {
    let registry = bound_registry();
    let committer = signing_key(11);
    let alice_key = verifying_key(21);
    let carol_key = verifying_key(23);

    // Derive exact canonical single-leaf root from RecipientSet::Exact.
    let exact_root = RecipientSet::Exact(vec![alice_key]).root();
    let valid_root_set = RecipientSet::Root {
        root: exact_root,
        proof: MembershipProof {
            leaf_key: alice_key,
            path: Vec::new(),
        },
    };
    assert!(valid_root_set.contains(&alice_key));
    assert!(!valid_root_set.contains(&carol_key));

    // Flipping a single bit in the committed root must fail membership verification.
    let mut forged_root = exact_root;
    forged_root[0] ^= 0x01;
    let forged_root_set = RecipientSet::Root {
        root: forged_root,
        proof: MembershipProof {
            leaf_key: alice_key,
            path: Vec::new(),
        },
    };
    assert!(!forged_root_set.contains(&alice_key));

    // Adding a spurious sibling hash breaks the proof path.
    let padded_path_set = RecipientSet::Root {
        root: exact_root,
        proof: MembershipProof {
            leaf_key: alice_key,
            path: vec![([0xAA; 32], true)],
        },
    };
    assert!(!padded_path_set.contains(&alice_key));

    // Verified root commitment flags non-member admission for carol, consistent for alice.
    let signed = sign_commitment(&base_commitment_body(valid_root_set), &committer);
    let verified = verify_commitment(&registry, &signed, NOW).unwrap();
    let alice_receipt = make_verified_receipt(
        &registry,
        "node:alice",
        21,
        alice_key,
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    let carol_receipt = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        carol_key,
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    assert_eq!(
        evaluate_admission(&verified, &alice_receipt),
        Verdict::InsufficientEvidence(InsufficientReason::Consistent)
    );
    assert_eq!(
        evaluate_admission(&verified, &carol_receipt),
        Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
    );
}

#[test]
fn offline_replay_evaluate_admission_dimension_precedence_and_order_invariance() {
    let registry = bound_registry();
    let committer = signing_key(11);
    let signed = sign_commitment(
        &base_commitment_body(RecipientSet::Exact(vec![
            verifying_key(21),
            verifying_key(22),
        ])),
        &committer,
    );
    let commitment = verify_commitment(&registry, &signed, NOW).unwrap();

    // Non-Accepted assertion yields ClaimSemantics mismatch even for a non-member.
    let non_accepted = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::RetainedUntil { until: 30_000 },
        DIGEST,
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    assert_eq!(
        evaluate_admission(&commitment, &non_accepted),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ClaimSemantics
        ))
    );

    // Mismatched digest, scope, policy, and disjoint interval each isolate cleanly.
    let bad_digest = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::Accepted,
        [0xFF; 32],
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    assert_eq!(
        evaluate_admission(&commitment, &bad_digest),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ObjectDigest
        ))
    );

    let bad_scope = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::Accepted,
        DIGEST,
        "sync/other",
        POLICY,
        5_000,
        20_000,
    );
    assert_eq!(
        evaluate_admission(&commitment, &bad_scope),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
    );

    let bad_policy = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        [0x99; 32],
        5_000,
        20_000,
    );
    assert_eq!(
        evaluate_admission(&commitment, &bad_policy),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
    );

    let disjoint_interval = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        POLICY,
        20_001,
        30_000,
    );
    assert_eq!(
        evaluate_admission(&commitment, &disjoint_interval),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
    );

    // evaluate_receipts: empty and non-accepted-only slices produce NoCounterpart.
    assert_eq!(
        evaluate_receipts(&commitment, &[]),
        (
            Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart),
            None
        )
    );
    assert_eq!(
        evaluate_receipts(&commitment, std::slice::from_ref(&non_accepted)),
        (
            Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart),
            None
        )
    );

    // Contradiction beats Consistent regardless of offline replay slice order.
    let member_ok = make_verified_receipt(
        &registry,
        "node:alice",
        21,
        verifying_key(21),
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    let non_member = make_verified_receipt(
        &registry,
        "node:carol",
        23,
        verifying_key(23),
        ReceiptClaim::Accepted,
        DIGEST,
        SCOPE,
        POLICY,
        5_000,
        20_000,
    );
    let (v_forward, f_forward) =
        evaluate_receipts(&commitment, &[member_ok.clone(), non_member.clone()]);
    let (v_reverse, f_reverse) = evaluate_receipts(&commitment, &[non_member, member_ok]);
    assert_eq!(
        v_forward,
        Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
    );
    assert_eq!(v_forward, v_reverse);
    assert_eq!(f_forward, f_reverse);
    assert!(f_forward.is_some());
}

#[test]
fn offline_replay_evaluate_commitments_equivocation_and_canonical_order_invariance() {
    let registry = bound_registry();
    let committer = signing_key(11);

    let body_a = base_commitment_body(RecipientSet::Exact(vec![
        verifying_key(21),
        verifying_key(22),
    ]));
    let verified_a =
        verify_commitment(&registry, &sign_commitment(&body_a, &committer), NOW).unwrap();

    // Reversed recipient order produces identical canonical root -> Consistent.
    let body_reordered = base_commitment_body(RecipientSet::Exact(vec![
        verifying_key(22),
        verifying_key(21),
    ]));
    let verified_reordered = verify_commitment(
        &registry,
        &sign_commitment(&body_reordered, &committer),
        NOW,
    )
    .unwrap();
    assert_eq!(
        evaluate_commitments(&verified_a, &verified_reordered),
        (
            Verdict::InsufficientEvidence(InsufficientReason::Consistent),
            None
        )
    );

    // Different authorization isolates as MismatchDimension::Authorization.
    let mut diff_auth = body_a.clone();
    diff_auth.authorization = [0xBB; 32];
    let verified_diff_auth =
        verify_commitment(&registry, &sign_commitment(&diff_auth, &committer), NOW).unwrap();
    assert_eq!(
        evaluate_commitments(&verified_a, &verified_diff_auth),
        (
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            )),
            None
        )
    );

    // Same transfer/scope/policy/auth + overlapping interval + different payload_digest -> DivergentCommitments.
    let mut diff_digest = body_a.clone();
    diff_digest.payload_digest = [0xEE; 32];
    let verified_diff_digest =
        verify_commitment(&registry, &sign_commitment(&diff_digest, &committer), NOW).unwrap();
    let (verdict_digest, finding_digest) = evaluate_commitments(&verified_a, &verified_diff_digest);
    assert_eq!(
        verdict_digest,
        Verdict::Contradiction(ContradictionCase::DivergentCommitments)
    );
    assert!(finding_digest.is_some());

    // Same payload_digest but different recipient set -> DivergentCommitments.
    let diff_recipients = base_commitment_body(RecipientSet::Exact(vec![
        verifying_key(21),
        verifying_key(23),
    ]));
    let verified_diff_recipients = verify_commitment(
        &registry,
        &sign_commitment(&diff_recipients, &committer),
        NOW,
    )
    .unwrap();
    let (verdict_set, finding_set) = evaluate_commitments(&verified_a, &verified_diff_recipients);
    assert_eq!(
        verdict_set,
        Verdict::Contradiction(ContradictionCase::DivergentCommitments)
    );
    assert!(finding_set.is_some());
}

#[test]
fn offline_replay_counter_dedup_expiry_and_claim_publication_guards() {
    let registry = bound_registry();
    let mut counter = ContradictionCounter::new();

    let make_finding = |transfer_byte: u8, expires: u64| Contradiction {
        case: ContradictionCase::NonMemberAdmission,
        transfer_id: [transfer_byte; 32],
        payload_digest: DIGEST,
        peer: "node:committer".to_owned(),
        at: 1_000,
        retention_policy: RETENTION_POLICY,
        retention_expires: expires,
    };

    // Replaying the same finding 5 times must count as 1 distinct object.
    let f1 = make_finding(1, 10_000);
    for _ in 0..5 {
        counter.record(&f1);
    }
    assert_eq!(counter.count_attributable("node:committer", 10_000), 1);
    assert!(!counter.meets_threshold("node:committer", DEFAULT_COLLUSION_THRESHOLD, 10_000));

    // Add 2 more distinct findings to reach DEFAULT_COLLUSION_THRESHOLD (3).
    counter.record(&make_finding(2, 10_000));
    counter.record(&make_finding(3, 15_000));
    assert!(counter.meets_threshold("node:committer", DEFAULT_COLLUSION_THRESHOLD, 10_000));

    // One tick past 10_000, only the finding expiring at 15_000 remains live.
    assert_eq!(counter.count_attributable("node:committer", 10_001), 1);
    assert!(!counter.meets_threshold("node:committer", DEFAULT_COLLUSION_THRESHOLD, 10_001));
    assert_eq!(counter.prune_expired(10_001), 6);
    assert_eq!(counter.len(), 1);

    // finding_statement is domain-separated and enforces MAX_STATEMENT_BYTES.
    let stmt = finding_statement(&f1).unwrap();
    assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
    let mut oversized_peer = f1.clone();
    oversized_peer.peer = "p".repeat(MAX_STATEMENT_BYTES);
    assert!(matches!(
        finding_statement(&oversized_peer),
        Err(CommitmentError::StatementTooLarge { .. })
    ));

    // publish_finding succeeds for a bound relay author and fails closed for an unbound key.
    let mut log = ClaimLog::new();
    let event_id = publish_finding(
        &mut log,
        &registry,
        &f1,
        [0x11; 32],
        "node:relay",
        &signing_key(77),
        2_000,
    )
    .unwrap();
    let stored = log.get(&event_id).unwrap();
    assert_eq!(stored.body.kind, EventKind::Claim);
    assert_eq!(stored.body.subject, "node:committer");

    let unbound_res = publish_finding(
        &mut log,
        &registry,
        &f1,
        [0x12; 32],
        "node:unbound",
        &signing_key(99),
        2_000,
    );
    assert!(unbound_res.is_err());
}
