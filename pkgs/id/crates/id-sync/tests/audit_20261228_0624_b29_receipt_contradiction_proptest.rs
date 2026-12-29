//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`:
//! `RecipientSet::Exact` canonical Merkle roots, `verify_commitment` error
//! paths, `evaluate_commitments` divergence vs. consistency and dimension
//! mismatches, and `ContradictionCounter` liveness, threshold, and pruning.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, DEFAULT_COLLUSION_THRESHOLD, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MAX_RECIPIENTS, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_body(
    signer: &str,
    signer_key: [u8; 32],
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    valid_from: u64,
    valid_until: u64,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope: scope.to_owned(),
        policy_digest: [0x11_u8; 32],
        authorization: [0x22_u8; 32],
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [0x33_u8; 32],
        retention_expires: valid_until.saturating_add(1_000),
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn recipient_set_exact_root_is_order_and_duplicate_independent(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        probe in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(COMMITMENT_DOMAIN, b"id-sync/b29-commitment/v1");
        prop_assert_eq!(FINDING_STATEMENT_DOMAIN, b"id-sync/b29-finding/v1");
        prop_assert!(MAX_RECIPIENTS >= 16);
        prop_assert!(DEFAULT_COLLUSION_THRESHOLD >= 1);

        let set_a = RecipientSet::Exact(keys.clone());
        let mut reversed_and_duped = keys.clone();
        reversed_and_duped.reverse();
        if let Some(&first) = keys.first() {
            reversed_and_duped.push(first);
        }
        let set_b = RecipientSet::Exact(reversed_and_duped);

        prop_assert_eq!(set_a.root(), set_b.root());
        for k in &keys {
            prop_assert!(set_a.contains(k));
            prop_assert!(set_b.contains(k));
        }
        prop_assert_eq!(set_a.contains(&probe), keys.contains(&probe));
    }

    #[test]
    fn verify_commitment_enforces_recipients_interval_binding_sig_and_window(
        seed in 1_u8..=250_u8,
        valid_from in 10_u64..=50_000_u64,
        span in 0_u64..=5_000_u64,
        sig_idx in 0_usize..64_usize,
        sig_mask in 1_u8..=255_u8,
    ) {
        let valid_until = valid_from.saturating_add(span);
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        if let Err(err) = registry.bind("alice", vk) {
            return Err(TestCaseError::fail(format!("bind failed: {err:?}")));
        }

        // Empty recipients -> EmptyRecipients.
        let empty_body = make_body(
            "alice",
            vk,
            [1_u8; 32],
            [2_u8; 32],
            RecipientSet::Exact(Vec::new()),
            "scope/a",
            valid_from,
            valid_until,
        );
        let empty_signed = sign_commitment(&empty_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval -> InvalidInterval.
        let inv_body = make_body(
            "alice",
            vk,
            [1_u8; 32],
            [2_u8; 32],
            RecipientSet::Exact(vec![[9_u8; 32]]),
            "scope/a",
            valid_from.saturating_add(5),
            valid_from.saturating_add(4),
        );
        let inv_signed = sign_commitment(&inv_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &inv_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Valid commitment.
        let body = make_body(
            "alice",
            vk,
            [1_u8; 32],
            [2_u8; 32],
            RecipientSet::Exact(vec![[9_u8; 32]]),
            "scope/a",
            valid_from,
            valid_until,
        );
        let signed = sign_commitment(&body, &sk);
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());

        // Unbound registry -> Binding error.
        let empty_reg = BindingRegistry::new();
        prop_assert!(matches!(
            verify_commitment(&empty_reg, &signed, valid_from),
            Err(CommitmentError::Binding(_))
        ));

        // Tampered signature -> BadSignature.
        let mut tampered = signed.clone();
        if let Some(byte) = tampered.signature.get_mut(sig_idx) {
            *byte ^= sig_mask;
        }
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Outside validity window -> NotYetValid / Expired.
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from.saturating_sub(1)),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until.saturating_add(1)),
            Err(CommitmentError::Expired)
        );
    }

    #[test]
    fn evaluate_commitments_distinguishes_consistency_divergence_and_mismatch(
        seed in 1_u8..=250_u8,
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        xor_mask in 1_u8..=255_u8,
    ) {
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        if let Err(err) = registry.bind("alice", vk) {
            return Err(TestCaseError::fail(format!("bind failed: {err:?}")));
        }

        let base = make_body(
            "alice",
            vk,
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![[10_u8; 32]]),
            "scope/main",
            100,
            500,
        );
        let v_base = match verify_commitment(&registry, &sign_commitment(&base, &sk), 200) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify base failed: {err:?}"))),
        };

        // Identical commitment -> Consistent.
        let verdict_same = evaluate_commitments(&v_base, &v_base);
        prop_assert_eq!(
            verdict_same.0,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(verdict_same.1.is_none());
        prop_assert!(!verdict_same.0.is_contradiction());

        // Different payload_digest under same transfer & bindings -> DivergentCommitments.
        let mut div_body = base.clone();
        div_body.payload_digest[0] ^= xor_mask;
        let v_div = match verify_commitment(&registry, &sign_commitment(&div_body, &sk), 200) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify div failed: {err:?}"))),
        };
        let verdict_div = evaluate_commitments(&v_base, &v_div);
        prop_assert_eq!(
            verdict_div.0,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert_eq!(
            verdict_div.1,
            Some(Contradiction {
                case: ContradictionCase::DivergentCommitments,
                transfer_id,
                payload_digest: digest_a,
                peer: "alice".to_owned(),
                at: 100,
                retention_policy: [0x33_u8; 32],
                retention_expires: 1_500,
            })
        );
        prop_assert!(verdict_div.0.is_contradiction());

        // Different scope -> InsufficientEvidence(Dimension(Scope)).
        let mut scope_body = base;
        scope_body.scope = "scope/other".to_owned();
        let v_scope = match verify_commitment(&registry, &sign_commitment(&scope_body, &sk), 200) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify scope failed: {err:?}"))),
        };
        prop_assert_eq!(
            evaluate_commitments(&v_base, &v_scope),
            (
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope)),
                None
            )
        );
    }

    #[test]
    fn contradiction_counter_tracks_liveness_thresholds_and_pruning(
        expiries in prop::collection::vec(100_u64..=1_000_u64, 1..=8),
        now in 100_u64..=1_000_u64,
        threshold in 1_u32..=6_u32,
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let mut expected_live = 0_u32;
        for (idx, exp) in expiries.iter().copied().enumerate() {
            let tid = [u8::try_from(idx.saturating_add(1)).unwrap_or(1); 32];
            let finding = Contradiction {
                case: ContradictionCase::DivergentCommitments,
                transfer_id: tid,
                payload_digest: tid,
                peer: "peer-a".to_owned(),
                at: 50,
                retention_policy: [1_u8; 32],
                retention_expires: exp,
            };
            prop_assert_eq!(finding.is_live(now), now <= exp);
            if finding.is_live(now) {
                expected_live = expected_live.saturating_add(1);
            }
            let stmt = match finding_statement(&finding) {
                Ok(s) => s,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "finding_statement failed: {err:?}"
                    )));
                }
            };
            prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
            counter.record(&finding);
        }

        prop_assert_eq!(counter.len(), expiries.len());
        prop_assert_eq!(counter.count_attributable("peer-a", now), expected_live);
        prop_assert_eq!(
            counter.meets_threshold("peer-a", threshold, now),
            expected_live >= threshold
        );

        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned + usize::try_from(expected_live).unwrap_or(0), expiries.len());
        prop_assert_eq!(counter.len(), usize::try_from(expected_live).unwrap_or(0));
    }
}
