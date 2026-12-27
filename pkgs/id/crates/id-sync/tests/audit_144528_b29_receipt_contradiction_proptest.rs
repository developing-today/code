#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::MAX_STATEMENT_BYTES;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    signer: &str,
    signer_key: [u8; 32],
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
        retention_policy: [0xAB; 32],
        retention_expires: valid_until.saturating_add(600),
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_recipient_set_exact_root_is_order_and_duplicate_invariant(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 1..16),
        probe in any::<[u8; 32]>(),
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();
        let mut doubled = keys.clone();
        doubled.extend_from_slice(&keys);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed);
        let set_c = RecipientSet::Exact(doubled);

        prop_assert_eq!(set_a.root(), set_b.root());
        prop_assert_eq!(set_a.root(), set_c.root());
        prop_assert_eq!(set_a.contains(&probe), keys.contains(&probe));

        let signer_key = [1u8; 32];
        let body_a = make_body([1; 32], [2; 32], set_a, "s", [3; 32], [4; 32], 10, 20, "alice", signer_key);
        let body_b = make_body([1; 32], [2; 32], set_b, "s", [3; 32], [4; 32], 10, 20, "alice", signer_key);
        let body_c = make_body([1; 32], [2; 32], set_c, "s", [3; 32], [4; 32], 10, 20, "alice", signer_key);
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
        prop_assert_eq!(body_a.canonical_bytes(), body_c.canonical_bytes());
    }

    #[test]
    fn prop_verify_commitment_enforces_bounds_interval_and_signature(
        signing_seed in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        valid_from in 10u64..1000u64,
        span in 0u64..500u64,
        bit_pos in 0usize..64usize,
    ) {
        let valid_until = valid_from.saturating_add(span);
        let signing = SigningKey::from_bytes(&signing_seed);
        let verifying = signing.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        registry.bind("peer-a", verifying).unwrap();

        // Valid commitment inside [valid_from, valid_until].
        let body = make_body(
            [1; 32],
            [2; 32],
            RecipientSet::Exact(vec![recipient]),
            "world/main",
            [3; 32],
            [4; 32],
            valid_from,
            valid_until,
            "peer-a",
            verifying,
        );
        let signed = sign_commitment(&body, &signing);
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());

        // NotYetValid and Expired boundaries.
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until.saturating_add(1)),
            Err(CommitmentError::Expired)
        );

        // Tampered signature rejected.
        let mut tampered = signed.clone();
        tampered.signature[bit_pos] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipients rejected.
        let empty_body = make_body(
            [1; 32],
            [2; 32],
            RecipientSet::Exact(Vec::new()),
            "world/main",
            [3; 32],
            [4; 32],
            valid_from,
            valid_until,
            "peer-a",
            verifying,
        );
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted interval rejected.
        let inv_body = make_body(
            [1; 32],
            [2; 32],
            RecipientSet::Exact(vec![recipient]),
            "world/main",
            [3; 32],
            [4; 32],
            valid_until.saturating_add(1),
            valid_from,
            "peer-a",
            verifying,
        );
        let inv_signed = sign_commitment(&inv_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &inv_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );
    }

    #[test]
    fn prop_evaluate_commitments_requires_all_dimensions_and_detects_divergence(
        signing_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        recip_a in any::<[u8; 32]>(),
        recip_b in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
    ) {
        let signing = SigningKey::from_bytes(&signing_seed);
        let verifying = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("peer-a", verifying).unwrap();

        let body_a = make_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![recip_a]),
            "scope-1",
            policy,
            auth,
            100,
            200,
            "peer-a",
            verifying,
        );
        let body_b = make_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recip_b]),
            "scope-1",
            policy,
            auth,
            150,
            250,
            "peer-a",
            verifying,
        );
        let va = verify_commitment(&registry, &sign_commitment(&body_a, &signing), 150).unwrap();
        let vb = verify_commitment(&registry, &sign_commitment(&body_b, &signing), 150).unwrap();

        let (verdict, finding) = evaluate_commitments(&va, &vb);
        if digest_a != digest_b || recip_a != recip_b {
            prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
            prop_assert!(verdict.is_contradiction());
            let f = finding.unwrap();
            prop_assert_eq!(f.case, ContradictionCase::DivergentCommitments);
            prop_assert_eq!(f.transfer_id, transfer_id);
            prop_assert_eq!(f.peer, "peer-a");
        } else {
            prop_assert_eq!(verdict, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
            prop_assert!(!verdict.is_contradiction());
            prop_assert!(finding.is_none());
        }

        // Disjoint interval -> Dimension(Interval) regardless of digest/recipient divergence.
        let body_late = make_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recip_b]),
            "scope-1",
            policy,
            auth,
            300,
            400,
            "peer-a",
            verifying,
        );
        let v_late = verify_commitment(&registry, &sign_commitment(&body_late, &signing), 350).unwrap();
        let (v_int, f_int) = evaluate_commitments(&va, &v_late);
        prop_assert_eq!(
            v_int,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
        );
        prop_assert!(f_int.is_none());

        // Different scope -> Dimension(Scope).
        let body_scope = make_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recip_b]),
            "scope-2",
            policy,
            auth,
            150,
            250,
            "peer-a",
            verifying,
        );
        let v_scope = verify_commitment(&registry, &sign_commitment(&body_scope, &signing), 150).unwrap();
        let (v_sc, f_sc) = evaluate_commitments(&va, &v_scope);
        prop_assert_eq!(
            v_sc,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );
        prop_assert!(f_sc.is_none());
    }

    #[test]
    fn prop_contradiction_counter_deduplicates_per_peer_and_excludes_expired(
        items in proptest::collection::vec((0u8..6u8, 0u8..4u8, 0u64..200u64, any::<bool>()), 0..32),
        now in 0u64..200u64,
        threshold in 0u32..8u32,
    ) {
        let mut counter = ContradictionCounter::new();
        let mut expected_live = BTreeSet::new();
        let mut expected_expired_count = 0usize;

        for (tid_b, dig_b, exp, is_alice) in &items {
            let peer = if *is_alice { "alice" } else { "bob" };
            let tid = [*tid_b; 32];
            let dig = [*dig_b; 32];
            let finding = Contradiction {
                case: ContradictionCase::DivergentCommitments,
                transfer_id: tid,
                payload_digest: dig,
                peer: peer.to_owned(),
                at: 0,
                retention_policy: [0; 32],
                retention_expires: *exp,
            };
            counter.record(&finding);
            if *is_alice && now <= *exp {
                expected_live.insert((tid, dig));
            }
            if now > *exp {
                expected_expired_count += 1;
            }
        }

        prop_assert_eq!(counter.len(), items.len());
        prop_assert_eq!(counter.is_empty(), items.is_empty());

        let expected_count = u32::try_from(expected_live.len()).unwrap();
        prop_assert_eq!(counter.count_attributable("alice", now), expected_count);
        prop_assert_eq!(counter.meets_threshold("alice", threshold, now), expected_count >= threshold);

        // Pruning expired findings removes exactly expired entries and preserves live count.
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned, expected_expired_count);
        prop_assert_eq!(counter.len(), items.len() - expected_expired_count);
        prop_assert_eq!(counter.count_attributable("alice", now), expected_count);
    }

    #[test]
    fn prop_finding_statement_domain_separated_and_bounded(
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        peer_len in 0usize..64usize,
        at in any::<u64>(),
        retention_expires in any::<u64>(),
        is_divergent in any::<bool>(),
    ) {
        let finding = Contradiction {
            case: if is_divergent {
                ContradictionCase::DivergentCommitments
            } else {
                ContradictionCase::NonMemberAdmission
            },
            transfer_id,
            payload_digest,
            peer: "p".repeat(peer_len),
            at,
            retention_policy: [0x55; 32],
            retention_expires,
        };
        let stmt = finding_statement(&finding).unwrap();
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
        prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);

        // Oversized peer triggers StatementTooLarge.
        let mut huge = finding;
        huge.peer = "p".repeat(MAX_STATEMENT_BYTES + 1);
        prop_assert!(matches!(
            finding_statement(&huge),
            Err(CommitmentError::StatementTooLarge { len }) if len > MAX_STATEMENT_BYTES
        ), "expected StatementTooLarge for oversized peer");
    }

    #[test]
    fn prop_contradiction_is_live_boundary(
        retention_expires in any::<u64>(),
        now in any::<u64>(),
    ) {
        let finding = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id: [0; 32],
            payload_digest: [0; 32],
            peer: "peer".to_owned(),
            at: 0,
            retention_policy: [0; 32],
            retention_expires,
        };
        prop_assert_eq!(finding.is_live(now), now <= retention_expires);
    }

    #[test]
    fn prop_verdict_and_error_labels_are_nonempty_snake_case(_unit in Just(())) {
        let verdicts = [
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission),
            Verdict::Contradiction(ContradictionCase::DivergentCommitments),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent),
            Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ObjectDigest)),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope)),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy)),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval)),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Authorization)),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ClaimSemantics)),
        ];
        let mut seen = BTreeSet::new();
        for v in verdicts {
            let lbl = v.label();
            prop_assert!(!lbl.is_empty());
            prop_assert!(lbl.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(seen.insert(lbl));
        }

        let errors = [
            CommitmentError::EmptyRecipients,
            CommitmentError::TooManyRecipients { len: 1025 },
            CommitmentError::InvalidInterval,
            CommitmentError::BadSignature,
            CommitmentError::NotYetValid,
            CommitmentError::Expired,
            CommitmentError::StatementTooLarge { len: 5000 },
        ];
        let mut err_seen = BTreeSet::new();
        for e in errors {
            let lbl = e.label();
            prop_assert!(!lbl.is_empty());
            prop_assert!(lbl.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(err_seen.insert(lbl));
        }
    }
}
