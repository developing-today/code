//! Property-based audit tests for `id_sync::federation::slices::b29_receipt_contradiction`
//! (Run 68, Refs #4406).
//!
//! Exercises `RecipientSet::Exact` permutation/dedup invariance, commitment
//! verification bounds and validity intervals, single-dimension mismatch
//! isolation in `evaluate_admission` and `evaluate_commitments`,
//! `ContradictionCounter` deduplication/expiry/pruning, and B27 public-log
//! statement formatting and publication.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    ReceiptBody, ReceiptClaim, SignedReceipt, verify as verify_receipt,
};
use id_sync::federation::slices::b27_claim_log::{ClaimLog, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, evaluate_commitments, evaluate_receipts, finding_claim_body,
    finding_statement, publish_finding, sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_commitment_body(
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
        retention_policy: policy_digest,
        retention_expires: valid_until.saturating_add(100),
        signer: signer.to_owned(),
        signer_key,
    }
}

fn sign_test_receipt(
    signing: &SigningKey,
    claim: ReceiptClaim,
    payload_digest: [u8; 32],
    signer: &str,
    recipient_key: [u8; 32],
    scope: &str,
    policy_digest: [u8; 32],
    valid_from: u64,
    valid_until: u64,
) -> SignedReceipt {
    let body = ReceiptBody {
        receipt_id: [0xA5; 32],
        claim,
        payload_digest,
        signer: signer.to_owned(),
        signer_key: signing.verifying_key().to_bytes(),
        recipient_key,
        scope: scope.to_owned(),
        issued_at: valid_from,
        epoch: 1,
        policy_digest,
        valid_from,
        valid_until,
    };
    let signature = signing.sign(&body.canonical_bytes()).to_bytes();
    SignedReceipt { body, signature }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_exact_recipient_set_order_and_dedup_invariant(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 1..=12),
        probe in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();
        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed);
        let set_c = RecipientSet::Exact(duplicated);

        prop_assert_eq!(set_a.root(), set_b.root());
        prop_assert_eq!(set_a.root(), set_c.root());
        prop_assert_eq!(set_a.contains(&probe), set_b.contains(&probe));
        prop_assert_eq!(set_a.contains(&probe), set_c.contains(&probe));
        for k in &keys {
            prop_assert!(set_a.contains(k));
        }

        let body_a = make_commitment_body(
            transfer_id, payload_digest, set_a, "scope-a", policy_digest, authorization,
            10, 100, "peer-a", [1u8; 32],
        );
        let body_b = make_commitment_body(
            transfer_id, payload_digest, set_b, "scope-a", policy_digest, authorization,
            10, 100, "peer-a", [1u8; 32],
        );
        let body_c = make_commitment_body(
            transfer_id, payload_digest, set_c, "scope-a", policy_digest, authorization,
            10, 100, "peer-a", [1u8; 32],
        );
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
        prop_assert_eq!(body_a.canonical_bytes(), body_c.canonical_bytes());
    }

    #[test]
    fn prop_verify_commitment_enforces_shape_signature_and_window(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        valid_from in 10u64..=1_000u64,
        span in 0u64..=500u64,
        member_key in any::<[u8; 32]>(),
    ) {
        let valid_until = valid_from + span;
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("committer", vk).is_ok());

        let empty_body = make_commitment_body(
            transfer_id, payload_digest, RecipientSet::Exact(Vec::new()), "s", [2u8; 32], [3u8; 32],
            valid_from, valid_until, "committer", vk,
        );
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        let bad_window_body = make_commitment_body(
            transfer_id, payload_digest, RecipientSet::Exact(vec![member_key]), "s", [2u8; 32], [3u8; 32],
            valid_until + 1, valid_from, "committer", vk,
        );
        let bad_window_signed = sign_commitment(&bad_window_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &bad_window_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        let body = make_commitment_body(
            transfer_id, payload_digest, RecipientSet::Exact(vec![member_key]), "s", [2u8; 32], [3u8; 32],
            valid_from, valid_until, "committer", vk,
        );
        let signed = sign_commitment(&body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        let mut tampered = signed;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );
    }

    #[test]
    fn prop_evaluate_admission_dimension_isolation(
        c_seed in any::<[u8; 32]>(),
        r_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        member_key in any::<[u8; 32]>(),
    ) {
        let mut outsider_key = member_key;
        outsider_key[0] ^= 0x01;

        let c_key = SigningKey::from_bytes(&c_seed);
        let r_key = SigningKey::from_bytes(&r_seed);
        let c_vk = c_key.verifying_key().to_bytes();
        let r_vk = r_key.verifying_key().to_bytes();
        prop_assume!(c_vk != r_vk);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("committer", c_vk).is_ok());
        prop_assert!(registry.bind("issuer", r_vk).is_ok());

        let body = make_commitment_body(
            transfer_id, payload_digest, RecipientSet::Exact(vec![member_key]),
            "scope-main", policy_digest, [9u8; 32], 100, 200, "committer", c_vk,
        );
        let signed_c = sign_commitment(&body, &c_key);
        let verified_c = match verify_commitment(&registry, &signed_c, 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "commitment should verify: {:?}", err);
                return Ok(());
            }
        };

        let r_contra = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, payload_digest, "issuer",
            outsider_key, "scope-main", policy_digest, 120, 220,
        );
        let vr_contra = match verify_receipt(&registry, &r_contra, 150) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "receipt should verify: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(
            evaluate_admission(&verified_c, &vr_contra),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );
        let (batch_verdict, batch_finding) = evaluate_receipts(&verified_c, &[vr_contra]);
        prop_assert_eq!(batch_verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        prop_assert!(batch_finding.is_some());

        let r_member = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, payload_digest, "issuer",
            member_key, "scope-main", policy_digest, 120, 220,
        );
        if let Ok(vr_member) = verify_receipt(&registry, &r_member, 150) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_member),
                Verdict::InsufficientEvidence(InsufficientReason::Consistent)
            );
        }

        let r_sem = sign_test_receipt(
            &r_key, ReceiptClaim::RetainedUntil { until: 500 }, payload_digest, "issuer",
            outsider_key, "scope-main", policy_digest, 120, 220,
        );
        if let Ok(vr_sem) = verify_receipt(&registry, &r_sem, 150) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_sem),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                    MismatchDimension::ClaimSemantics
                ))
            );
        }

        let mut other_digest = payload_digest;
        other_digest[0] ^= 0xFF;
        let r_dig = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, other_digest, "issuer",
            outsider_key, "scope-main", policy_digest, 120, 220,
        );
        if let Ok(vr_dig) = verify_receipt(&registry, &r_dig, 150) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_dig),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                    MismatchDimension::ObjectDigest
                ))
            );
        }

        let r_scope = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, payload_digest, "issuer",
            outsider_key, "scope-other", policy_digest, 120, 220,
        );
        if let Ok(vr_scope) = verify_receipt(&registry, &r_scope, 150) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_scope),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                    MismatchDimension::Scope
                ))
            );
        }

        let mut other_policy = policy_digest;
        other_policy[0] ^= 0xFF;
        let r_pol = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, payload_digest, "issuer",
            outsider_key, "scope-main", other_policy, 120, 220,
        );
        if let Ok(vr_pol) = verify_receipt(&registry, &r_pol, 150) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_pol),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                    MismatchDimension::Policy
                ))
            );
        }

        let r_int = sign_test_receipt(
            &r_key, ReceiptClaim::Accepted, payload_digest, "issuer",
            outsider_key, "scope-main", policy_digest, 201, 300,
        );
        if let Ok(vr_int) = verify_receipt(&registry, &r_int, 250) {
            prop_assert_eq!(
                evaluate_admission(&verified_c, &vr_int),
                Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                    MismatchDimension::Interval
                ))
            );
        }

        let (empty_v, empty_f) = evaluate_receipts(&verified_c, &[]);
        prop_assert_eq!(empty_v, Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart));
        prop_assert!(empty_f.is_none());
    }

    #[test]
    fn prop_evaluate_commitments_divergent_vs_consistent(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
        member_a in any::<[u8; 32]>(),
    ) {
        let mut payload_b = payload_a;
        payload_b[0] ^= 0x55;
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-a", vk).is_ok());

        let body_a = make_commitment_body(
            transfer_id, payload_a, RecipientSet::Exact(vec![member_a]),
            "scope", policy, auth, 10, 50, "peer-a", vk,
        );
        let body_b = make_commitment_body(
            transfer_id, payload_b, RecipientSet::Exact(vec![member_a]),
            "scope", policy, auth, 30, 80, "peer-a", vk,
        );
        let va = match verify_commitment(&registry, &sign_commitment(&body_a, &signing), 30) {
            Ok(v) => v,
            Err(_) => {
                prop_assert!(false, "commitment A should verify");
                return Ok(());
            }
        };
        let vb = match verify_commitment(&registry, &sign_commitment(&body_b, &signing), 30) {
            Ok(v) => v,
            Err(_) => {
                prop_assert!(false, "commitment B should verify");
                return Ok(());
            }
        };

        let (v_same, f_same) = evaluate_commitments(&va, &va);
        prop_assert_eq!(v_same, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(f_same.is_none());

        let (v_div, f_div) = evaluate_commitments(&va, &vb);
        prop_assert_eq!(v_div, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(f_div.is_some());
    }

    #[test]
    fn prop_counter_dedup_expiry_prune_and_public_log(
        seed in any::<[u8; 32]>(),
        items in proptest::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>(), 10u64..=500u64), 1..=16),
        now in 1u64..=600u64,
        threshold in 1u32..=8u32,
    ) {
        let mut counter = ContradictionCounter::new();
        for (tid, digest, expires) in &items {
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *tid,
                payload_digest: *digest,
                peer: "peer-x".to_owned(),
                at: 5,
                retention_policy: [7u8; 32],
                retention_expires: *expires,
            };
            counter.record(&finding);
            counter.record(&finding);
        }

        let before_count = counter.count_attributable("peer-x", now);
        prop_assert_eq!(counter.meets_threshold("peer-x", threshold, now), before_count >= threshold);
        prop_assert_eq!(counter.count_attributable("other-peer", now), 0);

        let before_len = counter.len();
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(counter.len() + pruned, before_len);
        prop_assert_eq!(counter.count_attributable("peer-x", now), before_count);

        if let Some((tid, digest, expires)) = items.first() {
            let finding = Contradiction {
                case: ContradictionCase::DivergentCommitments,
                transfer_id: *tid,
                payload_digest: *digest,
                peer: "peer-x".to_owned(),
                at: 5,
                retention_policy: [7u8; 32],
                retention_expires: *expires,
            };
            let stmt = match finding_statement(&finding) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "statement should fit: {:?}", err);
                    return Ok(());
                }
            };
            prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);

            let signing = SigningKey::from_bytes(&seed);
            let vk = signing.verifying_key().to_bytes();
            let mut registry = BindingRegistry::new();
            prop_assert!(registry.bind("reporter", vk).is_ok());

            let event_id = [0x42u8; 32];
            let body = match finding_claim_body(&finding, event_id, "reporter", &vk, 5) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "claim body should build: {:?}", err);
                    return Ok(());
                }
            };
            prop_assert_eq!(body.subject.as_str(), "peer-x");
            prop_assert_eq!(body.expires_at, *expires);

            let mut log = ClaimLog::new();
            let published = publish_finding(&mut log, &registry, &finding, event_id, "reporter", &signing, 5);
            prop_assert_eq!(published, Ok(event_id));
            prop_assert!(log.contains(&event_id));
            prop_assert_eq!(log.count_for_subject("peer-x"), 1);
        }
    }
}
