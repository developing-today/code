//! Property-based tests for `b29_receipt_contradiction` recipient-set roots,
//! commitment canonicalization, contradiction counter expiry/dedup, and
//! finding statement bounds (`Refs #10266`).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, FINDING_STATEMENT_DOMAIN, InsufficientReason, MembershipProof,
    MismatchDimension, RecipientSet, Verdict, finding_statement, sign_commitment,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn prop_recipient_set_root_is_order_and_duplicate_independent(
        mut keys in prop::collection::vec(arb_bytes32(), 0..=16),
        probe in arb_bytes32(),
    ) {
        let forward = RecipientSet::Exact(keys.clone());
        keys.reverse();
        let reversed = RecipientSet::Exact(keys.clone());
        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);
        let with_dups = RecipientSet::Exact(duplicated);

        prop_assert_eq!(forward.root(), reversed.root());
        prop_assert_eq!(forward.root(), with_dups.root());
        prop_assert_eq!(forward.contains(&probe), keys.contains(&probe));

        if keys.is_empty() {
            prop_assert_eq!(forward.root(), [0u8; 32]);
        }
    }

    #[test]
    fn prop_single_leaf_merkle_proof_roundtrip(
        member in arb_bytes32(),
        non_member in arb_bytes32(),
    ) {
        prop_assume!(member != non_member);
        let exact = RecipientSet::Exact(vec![member]);
        let root = exact.root();
        let via_root = RecipientSet::Root {
            root,
            proof: MembershipProof {
                leaf_key: member,
                path: Vec::new(),
            },
        };
        prop_assert_eq!(via_root.root(), root);
        prop_assert!(via_root.contains(&member));
        prop_assert!(!via_root.contains(&non_member));
    }

    #[test]
    fn prop_commitment_canonical_bytes_domain_separated_and_signable(
        signer_seed in arb_bytes32(),
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        policy_digest in arb_bytes32(),
        authorization in arb_bytes32(),
        retention_policy in arb_bytes32(),
        recipients in prop::collection::vec(arb_bytes32(), 1..=8),
        scope in "[a-z0-9_/-]{1,24}",
        signer in "[a-z0-9_-]{1,24}",
        issued_at in 0u64..=10_000u64,
        span in 1u64..=10_000u64,
    ) {
        let signing = SigningKey::from_bytes(&signer_seed);
        let signer_key = signing.verifying_key().to_bytes();
        let body = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: RecipientSet::Exact(recipients),
            scope,
            policy_digest,
            authorization,
            issued_at,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(span),
            retention_policy,
            retention_expires: issued_at.saturating_add(span).saturating_add(60),
            signer,
            signer_key,
        };

        let bytes_a = body.canonical_bytes();
        let bytes_b = body.canonical_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);
        prop_assert!(bytes_a.starts_with(COMMITMENT_DOMAIN));

        let signed = sign_commitment(&body, &signing);
        prop_assert_eq!(signed.body, body);
        prop_assert_eq!(signed.signature.len(), 64);
    }

    #[test]
    fn prop_contradiction_counter_dedup_threshold_and_prune_boundaries(
        t1 in arb_bytes32(),
        t2 in arb_bytes32(),
        p1 in arb_bytes32(),
        p2 in arb_bytes32(),
        ret_policy in arb_bytes32(),
        peer in "[a-z0-9_-]{1,16}",
        other_peer in "[a-z0-9_-]{1,16}",
        exp1 in 10u64..=5_000u64,
        exp2 in 5_001u64..=10_000u64,
    ) {
        prop_assume!(peer != other_peer);
        prop_assume!((t1, p1) != (t2, p2));

        let f1 = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id: t1,
            payload_digest: p1,
            peer: peer.clone(),
            at: 1,
            retention_policy: ret_policy,
            retention_expires: exp1,
        };
        let f2 = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id: t2,
            payload_digest: p2,
            peer: peer.clone(),
            at: 2,
            retention_policy: ret_policy,
            retention_expires: exp2,
        };

        prop_assert!(f1.is_live(exp1));
        prop_assert!(!f1.is_live(exp1.saturating_add(1)));

        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        // Recording f1 twice counts once for attributable objects.
        counter.record(&f1);
        counter.record(&f1);
        counter.record(&f2);
        prop_assert_eq!(counter.len(), 3);
        prop_assert_eq!(counter.count_attributable(&peer, exp1), 2);
        prop_assert!(counter.meets_threshold(&peer, 2, exp1));
        prop_assert!(!counter.meets_threshold(&peer, 3, exp1));
        prop_assert_eq!(counter.count_attributable(&other_peer, exp1), 0);

        // At exp1 + 1, both copies of f1 are pruned and only f2 remains.
        let mid = exp1.saturating_add(1);
        prop_assert_eq!(counter.prune_expired(mid), 2);
        prop_assert_eq!(counter.len(), 1);
        prop_assert_eq!(counter.count_attributable(&peer, mid), 1);

        // At exp2 + 1, counter empties.
        prop_assert_eq!(counter.prune_expired(exp2.saturating_add(1)), 1);
        prop_assert!(counter.is_empty());
    }

    #[test]
    fn prop_finding_statement_domain_separated_and_rejects_oversized_peer(
        transfer_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        retention_policy in arb_bytes32(),
        peer in "[a-z0-9_-]{1,32}",
        at in 0u64..=10_000u64,
        retention_expires in 0u64..=20_000u64,
        is_divergent in any::<bool>(),
    ) {
        let case = if is_divergent {
            ContradictionCase::DivergentCommitments
        } else {
            ContradictionCase::NonMemberAdmission
        };
        let finding = Contradiction {
            case,
            transfer_id,
            payload_digest,
            peer,
            at,
            retention_policy,
            retention_expires,
        };
        let Ok(stmt) = finding_statement(&finding) else {
            prop_assert!(false, "normal peer name must fit statement bound");
            unreachable!();
        };
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));

        let oversized = Contradiction {
            peer: "p".repeat(65_536),
            ..finding
        };
        prop_assert!(matches!(
            finding_statement(&oversized),
            Err(CommitmentError::StatementTooLarge { .. })
        ), "expected StatementTooLarge");
    }

    #[test]
    fn prop_verdict_and_error_labels_are_stable_lowercase(is_divergent in any::<bool>()) {
        let case = if is_divergent {
            ContradictionCase::DivergentCommitments
        } else {
            ContradictionCase::NonMemberAdmission
        };
        let verdict = Verdict::Contradiction(case);
        prop_assert!(verdict.is_contradiction());
        prop_assert_eq!(verdict.label(), case.label());
        prop_assert!(!verdict.label().is_empty());

        for dim in [
            MismatchDimension::ObjectDigest,
            MismatchDimension::Scope,
            MismatchDimension::Policy,
            MismatchDimension::Interval,
            MismatchDimension::Authorization,
            MismatchDimension::ClaimSemantics,
        ] {
            let v = Verdict::InsufficientEvidence(InsufficientReason::Dimension(dim));
            prop_assert!(!v.is_contradiction());
            prop_assert_eq!(v.label(), dim.label());
            prop_assert!(v.label().bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
