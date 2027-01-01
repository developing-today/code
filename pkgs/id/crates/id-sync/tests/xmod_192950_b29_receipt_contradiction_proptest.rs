//! Complementary property-based tests for `id_sync::federation::slices::b29_receipt_contradiction` (#10266).
//!
//! Covers `RecipientSet` Merkle root permutation/dedup invariance and inclusion
//! proof verification, `CommitmentBody::canonical_bytes` and `verify_commitment`
//! validation precedence, `evaluate_commitments` dimension mismatch precedence
//! and divergence detection, `ContradictionCounter` deduplication/expiry/pruning,
//! and `finding_statement` / `finding_claim_body` framing and size bounds.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{EventKind, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, FINDING_STATEMENT_DOMAIN, InsufficientReason, MembershipProof,
    MismatchDimension, RecipientSet, Verdict, evaluate_commitments, finding_claim_body,
    finding_statement, sign_commitment, verify_commitment,
};
use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

fn id32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[15] = seed.wrapping_mul(17).wrapping_add(3);
    out[31] = seed.wrapping_mul(31).wrapping_add(11);
    out
}

fn leaf_hash_ref(key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([0x00]);
    hasher.update(key);
    hasher.finalize().into()
}

fn sample_body(
    signer: &str,
    signer_key: [u8; 32],
    recipients: RecipientSet,
    valid_from: u64,
    valid_until: u64,
) -> CommitmentBody {
    CommitmentBody {
        transfer_id: id32(1),
        payload_digest: id32(2),
        recipients,
        scope: "world:alpha".to_owned(),
        policy_digest: id32(3),
        authorization: id32(4),
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: id32(5),
        retention_expires: valid_until.saturating_add(1_000),
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    #[test]
    fn prop_recipient_set_merkle_root_and_proof_invariants(
        seeds in prop::collection::vec(0u8..32, 0..=12),
        probe_seed in 0u8..36,
        a_seed in 0u8..120,
        b_delta in 1u8..120,
    ) {
        let keys: Vec<[u8; 32]> = seeds.iter().copied().map(id32).collect();
        let exact = RecipientSet::Exact(keys.clone());

        if keys.is_empty() {
            prop_assert_eq!(exact.root(), [0u8; 32]);
        }

        // Reversed and duplicated inputs yield the identical canonical root.
        let mut rev = keys.clone();
        rev.reverse();
        prop_assert_eq!(RecipientSet::Exact(rev).root(), exact.root());

        let mut duped = keys.clone();
        if let Some(first) = keys.first().copied() {
            duped.push(first);
        }
        prop_assert_eq!(RecipientSet::Exact(duped).root(), exact.root());

        let probe = id32(probe_seed);
        prop_assert_eq!(exact.contains(&probe), keys.contains(&probe));

        // Explicit 2-leaf Merkle inclusion proof verification.
        let ka = id32(a_seed);
        let kb = id32(a_seed + b_delta);
        let (left_k, right_k) = if ka < kb { (ka, kb) } else { (kb, ka) };
        let root = RecipientSet::Exact(vec![right_k, left_k]).root();

        let proof_left = MembershipProof {
            leaf_key: left_k,
            path: vec![(leaf_hash_ref(&right_k), false)],
        };
        let proof_right = MembershipProof {
            leaf_key: right_k,
            path: vec![(leaf_hash_ref(&left_k), true)],
        };
        let set_left = RecipientSet::Root {
            root,
            proof: proof_left,
        };
        let set_right = RecipientSet::Root {
            root,
            proof: proof_right,
        };
        prop_assert!(set_left.contains(&left_k));
        prop_assert!(!set_left.contains(&right_k));
        prop_assert!(set_right.contains(&right_k));

        // Tampered sibling hash fails inclusion check.
        let mut bad_sibling = leaf_hash_ref(&right_k);
        bad_sibling[0] ^= 0xFF;
        let bad_set = RecipientSet::Root {
            root,
            proof: MembershipProof {
                leaf_key: left_k,
                path: vec![(bad_sibling, false)],
            },
        };
        prop_assert!(!bad_set.contains(&left_k));
    }

    #[test]
    fn prop_verify_commitment_precedence_and_canonical_bytes(
        key_seed in any::<[u8; 32]>(),
        valid_from in 10u64..=10_000,
        span in 0u64..=10_000,
        sig_flip_idx in 0usize..64,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let vk = signing.verifying_key().to_bytes();
        let valid_until = valid_from + span;

        let r1 = id32(10);
        let r2 = id32(20);
        let b1 = sample_body("peer-a", vk, RecipientSet::Exact(vec![r1, r2]), valid_from, valid_until);
        let b2 = sample_body("peer-a", vk, RecipientSet::Exact(vec![r2, r1, r2]), valid_from, valid_until);
        prop_assert!(b1.canonical_bytes().starts_with(COMMITMENT_DOMAIN));
        prop_assert_eq!(b1.canonical_bytes(), b2.canonical_bytes());

        let mut registry = BindingRegistry::new();

        // 1. Empty recipients rejected before binding/interval checks.
        let empty = sign_commitment(
            &sample_body("peer-a", vk, RecipientSet::Exact(Vec::new()), valid_until + 1, valid_from),
            &signing,
        );
        prop_assert_eq!(
            verify_commitment(&registry, &empty, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // 2. Inverted interval rejected before binding check.
        let inverted = sign_commitment(
            &sample_body("peer-a", vk, RecipientSet::Exact(vec![r1]), valid_until + 1, valid_from),
            &signing,
        );
        prop_assert_eq!(
            verify_commitment(&registry, &inverted, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // 3. Unbound key rejected with Binding error.
        let signed = sign_commitment(&b1, &signing);
        prop_assert!(matches!(
            verify_commitment(&registry, &signed, valid_from),
            Err(CommitmentError::Binding(_))
        ));

        // Bind signer key and verify signature/time checks.
        prop_assert_eq!(registry.bind("peer-a", vk), Ok(()));

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );

        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());
    }

    #[test]
    fn prop_evaluate_commitments_mismatch_precedence_and_divergence(
        key_seed in any::<[u8; 32]>(),
        t0 in 100u64..=10_000,
        span in 10u64..=1_000,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert_eq!(registry.bind("peer-a", vk), Ok(()));

        let base_body = sample_body("peer-a", vk, RecipientSet::Exact(vec![id32(1)]), t0, t0 + span);
        let base_v = verify_commitment(&registry, &sign_commitment(&base_body, &signing), t0);
        prop_assert!(base_v.is_ok());

        if let Ok(c1) = base_v {
            // Identical commitment is Consistent.
            let (v_same, f_same) = evaluate_commitments(&c1, &c1);
            prop_assert_eq!(v_same, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
            prop_assert_eq!(f_same, None);

            // Different transfer_id -> ObjectDigest mismatch.
            let mut diff_tx = base_body.clone();
            diff_tx.transfer_id = id32(99);
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&diff_tx, &signing), t0) {
                prop_assert_eq!(
                    evaluate_commitments(&c1, &c2),
                    (Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ObjectDigest)), None)
                );
            }

            // Different scope -> Scope mismatch.
            let mut diff_scope = base_body.clone();
            diff_scope.scope = "world:beta".to_owned();
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&diff_scope, &signing), t0) {
                prop_assert_eq!(
                    evaluate_commitments(&c1, &c2),
                    (Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope)), None)
                );
            }

            // Different policy -> Policy mismatch.
            let mut diff_policy = base_body.clone();
            diff_policy.policy_digest = id32(88);
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&diff_policy, &signing), t0) {
                prop_assert_eq!(
                    evaluate_commitments(&c1, &c2),
                    (Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy)), None)
                );
            }

            // Different authorization -> Authorization mismatch.
            let mut diff_auth = base_body.clone();
            diff_auth.authorization = id32(77);
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&diff_auth, &signing), t0) {
                prop_assert_eq!(
                    evaluate_commitments(&c1, &c2),
                    (Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Authorization)), None)
                );
            }

            // Disjoint intervals -> Interval mismatch.
            let mut disjoint = base_body.clone();
            disjoint.valid_from = t0 + span + 1;
            disjoint.valid_until = t0 + span + 50;
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&disjoint, &signing), disjoint.valid_from) {
                prop_assert_eq!(
                    evaluate_commitments(&c1, &c2),
                    (Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval)), None)
                );
            }

            // Same dimensions, different payload_digest -> DivergentCommitments contradiction.
            let mut div_payload = base_body.clone();
            div_payload.payload_digest = id32(66);
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&div_payload, &signing), t0) {
                let (verdict, finding) = evaluate_commitments(&c1, &c2);
                prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
                prop_assert!(verdict.is_contradiction());
                prop_assert!(finding.is_some());
                if let Some(f) = finding {
                    prop_assert_eq!(f.peer.as_str(), "peer-a");
                    prop_assert!(f.is_live(f.retention_expires));
                    prop_assert!(!f.is_live(f.retention_expires + 1));
                }
            }

            // Same dimensions, different recipient set -> DivergentCommitments contradiction.
            let mut div_recipients = base_body;
            div_recipients.recipients = RecipientSet::Exact(vec![id32(1), id32(2)]);
            if let Ok(c2) = verify_commitment(&registry, &sign_commitment(&div_recipients, &signing), t0) {
                let (verdict, finding) = evaluate_commitments(&c1, &c2);
                prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
                prop_assert!(finding.is_some());
            }
        }
    }

    #[test]
    fn prop_contradiction_counter_dedup_threshold_and_prune_invariance(
        entries in prop::collection::vec((0u8..3, 0u8..6, 0u8..6, 10u64..=200), 0..=24),
        now in 0u64..=220,
        threshold in 0u32..=6,
    ) {
        let peers = ["peer-a", "peer-b", "peer-c"];
        let mut counter = ContradictionCounter::new();
        let mut expected_live: [BTreeSet<([u8; 32], [u8; 32])>; 3] = Default::default();
        let mut expected_expired = 0usize;

        for (peer_idx, tx_seed, pd_seed, exp) in &entries {
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: id32(*tx_seed),
                payload_digest: id32(*pd_seed),
                peer: peers[usize::from(*peer_idx)].to_owned(),
                at: 5,
                retention_policy: id32(55),
                retention_expires: *exp,
            };
            counter.record(&finding);
            if now <= *exp {
                expected_live[usize::from(*peer_idx)].insert((finding.transfer_id, finding.payload_digest));
            } else {
                expected_expired += 1;
            }
        }

        prop_assert_eq!(counter.len(), entries.len());
        prop_assert_eq!(counter.is_empty(), entries.is_empty());

        for (idx, peer) in peers.iter().enumerate() {
            let expected_count = u32::try_from(expected_live[idx].len()).unwrap_or(u32::MAX);
            prop_assert_eq!(counter.count_attributable(peer, now), expected_count);
            prop_assert_eq!(counter.meets_threshold(peer, threshold, now), expected_count >= threshold);
        }

        // Pruning drops exactly expired entries and preserves live counts.
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(counter.len(), entries.len() - expected_expired);
        for (idx, peer) in peers.iter().enumerate() {
            let expected_count = u32::try_from(expected_live[idx].len()).unwrap_or(u32::MAX);
            prop_assert_eq!(counter.count_attributable(peer, now), expected_count);
        }
    }

    #[test]
    fn prop_finding_statement_framing_size_bound_and_claim_body(
        tx_seed in any::<u8>(),
        pd_seed in any::<u8>(),
        peer in "[a-z0-9-]{1,24}",
        at in any::<u64>(),
        ret_exp in any::<u64>(),
        is_non_member in any::<bool>(),
    ) {
        let finding = Contradiction {
            case: if is_non_member {
                ContradictionCase::NonMemberAdmission
            } else {
                ContradictionCase::DivergentCommitments
            },
            transfer_id: id32(tx_seed),
            payload_digest: id32(pd_seed),
            peer: peer.clone(),
            at,
            retention_policy: id32(7),
            retention_expires: ret_exp,
        };
        let stmt1 = finding_statement(&finding);
        let stmt2 = finding_statement(&finding);
        prop_assert!(stmt1.is_ok());
        prop_assert_eq!(&stmt1, &stmt2);
        if let Ok(bytes) = stmt1 {
            prop_assert!(bytes.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(bytes.len() <= MAX_STATEMENT_BYTES);
        }

        let claim = finding_claim_body(&finding, id32(99), "auditor", &id32(42), at);
        prop_assert!(claim.is_ok());
        if let Ok(body) = claim {
            prop_assert_eq!(body.kind, EventKind::Claim);
            prop_assert_eq!(body.subject, peer);
            prop_assert_eq!(body.in_reply_to, None);
            prop_assert_eq!(body.policy_digest, finding.retention_policy);
            prop_assert_eq!(body.expires_at, ret_exp);
        }

        // Oversized peer string triggers StatementTooLarge.
        let mut oversized = finding;
        oversized.peer = "p".repeat(MAX_STATEMENT_BYTES + 1);
        prop_assert!(
            matches!(
                finding_statement(&oversized),
                Err(CommitmentError::StatementTooLarge { .. })
            ),
            "expected StatementTooLarge"
        );
    }
}

#[test]
fn b29_labels_and_displays_are_non_empty_and_distinct() {
    let verdict_labels: BTreeSet<&str> = [
        Verdict::Contradiction(ContradictionCase::NonMemberAdmission).label(),
        Verdict::Contradiction(ContradictionCase::DivergentCommitments).label(),
        Verdict::InsufficientEvidence(InsufficientReason::Consistent).label(),
        Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart).label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ObjectDigest,
        ))
        .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
            .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
            .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
            .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::Authorization,
        ))
        .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ClaimSemantics,
        ))
        .label(),
    ]
    .into_iter()
    .collect();
    assert_eq!(verdict_labels.len(), 10);
    assert!(verdict_labels.iter().all(|s| !s.is_empty()));

    let err_labels: BTreeSet<&str> = [
        CommitmentError::EmptyRecipients.label(),
        CommitmentError::TooManyRecipients { len: 1025 }.label(),
        CommitmentError::InvalidInterval.label(),
        CommitmentError::BadSignature.label(),
        CommitmentError::NotYetValid.label(),
        CommitmentError::Expired.label(),
        CommitmentError::StatementTooLarge { len: 9999 }.label(),
    ]
    .into_iter()
    .collect();
    assert_eq!(err_labels.len(), 7);
    assert!(err_labels.iter().all(|s| !s.is_empty()));
}
