//! Property-based tests for `federation::slices::b29_receipt_contradiction`
//! (Refs #10266, #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: String,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    retention_policy: [u8; 32],
    retention_expires: u64,
    signer: String,
    signer_key: [u8; 32],
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope,
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy,
        retention_expires,
        signer,
        signer_key,
    }
}

proptest! {
    #[test]
    fn prop_exact_recipient_set_root_and_canonical_bytes_order_and_dup_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=12),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        signer_key in any::<[u8; 32]>(),
        probe in any::<[u8; 32]>(),
    ) {
        let mut reversed_and_duped = keys.clone();
        reversed_and_duped.reverse();
        reversed_and_duped.extend_from_slice(&keys);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed_and_duped);

        prop_assert_eq!(set_a.root(), set_b.root());
        for key in &keys {
            prop_assert!(set_a.contains(key));
            prop_assert!(set_b.contains(key));
        }
        prop_assert_eq!(set_a.contains(&probe), keys.contains(&probe));

        let body_a = make_body(
            transfer_id,
            payload_digest,
            set_a,
            "world/alpha".to_string(),
            policy_digest,
            authorization,
            100,
            200,
            retention_policy,
            500,
            "peer-a".to_string(),
            signer_key,
        );
        let body_b = make_body(
            transfer_id,
            payload_digest,
            set_b,
            "world/alpha".to_string(),
            policy_digest,
            authorization,
            100,
            200,
            retention_policy,
            500,
            "peer-a".to_string(),
            signer_key,
        );
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }

    #[test]
    fn prop_signed_commitment_verify_interval_empty_and_tamper_invariants(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        valid_from in 10u64..10_000,
        span in 0u64..5_000,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-committer", vk).is_ok());

        let valid_until = valid_from.saturating_add(span);
        let body = make_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "scope/main".to_string(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            retention_policy,
            valid_until.saturating_add(600),
            "peer-committer".to_string(),
            vk,
        );
        let signed = sign_commitment(&body, &signing);

        // Inside [valid_from, valid_until] succeeds.
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());

        // Outside interval fails with NotYetValid / Expired.
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        if let Some(after) = valid_until.checked_add(1) {
            prop_assert_eq!(
                verify_commitment(&registry, &signed, after),
                Err(CommitmentError::Expired)
            );
        }

        // Tampered signature byte fails with BadSignature.
        let mut tampered = signed.clone();
        tampered.signature[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipient set fails with EmptyRecipients.
        let mut empty_body = body.clone();
        empty_body.recipients = RecipientSet::Exact(Vec::new());
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval fails with InvalidInterval.
        let mut bad_interval = body;
        bad_interval.valid_from = valid_until.saturating_add(1);
        bad_interval.valid_until = valid_until;
        let bad_signed = sign_commitment(&bad_interval, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &bad_signed, valid_until),
            Err(CommitmentError::InvalidInterval)
        );
    }

    #[test]
    fn prop_evaluate_commitments_and_counter_dedup_prune_invariants(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        retention_expires in 100u64..10_000,
    ) {
        prop_assume!(digest_a != digest_b);

        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-a", vk).is_ok());

        let body_a = make_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![recipient]),
            "scope/1".to_string(),
            policy_digest,
            authorization,
            50,
            100,
            retention_policy,
            retention_expires,
            "peer-a".to_string(),
            vk,
        );
        let Ok(ver_a) = verify_commitment(&registry, &sign_commitment(&body_a, &signing), 75) else {
            return Err(TestCaseError::fail("expected valid commitment a"));
        };

        // Identical commitment is Consistent.
        let (same_verdict, same_finding) = evaluate_commitments(&ver_a, &ver_a);
        prop_assert_eq!(
            same_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(same_finding.is_none());

        // Different scope is MismatchDimension::Scope.
        let mut diff_scope = body_a.clone();
        diff_scope.scope = "scope/2".to_string();
        let Ok(ver_scope) = verify_commitment(&registry, &sign_commitment(&diff_scope, &signing), 75) else {
            return Err(TestCaseError::fail("expected valid scope commitment"));
        };
        let (scope_verdict, scope_finding) = evaluate_commitments(&ver_a, &ver_scope);
        prop_assert_eq!(
            scope_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );
        prop_assert!(scope_finding.is_none());

        // Matching bindings with divergent payload_digest yields DivergentCommitments.
        let mut diff_digest = body_a;
        diff_digest.payload_digest = digest_b;
        let Ok(ver_b) = verify_commitment(&registry, &sign_commitment(&diff_digest, &signing), 75) else {
            return Err(TestCaseError::fail("expected valid commitment b"));
        };
        let (div_verdict, div_finding) = evaluate_commitments(&ver_a, &ver_b);
        prop_assert_eq!(div_verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        let Some(finding) = div_finding else {
            return Err(TestCaseError::fail("expected contradiction finding"));
        };

        // Finding statement starts with domain prefix.
        let Ok(stmt) = finding_statement(&finding) else {
            return Err(TestCaseError::fail("expected valid finding statement"));
        };
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));

        // Counter deduplicates re-reports and respects retention expiry + pruning.
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());
        counter.record(&finding);
        counter.record(&finding);
        prop_assert_eq!(counter.len(), 2);
        prop_assert_eq!(counter.count_attributable("peer-a", retention_expires), 1);
        prop_assert!(counter.meets_threshold("peer-a", 1, retention_expires));
        prop_assert!(!counter.meets_threshold("peer-a", 2, retention_expires));

        let after_expiry = retention_expires.saturating_add(1);
        prop_assert_eq!(counter.count_attributable("peer-a", after_expiry), 0);
        prop_assert_eq!(counter.prune_expired(after_expiry), 2);
        prop_assert!(counter.is_empty());
    }
}
