//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet` Merkle root and `MembershipProof` soundness,
//! `verify_commitment` shape/binding/signature/interval enforcement,
//! `evaluate_commitments` dimension-mismatch and divergence invariants,
//! `ContradictionCounter` deduplication, expiry, threshold, and pruning, and
//! `finding_statement` framing and size-bound checks (Refs #10266, Refs #9110).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::MAX_STATEMENT_BYTES;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MembershipProof, MismatchDimension, RecipientSet,
    Verdict, evaluate_commitments, finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn leaf_hash_spec(key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([0x00]);
    hasher.update(key);
    hasher.finalize().into()
}

#[allow(clippy::too_many_arguments)]
fn build_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    retention_policy: [u8; 32],
    retention_expires: u64,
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
        retention_policy,
        retention_expires,
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    /// `RecipientSet::Exact` Merkle root is invariant under order and duplicates,
    /// and a 2-leaf `RecipientSet::Root` inclusion proof verifies against the exact
    /// root while rejecting a flipped sibling hash or wrong leaf key.
    #[test]
    fn prop_recipient_set_merkle_root_and_membership_proof_soundness(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        prop_assume!(k1 != k2 && other != k1 && other != k2);
        let (lo, hi) = if k1 < k2 { (k1, k2) } else { (k2, k1) };

        let exact_ab = RecipientSet::Exact(vec![lo, hi]);
        let exact_ba_dup = RecipientSet::Exact(vec![hi, lo, hi, lo]);
        let root = exact_ab.root();
        prop_assert_eq!(root, exact_ba_dup.root());
        prop_assert!(exact_ab.contains(&lo));
        prop_assert!(exact_ab.contains(&hi));
        prop_assert!(!exact_ab.contains(&other));

        let proof_lo = MembershipProof {
            leaf_key: lo,
            path: vec![(leaf_hash_spec(&hi), false)],
        };
        let root_set_lo = RecipientSet::Root {
            root,
            proof: proof_lo.clone(),
        };
        prop_assert_eq!(root_set_lo.root(), root);
        prop_assert!(root_set_lo.contains(&lo));
        prop_assert!(!root_set_lo.contains(&hi));

        let proof_hi = MembershipProof {
            leaf_key: hi,
            path: vec![(leaf_hash_spec(&lo), true)],
        };
        let root_set_hi = RecipientSet::Root {
            root,
            proof: proof_hi,
        };
        prop_assert!(root_set_hi.contains(&hi));

        let mut bad_sibling = leaf_hash_spec(&hi);
        bad_sibling[0] ^= 0x01;
        let forged_set = RecipientSet::Root {
            root,
            proof: MembershipProof {
                leaf_key: lo,
                path: vec![(bad_sibling, false)],
            },
        };
        prop_assert!(!forged_set.contains(&lo));
    }

    /// `verify_commitment` rejects empty recipient sets, inverted intervals, unbound
    /// signers, tampered signatures, and timestamps outside `[valid_from, valid_until]`.
    #[test]
    fn prop_verify_commitment_bounds_binding_signature_and_interval(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        valid_from in 10u64..10_000u64,
        span in 1u64..5_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let valid_until = valid_from.saturating_add(span);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-committer", vk).is_ok());

        // Empty recipients -> EmptyRecipients
        let empty_body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(Vec::new()),
            "world/s1",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            retention_policy,
            valid_until + 600,
            "peer-committer",
            vk,
        );
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );
        prop_assert_eq!(CommitmentError::EmptyRecipients.label(), "empty_recipients");

        // Inverted interval -> InvalidInterval
        let inv_body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "world/s1",
            policy_digest,
            authorization,
            valid_until,
            valid_from,
            retention_policy,
            valid_until + 600,
            "peer-committer",
            vk,
        );
        let inv_signed = sign_commitment(&inv_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &inv_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Valid commitment
        let body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            "world/s1",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            retention_policy,
            valid_until + 600,
            "peer-committer",
            vk,
        );
        let signed = sign_commitment(&body, &signing);
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Unbound signer -> Binding(_)
        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify_commitment(&empty_registry, &signed, valid_from),
            Err(CommitmentError::Binding(_))
        ));

        // Signature bit-flip -> BadSignature
        let mut tampered = signed;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );
        prop_assert!(!CommitmentError::BadSignature.to_string().is_empty());
    }

    /// `evaluate_commitments` requires matching transfer, scope, policy, authorization,
    /// and overlapping intervals before reporting `DivergentCommitments`; identical
    /// commitments return `Consistent`.
    #[test]
    fn prop_evaluate_commitments_dimension_precedence_and_divergence(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        rec_a in any::<[u8; 32]>(),
        rec_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(digest_a != digest_b && rec_a != rec_b);
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-a", vk).is_ok());

        let base_body = build_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![rec_a]),
            "scope/one",
            policy_digest,
            authorization,
            100,
            200,
            retention_policy,
            800,
            "peer-a",
            vk,
        );
        let v_base = verify_commitment(&registry, &sign_commitment(&base_body, &signing), 150);
        prop_assert!(v_base.is_ok());

        if let Ok(v1) = v_base {
            // Identical -> Consistent
            let (verdict, finding) = evaluate_commitments(&v1, &v1);
            prop_assert_eq!(verdict, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
            prop_assert!(!verdict.is_contradiction());
            prop_assert!(finding.is_none());

            // Different scope -> Dimension(Scope)
            let mut diff_scope = base_body.clone();
            diff_scope.scope = "scope/two".to_owned();
            if let Ok(v_scope) = verify_commitment(&registry, &sign_commitment(&diff_scope, &signing), 150) {
                let (v, f) = evaluate_commitments(&v1, &v_scope);
                prop_assert_eq!(
                    v,
                    Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
                );
                prop_assert_eq!(v.label(), "scope");
                prop_assert!(f.is_none());
            }

            // Disjoint interval -> Dimension(Interval)
            let mut diff_interval = base_body.clone();
            diff_interval.valid_from = 201;
            diff_interval.valid_until = 300;
            if let Ok(v_int) = verify_commitment(&registry, &sign_commitment(&diff_interval, &signing), 250) {
                let (v, f) = evaluate_commitments(&v1, &v_int);
                prop_assert_eq!(
                    v,
                    Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
                );
                prop_assert!(f.is_none());
            }

            // Same bindings, different payload_digest -> DivergentCommitments
            let mut diff_digest = base_body.clone();
            diff_digest.payload_digest = digest_b;
            if let Ok(v_dig) = verify_commitment(&registry, &sign_commitment(&diff_digest, &signing), 150) {
                let (v, f) = evaluate_commitments(&v1, &v_dig);
                prop_assert_eq!(v, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
                prop_assert!(v.is_contradiction());
                prop_assert_eq!(v.label(), "divergent_commitments");
                prop_assert!(f.is_some());
            }

            // Same bindings & digest, different recipient set -> DivergentCommitments
            let mut diff_recs = base_body;
            diff_recs.recipients = RecipientSet::Exact(vec![rec_b]);
            if let Ok(v_rec) = verify_commitment(&registry, &sign_commitment(&diff_recs, &signing), 150) {
                let (v, f) = evaluate_commitments(&v1, &v_rec);
                prop_assert_eq!(v, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
                prop_assert!(f.is_some());
            }
        }
    }

    /// `ContradictionCounter` deduplicates repeated reports of the same `(transfer_id, payload_digest)`
    /// per peer, isolates peers, excludes expired entries, and prunes expired records accurately.
    #[test]
    fn prop_contradiction_counter_dedup_expiry_threshold_and_prune(
        t1 in any::<[u8; 32]>(),
        t2 in any::<[u8; 32]>(),
        d1 in any::<[u8; 32]>(),
        d2 in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        exp_early in 50u64..200u64,
        exp_late in 300u64..600u64,
        repeats in 1usize..=4usize,
    ) {
        prop_assume!((t1, d1) != (t2, d2));
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let f1 = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id: t1,
            payload_digest: d1,
            peer: "peer-a".to_owned(),
            at: 10,
            retention_policy: policy,
            retention_expires: exp_early,
        };
        let f2 = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id: t2,
            payload_digest: d2,
            peer: "peer-a".to_owned(),
            at: 20,
            retention_policy: policy,
            retention_expires: exp_late,
        };
        let other_peer = Contradiction {
            peer: "peer-b".to_owned(),
            ..f2.clone()
        };

        for _ in 0..repeats {
            counter.record(&f1);
        }
        counter.record(&f2);
        counter.record(&other_peer);

        prop_assert_eq!(counter.len(), repeats + 2);
        prop_assert!(f1.is_live(exp_early));
        prop_assert!(!f1.is_live(exp_early + 1));

        // At exp_early, both f1 (deduped) and f2 are live for peer-a; peer-b has 1.
        prop_assert_eq!(counter.count_attributable("peer-a", exp_early), 2);
        prop_assert!(counter.meets_threshold("peer-a", 2, exp_early));
        prop_assert!(!counter.meets_threshold("peer-a", 3, exp_early));
        prop_assert_eq!(counter.count_attributable("peer-b", exp_early), 1);

        // At exp_early + 1, f1 is expired; pruning drops all `repeats` copies of f1.
        prop_assert_eq!(counter.count_attributable("peer-a", exp_early + 1), 1);
        let pruned = counter.prune_expired(exp_early + 1);
        prop_assert_eq!(pruned, repeats);
        prop_assert_eq!(counter.len(), 2);

        // After exp_late, pruning empties the counter.
        let pruned_rest = counter.prune_expired(exp_late + 1);
        prop_assert_eq!(pruned_rest, 2);
        prop_assert!(counter.is_empty());
    }

    /// `finding_statement` is domain-separated, distinguishes contradiction cases,
    /// and rejects statements exceeding `MAX_STATEMENT_BYTES`.
    #[test]
    fn prop_finding_statement_framing_and_size_bound(
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        peer in "[a-z0-9_-]{1,32}",
        at in any::<u64>(),
        retention_expires in any::<u64>(),
    ) {
        let f_non_member = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id,
            payload_digest,
            peer: peer.clone(),
            at,
            retention_policy: policy,
            retention_expires,
        };
        let f_divergent = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            ..f_non_member.clone()
        };

        let s1 = finding_statement(&f_non_member);
        let s2 = finding_statement(&f_divergent);
        prop_assert!(s1.is_ok() && s2.is_ok());
        if let (Ok(b1), Ok(b2)) = (s1, s2) {
            prop_assert!(b1.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(b2.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(b1.len() <= MAX_STATEMENT_BYTES);
            prop_assert!(b2.len() <= MAX_STATEMENT_BYTES);
            prop_assert_ne!(b1, b2);
        }

        let oversized = Contradiction {
            peer: "x".repeat(MAX_STATEMENT_BYTES + 1),
            ..f_non_member
        };
        prop_assert!(matches!(
            finding_statement(&oversized),
            Err(CommitmentError::StatementTooLarge { len }) if len > MAX_STATEMENT_BYTES
        ), "expected Err");
    }
}
