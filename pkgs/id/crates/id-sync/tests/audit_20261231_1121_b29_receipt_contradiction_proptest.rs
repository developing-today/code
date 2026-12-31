//! Property-based tests for [`id_sync::federation::slices::b29_receipt_contradiction`].
//!
//! Covers [`evaluate_admission`] and [`evaluate_receipts`] against signed B19
//! [`VerifiedReceipt`]s (claim semantics, binding dimensions, member consistency,
//! non-member contradiction, and multi-receipt precedence), [`RecipientSet::Root`]
//! Merkle [`MembershipProof`] verification, [`publish_finding`] integration with
//! B27 [`ClaimLog`] (zero reputation delta and statement size caps), and
//! [`ContradictionCounter`] deduplication, expiry, pruning, and thresholds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    ReceiptBody, ReceiptClaim, SignedReceipt, VerifiedReceipt, verify as verify_receipt,
};
use id_sync::federation::slices::b27_claim_log::{ClaimLog, EventKind, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MembershipProof, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, evaluate_receipts, finding_statement, publish_finding, sign_commitment,
    verify_commitment,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn leaf_hash(key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([0x00]);
    hasher.update(key);
    hasher.finalize().into()
}

fn node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([0x01]);
    hasher.update(left);
    hasher.update(right);
    hasher.finalize().into()
}

#[allow(clippy::too_many_arguments)]
fn make_verified_receipt(
    registry: &BindingRegistry,
    issuer: &str,
    issuer_sk: &SigningKey,
    receipt_id: [u8; 32],
    claim: ReceiptClaim,
    payload_digest: [u8; 32],
    recipient_key: [u8; 32],
    scope: &str,
    policy_digest: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    verify_at: u64,
) -> VerifiedReceipt {
    let body = ReceiptBody {
        receipt_id,
        claim,
        payload_digest,
        signer: issuer.to_owned(),
        signer_key: issuer_sk.verifying_key().to_bytes(),
        recipient_key,
        scope: scope.to_owned(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = issuer_sk.sign(&body.canonical_bytes()).to_bytes();
    let signed = SignedReceipt { body, signature };
    verify_receipt(registry, &signed, verify_at).expect("valid signed receipt")
}

#[allow(clippy::too_many_arguments)]
fn make_commitment_body(
    signer: &str,
    signer_key: [u8; 32],
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    retention_expires: u64,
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
        retention_policy: [0x55; 32],
        retention_expires,
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn evaluate_admission_enforces_claim_semantics_dimensions_and_membership(
        committer_seed in any::<[u8; 32]>(),
        issuer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        member_key in any::<[u8; 32]>(),
        non_member_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        valid_from in 100_u64..=5_000_u64,
        span in 10_u64..=1_000_u64,
    ) {
        prop_assume!(committer_seed != issuer_seed);
        prop_assume!(member_key != non_member_key);

        let committer_sk = SigningKey::from_bytes(&committer_seed);
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("committer-a", committer_sk.verifying_key().to_bytes())
            .expect("bind committer");
        registry
            .bind("issuer-b", issuer_sk.verifying_key().to_bytes())
            .expect("bind issuer");

        let valid_until = valid_from + span;
        let body = make_commitment_body(
            "committer-a",
            committer_sk.verifying_key().to_bytes(),
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![member_key]),
            "world/alpha",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            valid_until + 600,
        );
        let commitment = verify_commitment(&registry, &sign_commitment(&body, &committer_sk), valid_from)
            .expect("verified commitment");

        // 1. Wrong assertion kind -> ClaimSemantics mismatch
        let retained_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [1u8; 32],
            ReceiptClaim::RetainedUntil { until: valid_from + 1 },
            payload_digest,
            non_member_key,
            "world/alpha",
            policy_digest,
            valid_from,
            valid_until,
            valid_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &retained_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );

        // 2. Different payload digest -> ObjectDigest mismatch
        let mut other_payload = payload_digest;
        other_payload[0] ^= 0xff;
        let bad_digest_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [2u8; 32],
            ReceiptClaim::Accepted,
            other_payload,
            non_member_key,
            "world/alpha",
            policy_digest,
            valid_from,
            valid_until,
            valid_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &bad_digest_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ObjectDigest
            ))
        );

        // 3. Different scope -> Scope mismatch
        let bad_scope_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [3u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            non_member_key,
            "world/beta",
            policy_digest,
            valid_from,
            valid_until,
            valid_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &bad_scope_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        // 4. Different policy digest -> Policy mismatch
        let mut other_policy = policy_digest;
        other_policy[0] ^= 0x0f;
        let bad_policy_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [4u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            non_member_key,
            "world/alpha",
            other_policy,
            valid_from,
            valid_until,
            valid_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &bad_policy_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
        );

        // 5. Disjoint interval -> Interval mismatch
        let disjoint_from = valid_until + 1;
        let disjoint_until = disjoint_from + 10;
        let bad_interval_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [5u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            non_member_key,
            "world/alpha",
            policy_digest,
            disjoint_from,
            disjoint_until,
            disjoint_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &bad_interval_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );

        // 6. Member key with all dimensions aligned -> Consistent
        let member_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [6u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            member_key,
            "world/alpha",
            policy_digest,
            valid_from,
            valid_until,
            valid_from,
        );
        prop_assert_eq!(
            evaluate_admission(&commitment, &member_receipt),
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );

        // 7. Non-member key with all dimensions aligned -> NonMemberAdmission contradiction
        let non_member_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [7u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            non_member_key,
            "world/alpha",
            policy_digest,
            valid_from,
            valid_until,
            valid_from,
        );
        let verdict = evaluate_admission(&commitment, &non_member_receipt);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        prop_assert!(verdict.is_contradiction());
    }

    #[test]
    fn evaluate_receipts_precedence_contradiction_beats_consistent_beats_no_counterpart(
        committer_seed in any::<[u8; 32]>(),
        issuer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        member_key in any::<[u8; 32]>(),
        non_member_key in any::<[u8; 32]>(),
        valid_from in 100_u64..=5_000_u64,
        retention_span in 50_u64..=2_000_u64,
    ) {
        prop_assume!(committer_seed != issuer_seed);
        prop_assume!(member_key != non_member_key);

        let committer_sk = SigningKey::from_bytes(&committer_seed);
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("committer-a", committer_sk.verifying_key().to_bytes())
            .expect("bind committer");
        registry
            .bind("issuer-b", issuer_sk.verifying_key().to_bytes())
            .expect("bind issuer");

        let valid_until = valid_from + 100;
        let retention_expires = valid_until + retention_span;
        let body = make_commitment_body(
            "committer-a",
            committer_sk.verifying_key().to_bytes(),
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![member_key]),
            "world/prod",
            [0x11; 32],
            [0x22; 32],
            valid_from,
            valid_until,
            retention_expires,
        );
        let commitment = verify_commitment(&registry, &sign_commitment(&body, &committer_sk), valid_from)
            .expect("verified commitment");

        // Empty slice -> NoCounterpart
        let (v_empty, f_empty) = evaluate_receipts(&commitment, &[]);
        prop_assert_eq!(v_empty, Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart));
        prop_assert!(f_empty.is_none());

        let member_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [10u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            member_key,
            "world/prod",
            [0x11; 32],
            valid_from,
            valid_until,
            valid_from,
        );
        let non_member_receipt = make_verified_receipt(
            &registry,
            "issuer-b",
            &issuer_sk,
            [11u8; 32],
            ReceiptClaim::Accepted,
            payload_digest,
            non_member_key,
            "world/prod",
            [0x11; 32],
            valid_from,
            valid_until,
            valid_from,
        );

        // Member receipt only -> Consistent
        let (v_ok, f_ok) = evaluate_receipts(&commitment, std::slice::from_ref(&member_receipt));
        prop_assert_eq!(v_ok, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(f_ok.is_none());

        // Member followed by non-member -> Contradiction wins
        let (v_bad, f_bad) = evaluate_receipts(&commitment, &[member_receipt, non_member_receipt]);
        prop_assert_eq!(v_bad, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        let finding = f_bad.expect("contradiction finding");
        prop_assert_eq!(finding.case, ContradictionCase::NonMemberAdmission);
        prop_assert_eq!(finding.transfer_id, transfer_id);
        prop_assert_eq!(finding.payload_digest, payload_digest);
        prop_assert_eq!(finding.peer.as_str(), "committer-a");
        prop_assert_eq!(finding.retention_expires, retention_expires);
        prop_assert!(finding.is_live(retention_expires));
        prop_assert!(!finding.is_live(retention_expires + 1));
    }

    #[test]
    fn recipient_set_root_membership_proof_accepts_valid_and_rejects_tampered(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_a != key_b);
        prop_assume!(outsider != key_a && outsider != key_b);

        let (left_key, right_key) = if key_a < key_b {
            (key_a, key_b)
        } else {
            (key_b, key_a)
        };
        let left_leaf = leaf_hash(&left_key);
        let right_leaf = leaf_hash(&right_key);
        let expected_root = node_hash(&left_leaf, &right_leaf);

        let exact = RecipientSet::Exact(vec![right_key, left_key]);
        prop_assert_eq!(exact.root(), expected_root);

        let valid_left = RecipientSet::Root {
            root: expected_root,
            proof: MembershipProof {
                leaf_key: left_key,
                path: vec![(right_leaf, false)],
            },
        };
        prop_assert!(valid_left.contains(&left_key));
        prop_assert!(!valid_left.contains(&right_key));
        prop_assert!(!valid_left.contains(&outsider));

        let valid_right = RecipientSet::Root {
            root: expected_root,
            proof: MembershipProof {
                leaf_key: right_key,
                path: vec![(left_leaf, true)],
            },
        };
        prop_assert!(valid_right.contains(&right_key));

        // Flipping sibling side invalidates the proof
        let flipped_side = RecipientSet::Root {
            root: expected_root,
            proof: MembershipProof {
                leaf_key: left_key,
                path: vec![(right_leaf, true)],
            },
        };
        prop_assert!(!flipped_side.contains(&left_key));

        // Tampering one bit in sibling digest invalidates the proof
        let mut bad_sibling = right_leaf;
        bad_sibling[0] ^= 0x01;
        let tampered = RecipientSet::Root {
            root: expected_root,
            proof: MembershipProof {
                leaf_key: left_key,
                path: vec![(bad_sibling, false)],
            },
        };
        prop_assert!(!tampered.contains(&left_key));
    }

    #[test]
    fn publish_finding_to_claim_log_preserves_retention_and_zero_reputation_delta(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        at in 100_u64..=10_000_u64,
        ttl in 10_u64..=5_000_u64,
        is_divergent in any::<bool>(),
    ) {
        let author_sk = SigningKey::from_bytes(&author_seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("auditor-1", author_sk.verifying_key().to_bytes())
            .expect("bind auditor");

        let finding = Contradiction {
            case: if is_divergent {
                ContradictionCase::DivergentCommitments
            } else {
                ContradictionCase::NonMemberAdmission
            },
            transfer_id,
            payload_digest,
            peer: "accountable-peer".to_owned(),
            at,
            retention_policy,
            retention_expires: at + ttl,
        };

        let expected_stmt = finding_statement(&finding).expect("bounded statement");
        prop_assert!(expected_stmt.len() <= MAX_STATEMENT_BYTES);

        let mut log = ClaimLog::new();
        let published_id = publish_finding(
            &mut log,
            &registry,
            &finding,
            event_id,
            "auditor-1",
            &author_sk,
            at,
        )
        .expect("publish finding");
        prop_assert_eq!(published_id, event_id);
        prop_assert!(log.contains(&event_id));
        prop_assert_eq!(log.count_for_subject("accountable-peer"), 1);

        let logged = log.get(&event_id).expect("logged event");
        prop_assert_eq!(logged.body.kind, EventKind::Claim);
        prop_assert_eq!(logged.body.subject.as_str(), "accountable-peer");
        prop_assert_eq!(logged.body.policy_digest, retention_policy);
        prop_assert_eq!(logged.body.expires_at, at + ttl);
        prop_assert_eq!(logged.body.statement.as_slice(), expected_stmt.as_slice());

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 1);
        prop_assert!(!evidence[0].alters_reputation_score());
        prop_assert_eq!(evidence[0].reputation_delta(), 0);

        // Oversized peer identifier must fail with StatementTooLarge
        let oversized = Contradiction {
            peer: "p".repeat(MAX_STATEMENT_BYTES),
            ..finding
        };
        prop_assert!(matches!(
            finding_statement(&oversized),
            Err(CommitmentError::StatementTooLarge { len }) if len > MAX_STATEMENT_BYTES
        ), "oversized peer identifier fails with StatementTooLarge");
    }

    #[test]
    fn contradiction_counter_deduplicates_per_peer_object_and_prunes_expired(
        base_transfer in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        distinct_count in 1_u8..=8_u8,
        repeats in 1_u8..=4_u8,
        cutoff in 200_u64..=1_000_u64,
    ) {
        let mut counter = ContradictionCounter::new();
        let mut expected_live = 0_u32;

        for idx in 0..distinct_count {
            let mut tid = base_transfer;
            tid[0] = tid[0].wrapping_add(idx);
            let expires = if idx % 2 == 0 {
                cutoff.saturating_sub(1)
            } else {
                cutoff.saturating_add(u64::from(idx) + 1)
            };
            if expires >= cutoff {
                expected_live += 1;
            }
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: tid,
                payload_digest,
                peer: "peer-x".to_owned(),
                at: 100,
                retention_policy: [0x33; 32],
                retention_expires: expires,
            };
            for _ in 0..repeats {
                counter.record(&finding);
            }
        }

        // Unrelated peer must not pollute peer-x counts
        counter.record(&Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id: [0xfe; 32],
            payload_digest,
            peer: "peer-other".to_owned(),
            at: 100,
            retention_policy: [0x33; 32],
            retention_expires: cutoff + 500,
        });

        prop_assert_eq!(counter.count_attributable("peer-x", cutoff), expected_live);
        prop_assert_eq!(
            counter.meets_threshold("peer-x", expected_live, cutoff),
            true
        );
        prop_assert_eq!(
            counter.meets_threshold("peer-x", expected_live + 1, cutoff),
            false
        );

        let before_len = counter.len();
        let pruned = counter.prune_expired(cutoff);
        prop_assert_eq!(counter.len() + pruned, before_len);
        prop_assert_eq!(counter.count_attributable("peer-x", cutoff), expected_live);
        prop_assert_eq!(counter.prune_expired(cutoff), 0);
    }
}
