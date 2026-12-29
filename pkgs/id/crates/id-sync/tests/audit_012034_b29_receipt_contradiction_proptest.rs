//! Property-based audit suite for B29 receipt contradiction detection (#10266).
//!
//! Covers:
//! - Commitment signing, verification, and error boundaries (`EmptyRecipients`,
//!   `InvalidInterval`, `NotYetValid`, `Expired`, `BadSignature`).
//! - `evaluate_admission` soundness: non-member with all aligned fields triggers
//!   `Contradiction(NonMemberAdmission)`, members return `Consistent`, and any
//!   single mismatched dimension returns `InsufficientEvidence(Dimension(_))`.
//! - `evaluate_commitments` divergence vs. consistency and authorization mismatch.
//! - `ContradictionCounter` per-object deduplication, threshold checks, and
//!   retention-expiry pruning.
//! - `finding_statement` domain prefix and `publish_finding` round-trip to `ClaimLog`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
mod b19_signed_receipt;

#[path = "../src/federation/slices/b27_claim_log.rs"]
mod b27_claim_log;

#[path = "../src/federation/slices/b29_receipt_contradiction.rs"]
mod b29;

use b05_signer_binding::BindingRegistry;
use b19_signed_receipt::{
    Digest32, KeyBytes, ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt,
    verify as verify_receipt,
};
use b27_claim_log::ClaimLog;
use b29::{
    AuthorizationDigest, CommitmentBody, CommitmentError, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MismatchDimension, RecipientSet, TransferId,
    Verdict, evaluate_admission, evaluate_commitments, evaluate_receipts, finding_statement,
    publish_finding, sign_commitment, verify_commitment,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> KeyBytes {
    key(seed).verifying_key().to_bytes()
}

fn base_registry() -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    reg.bind("node:committer", vk(11)).unwrap();
    reg.bind("node:alice", vk(21)).unwrap();
    reg.bind("node:bob", vk(22)).unwrap();
    reg.bind("node:carol", vk(23)).unwrap();
    reg.bind("node:relay", vk(77)).unwrap();
    reg
}

fn make_commitment(
    transfer_id: TransferId,
    payload_digest: Digest32,
    recipients: Vec<KeyBytes>,
    scope: &str,
    policy_digest: Digest32,
    authorization: AuthorizationDigest,
    valid_from: u64,
    valid_until: u64,
    retention_expires: u64,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients: RecipientSet::Exact(recipients),
        scope: scope.to_string(),
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [0x72; 32],
        retention_expires,
        signer: "node:committer".to_string(),
        signer_key: vk(11),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_verified_receipt(
    reg: &BindingRegistry,
    seed: u8,
    signer_name: &str,
    claim: ReceiptClaim,
    payload_digest: Digest32,
    scope: &str,
    policy_digest: Digest32,
    valid_from: u64,
    valid_until: u64,
) -> VerifiedReceipt {
    let body = ReceiptBody {
        receipt_id: [seed; 32],
        claim,
        payload_digest,
        signer: signer_name.to_string(),
        signer_key: vk(seed),
        recipient_key: vk(seed),
        scope: scope.to_string(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = key(seed).sign(&body.canonical_bytes()).to_bytes();
    verify_receipt(reg, &SignedReceipt { body, signature }, valid_from).unwrap()
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn commitment_verification_enforces_interval_recipients_and_signature_integrity(
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        auth in arb_bytes32(),
        valid_from in 10u64..100_000,
        span in 1u64..100_000,
        flip in any::<u8>().prop_filter("non-zero xor", |b| *b != 0),
    ) {
        let reg = base_registry();
        let valid_until = valid_from + span;

        // Valid commitment round-trips cleanly.
        let body = make_commitment(
            transfer_id,
            payload_digest,
            vec![vk(21), vk(22)],
            "sync/default",
            policy_digest,
            auth,
            valid_from,
            valid_until,
            valid_until + 1_000,
        );
        let signed = sign_commitment(&body, &key(11));
        prop_assert!(verify_commitment(&reg, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&reg, &signed, valid_until).is_ok());

        // Time boundaries: before valid_from -> NotYetValid, after valid_until -> Expired.
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Signature tamper -> BadSignature.
        let mut tampered = signed;
        tampered.signature[0] ^= flip;
        prop_assert_eq!(
            verify_commitment(&reg, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipients -> EmptyRecipients.
        let empty_body = make_commitment(
            transfer_id,
            payload_digest,
            vec![],
            "sync/default",
            policy_digest,
            auth,
            valid_from,
            valid_until,
            valid_until + 1_000,
        );
        let empty_signed = sign_commitment(&empty_body, &key(11));
        prop_assert_eq!(
            verify_commitment(&reg, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval -> InvalidInterval.
        let inverted_body = make_commitment(
            transfer_id,
            payload_digest,
            vec![vk(21)],
            "sync/default",
            policy_digest,
            auth,
            valid_until + 1,
            valid_from,
            valid_until + 1_000,
        );
        let inverted_signed = sign_commitment(&inverted_body, &key(11));
        prop_assert_eq!(
            verify_commitment(&reg, &inverted_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );
    }

    #[test]
    fn evaluate_admission_detects_non_member_and_refuses_mismatched_dimensions(
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        auth in arb_bytes32(),
        valid_from in 10u64..100_000,
        span in 10u64..100_000,
    ) {
        let reg = base_registry();
        let valid_until = valid_from + span;

        let body = make_commitment(
            transfer_id,
            payload_digest,
            vec![vk(21), vk(22)],
            "sync/default",
            policy_digest,
            auth,
            valid_from,
            valid_until,
            valid_until + 5_000,
        );
        let verified_c = verify_commitment(&reg, &sign_commitment(&body, &key(11)), valid_from).unwrap();

        // Member (alice = seed 21) accepting -> Consistent.
        let member_r = make_verified_receipt(
            &reg,
            21,
            "node:alice",
            ReceiptClaim::Accepted,
            payload_digest,
            "sync/default",
            policy_digest,
            valid_from,
            valid_until,
        );
        prop_assert_eq!(
            evaluate_admission(&verified_c, &member_r),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        // Non-member (carol = seed 23) accepting with identical fields -> NonMemberAdmission.
        let non_member_r = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            ReceiptClaim::Accepted,
            payload_digest,
            "sync/default",
            policy_digest,
            valid_from,
            valid_until,
        );
        let verdict = evaluate_admission(&verified_c, &non_member_r);
        prop_assert!(verdict.is_contradiction());
        if let Verdict::Contradiction(case) = verdict {
            prop_assert_eq!(case, ContradictionCase::NonMemberAdmission);
            // The finding itself is carried by evaluate_receipts.
            let (receipts_verdict, finding) = evaluate_receipts(&verified_c, &[non_member_r]);
            prop_assert_eq!(receipts_verdict, verdict);
            let finding = finding.unwrap();
            prop_assert_eq!(finding.case, ContradictionCase::NonMemberAdmission);
            let stmt = finding_statement(&finding).unwrap();
            prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
        }

        // Single-dimension mismatch (different digest) -> InsufficientEvidence(Dimension(ObjectDigest)).
        let mut other_digest = payload_digest;
        other_digest[0] ^= 0xFF;
        let diff_digest_r = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            ReceiptClaim::Accepted,
            other_digest,
            "sync/default",
            policy_digest,
            valid_from,
            valid_until,
        );
        prop_assert_eq!(
            evaluate_admission(&verified_c, &diff_digest_r),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ObjectDigest
            ))
        );

        // Non-Accepted claim -> ClaimSemantics mismatch.
        let non_accept_r = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            ReceiptClaim::RetainedUntil { until: valid_until + 10 },
            payload_digest,
            "sync/default",
            policy_digest,
            valid_from,
            valid_until,
        );
        prop_assert_eq!(
            evaluate_admission(&verified_c, &non_accept_r),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );
    }

    #[test]
    fn evaluate_commitments_and_counter_dedup_prune_and_log_publish(
        transfer_a in arb_bytes32(),
        transfer_b in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        auth in arb_bytes32(),
        valid_from in 10u64..100_000,
        span in 10u64..100_000,
    ) {
        prop_assume!(transfer_a != transfer_b);
        let reg = base_registry();
        let valid_until = valid_from + span;
        let retention_expires = valid_until + 500;

        let c1_body = make_commitment(
            transfer_a,
            payload_digest,
            vec![vk(21)],
            "sync/default",
            policy_digest,
            auth,
            valid_from,
            valid_until,
            retention_expires,
        );
        let c2_body = make_commitment(
            transfer_a,
            payload_digest,
            vec![vk(21), vk(22)],
            "sync/default",
            policy_digest,
            auth,
            valid_from,
            valid_until,
            retention_expires,
        );
        let c1 = verify_commitment(&reg, &sign_commitment(&c1_body, &key(11)), valid_from).unwrap();
        let c2 = verify_commitment(&reg, &sign_commitment(&c2_body, &key(11)), valid_from).unwrap();

        // Identical commitments are Consistent; divergent recipient sets are DivergentCommitments.
        prop_assert_eq!(
            evaluate_commitments(&c1, &c1),
            (
                Verdict::InsufficientEvidence(InsufficientReason::Consistent),
                None
            )
        );
        let (div_verdict, div_finding) = evaluate_commitments(&c1, &c2);
        prop_assert!(div_verdict.is_contradiction());
        let Verdict::Contradiction(div_case) = div_verdict else {
            panic!("expected divergent commitment contradiction");
        };
        prop_assert_eq!(div_case, ContradictionCase::DivergentCommitments);
        let finding_a = div_finding.expect("contradiction finding");
        prop_assert_eq!(finding_a.case, ContradictionCase::DivergentCommitments);

        // Counter deduplicates repeat reports of the same object and expires cleanly.
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());
        counter.record(&finding_a);
        counter.record(&finding_a);
        prop_assert_eq!(counter.len(), 2);
        prop_assert_eq!(counter.count_attributable(&finding_a.peer, valid_from), 1);
        prop_assert!(counter.meets_threshold(&finding_a.peer, 1, valid_from));
        prop_assert!(!counter.meets_threshold(&finding_a.peer, 2, valid_from));

        // Second distinct transfer increments attributable count to 2.
        let mut finding_b = finding_a.clone();
        finding_b.transfer_id = transfer_b;
        counter.record(&finding_b);
        prop_assert_eq!(counter.count_attributable(&finding_a.peer, valid_from), 2);
        prop_assert!(counter.meets_threshold(&finding_a.peer, 2, retention_expires));
        prop_assert_eq!(
            counter.count_attributable(&finding_a.peer, retention_expires + 1),
            0
        );
        prop_assert_eq!(counter.prune_expired(retention_expires + 1), 3);
        prop_assert!(counter.is_empty());

        // Publish finding into ClaimLog succeeds and returns the event_id.
        let mut log = ClaimLog::new();
        let event_id = transfer_a;
        let published = publish_finding(
            &mut log,
            &reg,
            &finding_a,
            event_id,
            "node:relay",
            &key(77),
            valid_from,
        );
        prop_assert_eq!(published, Ok(event_id));
    }
}
