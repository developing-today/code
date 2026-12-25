//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet::Exact` permutation/dedup root invariance, `CommitmentBody`
//! canonical byte invariance, `verify_commitment` bounds and error paths,
//! `evaluate_admission` / `evaluate_receipts` / `evaluate_commitments` dimension
//! matching vs contradiction detection, `ContradictionCounter` deduplication and
//! retention expiry boundaries, and `finding_statement` / `publish_finding` public-log
//! integration.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Digest32, KeyBytes, ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt,
    verify as verify_receipt,
};
use id_sync::federation::slices::b27_claim_log::ClaimLog;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MismatchDimension, RecipientSet, Verdict, evaluate_admission,
    evaluate_commitments, evaluate_receipts, finding_statement, publish_finding, sign_commitment,
    verify_commitment,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> KeyBytes {
    key(seed).verifying_key().to_bytes()
}

fn make_registry() -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    reg.bind("node:committer", vk(11)).unwrap();
    reg.bind("node:alice", vk(21)).unwrap();
    reg.bind("node:bob", vk(22)).unwrap();
    reg.bind("node:carol", vk(23)).unwrap();
    reg.bind("node:relay", vk(77)).unwrap();
    reg
}

fn base_commitment(recipients: RecipientSet, valid_from: u64, valid_until: u64) -> CommitmentBody {
    CommitmentBody {
        transfer_id: [0x54; 32],
        payload_digest: [0xD1; 32],
        recipients,
        scope: "sync/default".to_owned(),
        policy_digest: [0x50; 32],
        authorization: [0xA0; 32],
        issued_at: 1_000,
        valid_from,
        valid_until,
        retention_policy: [0x72; 32],
        retention_expires: 50_000,
        signer: "node:committer".to_owned(),
        signer_key: vk(11),
    }
}

fn make_verified_receipt(
    reg: &BindingRegistry,
    signer_seed: u8,
    signer_name: &str,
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
        signer_key: vk(signer_seed),
        recipient_key,
        scope: scope.to_owned(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = key(signer_seed).sign(&body.canonical_bytes()).to_bytes();
    verify_receipt(reg, &SignedReceipt { body, signature }, valid_from).unwrap()
}

proptest! {
    /// `RecipientSet::Exact` Merkle root, membership, and `CommitmentBody::canonical_bytes`
    /// are invariant to recipient key ordering and duplicates.
    #[test]
    fn exact_recipient_set_is_order_and_duplicate_invariant(
        seeds in prop::collection::vec(1u8..=40u8, 1..12),
        query_seed in 1u8..=50u8,
    ) {
        let keys: Vec<KeyBytes> = seeds.iter().map(|&s| vk(s)).collect();
        let mut reversed_and_duped = keys.clone();
        reversed_and_duped.reverse();
        reversed_and_duped.extend(keys.iter().copied());

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed_and_duped);

        prop_assert_eq!(set_a.root(), set_b.root());
        let qk = vk(query_seed);
        prop_assert_eq!(set_a.contains(&qk), set_b.contains(&qk));
        prop_assert_eq!(set_a.contains(&qk), keys.contains(&qk));

        let body_a = base_commitment(set_a, 100, 500);
        let body_b = base_commitment(set_b, 100, 500);
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }

    /// `verify_commitment` enforces non-empty recipients, valid interval ordering,
    /// signature integrity, and `[valid_from, valid_until]` inclusive time boundaries.
    #[test]
    fn verify_commitment_boundaries_and_errors(
        valid_from in 10u64..5_000u64,
        span in 0u64..5_000u64,
    ) {
        let reg = make_registry();
        let valid_until = valid_from + span;

        // Valid commitment passes at both endpoints.
        let body = base_commitment(RecipientSet::Exact(vec![vk(21), vk(22)]), valid_from, valid_until);
        let signed = sign_commitment(&body, &key(11));
        prop_assert!(verify_commitment(&reg, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&reg, &signed, valid_until).is_ok());

        // Outside validity interval fails with NotYetValid / Expired.
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&reg, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Corrupted signature fails with BadSignature.
        let mut bad_sig = signed;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&reg, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipients fails with EmptyRecipients.
        let empty = sign_commitment(
            &base_commitment(RecipientSet::Exact(Vec::new()), valid_from, valid_until),
            &key(11),
        );
        prop_assert_eq!(
            verify_commitment(&reg, &empty, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval fails with InvalidInterval.
        let inverted = sign_commitment(
            &base_commitment(RecipientSet::Exact(vec![vk(21)]), valid_until + 1, valid_from),
            &key(11),
        );
        prop_assert_eq!(
            verify_commitment(&reg, &inverted, valid_from),
            Err(CommitmentError::InvalidInterval)
        );
    }

    /// `evaluate_admission` and `evaluate_receipts` report `NonMemberAdmission` only
    /// when all binding dimensions align for an `Accepted` receipt of a non-member key;
    /// any single mismatched dimension yields `InsufficientEvidence(Dimension(_))`.
    #[test]
    fn admission_evaluation_dimensions_and_non_member_contradiction(
        c_from in 100u64..1_000u64,
        c_span in 10u64..500u64,
        alt_digest in any::<[u8; 32]>(),
        alt_policy in any::<[u8; 32]>(),
    ) {
        let reg = make_registry();
        let c_until = c_from + c_span;
        let body = base_commitment(RecipientSet::Exact(vec![vk(21), vk(22)]), c_from, c_until);
        let vc = verify_commitment(&reg, &sign_commitment(&body, &key(11)), c_from).unwrap();

        // Empty receipt list => NoCounterpart.
        let (v_empty, f_empty) = evaluate_receipts(&vc, &[]);
        prop_assert_eq!(v_empty, Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart));
        prop_assert!(f_empty.is_none());

        // Member receipt (alice = 21) => Consistent.
        let r_member = make_verified_receipt(
            &reg,
            21,
            "node:alice",
            vk(21),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            c_from,
            c_until,
        );
        prop_assert_eq!(
            evaluate_admission(&vc, &r_member),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        // Non-member receipt (carol = 23) with all dimensions matching => Contradiction.
        let r_non_member = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            vk(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            c_from,
            c_until,
        );
        prop_assert_eq!(
            evaluate_admission(&vc, &r_non_member),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // Non-Accepted receipt for non-member => ClaimSemantics mismatch.
        let r_other_claim = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            vk(23),
            ReceiptClaim::RetainedUntil { until: c_until + 100 },
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            c_from,
            c_until,
        );
        prop_assert_eq!(
            evaluate_admission(&vc, &r_other_claim),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ClaimSemantics))
        );

        // Disjoint validity interval => Interval mismatch.
        let r_disjoint = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            vk(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            &body.scope,
            body.policy_digest,
            c_until + 1,
            c_until + 50,
        );
        prop_assert_eq!(
            evaluate_admission(&vc, &r_disjoint),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
        );

        // Different scope => Scope mismatch.
        let r_scope = make_verified_receipt(
            &reg,
            23,
            "node:carol",
            vk(23),
            ReceiptClaim::Accepted,
            body.payload_digest,
            "sync/other",
            body.policy_digest,
            c_from,
            c_until,
        );
        prop_assert_eq!(
            evaluate_admission(&vc, &r_scope),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        if alt_digest != body.payload_digest {
            let r_dig = make_verified_receipt(
                &reg,
                23,
                "node:carol",
                vk(23),
                ReceiptClaim::Accepted,
                alt_digest,
                &body.scope,
                body.policy_digest,
                c_from,
                c_until,
            );
            prop_assert_eq!(
                evaluate_admission(&vc, &r_dig),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ObjectDigest))
            );
        }

        if alt_policy != body.policy_digest {
            let r_pol = make_verified_receipt(
                &reg,
                23,
                "node:carol",
                vk(23),
                ReceiptClaim::Accepted,
                body.payload_digest,
                &body.scope,
                alt_policy,
                c_from,
                c_until,
            );
            prop_assert_eq!(
                evaluate_admission(&vc, &r_pol),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
            );
        }

        // Contradiction beats consistency in evaluate_receipts and publishes cleanly to ClaimLog.
        let (v_batch, finding_opt) = evaluate_receipts(&vc, &[r_member, r_non_member]);
        prop_assert_eq!(v_batch, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        let finding = finding_opt.unwrap();
        prop_assert!(finding_statement(&finding).is_ok());

        let mut log = ClaimLog::new();
        let published_id = publish_finding(
            &mut log,
            &reg,
            &finding,
            [0xEE; 32],
            "node:relay",
            &key(77),
            c_from,
        );
        prop_assert!(published_id.is_ok());
    }

    /// `evaluate_commitments` distinguishes identical commitments (`Consistent`) from
    /// divergent payload digests or recipient sets (`DivergentCommitments`), and
    /// `ContradictionCounter` deduplicates re-reports and excludes expired findings.
    #[test]
    fn commitment_divergence_and_counter_dedup_expiry(
        items in prop::collection::vec((0u8..6u8, 0u8..4u8, 100u64..500u64), 0..20),
        now in 0u64..600u64,
        threshold in 1u32..5u32,
    ) {
        let reg = make_registry();
        let b1 = base_commitment(RecipientSet::Exact(vec![vk(21)]), 100, 500);
        let vc1 = verify_commitment(&reg, &sign_commitment(&b1, &key(11)), 200).unwrap();

        let (v_same, f_same) = evaluate_commitments(&vc1, &vc1);
        prop_assert_eq!(v_same, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(f_same.is_none());

        let b2 = base_commitment(RecipientSet::Exact(vec![vk(22)]), 100, 500);
        let vc2 = verify_commitment(&reg, &sign_commitment(&b2, &key(11)), 200).unwrap();
        let (v_div, f_div) = evaluate_commitments(&vc1, &vc2);
        prop_assert_eq!(v_div, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(f_div.is_some());

        let mut counter = ContradictionCounter::new();
        let mut expected_live = std::collections::BTreeSet::new();

        for (t_byte, d_byte, exp) in items {
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: [t_byte; 32],
                payload_digest: [d_byte; 32],
                peer: "node:committer".to_owned(),
                at: 50,
                retention_policy: [0x72; 32],
                retention_expires: exp,
            };
            prop_assert_eq!(finding.is_live(now), now <= exp);
            // Record twice to verify deduplication.
            counter.record(&finding);
            counter.record(&finding);
            if now <= exp {
                expected_live.insert(([t_byte; 32], [d_byte; 32]));
            }
        }

        let count = counter.count_attributable("node:committer", now);
        prop_assert_eq!(count, expected_live.len() as u32);
        prop_assert_eq!(
            counter.meets_threshold("node:committer", threshold, now),
            count >= threshold
        );
        prop_assert_eq!(counter.count_attributable("node:other", now), 0);
    }
}
