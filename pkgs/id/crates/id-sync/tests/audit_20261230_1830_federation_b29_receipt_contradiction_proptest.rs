//! Property-based tests for [`id_sync::federation::slices::b29_receipt_contradiction`].
//!
//! Covers [`RecipientSet`] canonical Merkle root order/duplicate invariance,
//! [`verify_commitment`] bounds and validity enforcement, [`evaluate_commitments`]
//! dimension-mismatch vs [`ContradictionCase::DivergentCommitments`],
//! [`ContradictionCounter`] deduplication/expiry/pruning, and
//! [`finding_statement`] domain separation.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_body(
    signer_key: [u8; 32],
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope: scope.to_owned(),
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [9u8; 32],
        retention_expires: valid_until.saturating_add(600),
        signer: "committer-a".to_owned(),
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn exact_recipient_set_root_is_order_and_duplicate_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();
        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);

        let set_orig = RecipientSet::Exact(keys.clone());
        let set_rev = RecipientSet::Exact(reversed);
        let set_dup = RecipientSet::Exact(duplicated);

        prop_assert_eq!(set_orig.root(), set_rev.root());
        prop_assert_eq!(set_orig.root(), set_dup.root());

        for k in &keys {
            prop_assert!(set_orig.contains(k));
        }
    }

    #[test]
    fn commitment_verification_and_divergent_evaluation_enforce_all_dimensions(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        recipient_a in any::<[u8; 32]>(),
        recipient_b in any::<[u8; 32]>(),
        policy_a in any::<[u8; 32]>(),
        auth_a in any::<[u8; 32]>(),
        valid_from in 100_u64..=5_000_u64,
        span in 10_u64..=500_u64,
    ) {
        prop_assume!(payload_a != payload_b);
        prop_assume!(recipient_a != recipient_b);

        let signing = SigningKey::from_bytes(&signer_seed);
        let signer_vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry
            .bind("committer-a", signer_vk)
            .map_err(|e| TestCaseError::fail(format!("bind failed: {e}")))?;

        let valid_until = valid_from + span;

        // Empty recipients rejected.
        let empty_body = make_body(
            signer_vk,
            transfer_id,
            payload_a,
            RecipientSet::Exact(vec![]),
            "scope-a",
            policy_a,
            auth_a,
            valid_from,
            valid_until,
        );
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval rejected.
        let inverted_body = make_body(
            signer_vk,
            transfer_id,
            payload_a,
            RecipientSet::Exact(vec![recipient_a]),
            "scope-a",
            policy_a,
            auth_a,
            valid_until + 1,
            valid_until,
        );
        let inverted_signed = sign_commitment(&inverted_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &inverted_signed, valid_until),
            Err(CommitmentError::InvalidInterval)
        );

        // Valid commitment A.
        let body_a = make_body(
            signer_vk,
            transfer_id,
            payload_a,
            RecipientSet::Exact(vec![recipient_a]),
            "scope-a",
            policy_a,
            auth_a,
            valid_from,
            valid_until,
        );
        let signed_a = sign_commitment(&body_a, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &signed_a, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed_a, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        let mut bad_sig = signed_a.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );

        let verified_a = verify_commitment(&registry, &signed_a, valid_from)
            .map_err(|e| TestCaseError::fail(format!("verify_a failed: {e}")))?;

        // Identical commitment is Consistent.
        let (same_verdict, same_finding) = evaluate_commitments(&verified_a, &verified_a);
        prop_assert_eq!(
            same_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(same_finding.is_none());
        prop_assert!(!same_verdict.is_contradiction());

        // Different scope is Dimension(Scope), never a contradiction.
        let body_scope = make_body(
            signer_vk,
            transfer_id,
            payload_b,
            RecipientSet::Exact(vec![recipient_b]),
            "scope-other",
            policy_a,
            auth_a,
            valid_from,
            valid_until,
        );
        let verified_scope = verify_commitment(&registry, &sign_commitment(&body_scope, &signing), valid_from)
            .map_err(|e| TestCaseError::fail(format!("verify_scope failed: {e}")))?;
        let (scope_verdict, scope_finding) = evaluate_commitments(&verified_a, &verified_scope);
        prop_assert_eq!(
            scope_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );
        prop_assert!(scope_finding.is_none());

        // Same transfer/scope/policy/auth/overlapping interval with different payload_digest
        // yields Contradiction(DivergentCommitments).
        let body_div = make_body(
            signer_vk,
            transfer_id,
            payload_b,
            RecipientSet::Exact(vec![recipient_a]),
            "scope-a",
            policy_a,
            auth_a,
            valid_from,
            valid_until,
        );
        let verified_div = verify_commitment(&registry, &sign_commitment(&body_div, &signing), valid_from)
            .map_err(|e| TestCaseError::fail(format!("verify_div failed: {e}")))?;
        let (div_verdict, div_finding) = evaluate_commitments(&verified_a, &verified_div);
        prop_assert_eq!(
            div_verdict,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(div_verdict.is_contradiction());
        let Some(finding) = div_finding else {
            return Err(TestCaseError::fail("expected contradiction finding"));
        };
        prop_assert!(finding.is_live(finding.retention_expires));
        prop_assert!(!finding.is_live(finding.retention_expires.saturating_add(1)));

        let stmt = finding_statement(&finding)
            .map_err(|e| TestCaseError::fail(format!("finding_statement failed: {e}")))?;
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
    }

    #[test]
    fn contradiction_counter_deduplicates_per_object_and_prunes_expired(
        objects in prop::collection::btree_set((any::<[u8; 32]>(), any::<[u8; 32]>()), 1..=5),
        base_expiry in 100_u64..=1_000_u64,
        repeats in 1_usize..=3_usize,
    ) {
        let mut counter = ContradictionCounter::new();
        for (idx, (transfer_id, payload_digest)) in objects.iter().enumerate() {
            let offset = u64::try_from(idx)
                .map_err(|_| TestCaseError::fail("index overflow"))?
                .saturating_mul(10);
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *transfer_id,
                payload_digest: *payload_digest,
                peer: "peer-x".to_owned(),
                at: 10,
                retention_policy: [1u8; 32],
                retention_expires: base_expiry.saturating_add(offset),
            };
            for _ in 0..repeats {
                counter.record(&finding);
            }
        }

        let distinct = u32::try_from(objects.len())
            .map_err(|_| TestCaseError::fail("len overflow"))?;
        prop_assert_eq!(counter.len(), objects.len() * repeats);
        prop_assert_eq!(counter.count_attributable("peer-x", base_expiry), distinct);
        prop_assert_eq!(counter.count_attributable("peer-other", base_expiry), 0);
        prop_assert!(counter.meets_threshold("peer-x", distinct, base_expiry));
        prop_assert!(!counter.meets_threshold("peer-x", distinct + 1, base_expiry));

        let far_future = base_expiry.saturating_add(10_000);
        prop_assert_eq!(counter.count_attributable("peer-x", far_future), 0);
        let pruned = counter.prune_expired(far_future);
        prop_assert_eq!(pruned, objects.len() * repeats);
        prop_assert!(counter.is_empty());
    }
}
