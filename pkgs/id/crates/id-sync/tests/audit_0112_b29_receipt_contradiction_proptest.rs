//! Property-based audit suite for `id_sync::federation::slices::b29_receipt_contradiction`
//! (#4406, #25105).
//!
//! Covers `RecipientSet::Exact` permutation and deduplication root invariance,
//! `verify_commitment` shape/interval/signature/validity enforcement,
//! `evaluate_commitments` divergence and mismatch-dimension classification,
//! `ContradictionCounter` deduplication/expiry/pruning, `finding_statement`
//! determinism and size limits, and telemetry label injectivity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::MAX_STATEMENT_BYTES;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, FINDING_STATEMENT_DOMAIN, InsufficientReason, MAX_RECIPIENTS,
    MismatchDimension, RecipientSet, Verdict, evaluate_commitments, finding_statement,
    sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn build_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: String,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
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
        retention_policy: policy_digest,
        retention_expires: valid_until.saturating_add(1_000),
        signer,
        signer_key,
    }
}

proptest! {
    #[test]
    fn recipient_set_exact_root_is_permutation_and_duplicate_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..12),
        probe in any::<[u8; 32]>(),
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
        for k in &keys {
            prop_assert!(set_a.contains(k));
            prop_assert!(set_b.contains(k));
        }
        prop_assert_eq!(set_a.contains(&probe), keys.contains(&probe));
    }

    #[test]
    fn verify_commitment_enforces_interval_bounds_and_tamper_resistance(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        scope in "[a-z0-9:/_-]{1,20}",
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        valid_from in 1_u64..=1_000_000_u64,
        span in 0_u64..=100_000_u64,
    ) {
        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("committer", vk).unwrap();

        let valid_until = valid_from + span;
        let body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            scope.clone(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer".to_owned(),
            vk,
        );
        let signed = sign_commitment(&body, &key);

        // Inclusive endpoints [valid_from, valid_until] must verify.
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());

        // Strictly outside endpoints must fail with NotYetValid / Expired.
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Flipping a signature byte must fail with BadSignature.
        let mut tampered = signed;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipient set must fail with EmptyRecipients.
        let empty_body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(Vec::new()),
            scope.clone(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer".to_owned(),
            vk,
        );
        prop_assert_eq!(
            verify_commitment(&registry, &sign_commitment(&empty_body, &key), valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted validity interval must fail with InvalidInterval.
        let inverted_body = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient]),
            scope,
            policy_digest,
            authorization,
            valid_until + 1,
            valid_from,
            "committer".to_owned(),
            vk,
        );
        prop_assert_eq!(
            verify_commitment(&registry, &sign_commitment(&inverted_body, &key), valid_from),
            Err(CommitmentError::InvalidInterval)
        );
    }

    #[test]
    fn evaluate_commitments_classifies_consistent_divergent_and_dimension_mismatches(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        other_transfer in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        recipient_a in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
    ) {
        prop_assume!(transfer_id != other_transfer);
        prop_assume!(digest_a != digest_b);

        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("peer-a", vk).unwrap();

        let body_a = build_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/main".to_owned(),
            policy,
            auth,
            100,
            200,
            "peer-a".to_owned(),
            vk,
        );
        let ver_a = verify_commitment(&registry, &sign_commitment(&body_a, &key), 150).unwrap();

        // Identical commitment is Consistent with no Contradiction finding.
        let (v_same, f_same) = evaluate_commitments(&ver_a, &ver_a);
        prop_assert_eq!(v_same, Verdict::InsufficientEvidence(InsufficientReason::Consistent));
        prop_assert!(!v_same.is_contradiction());
        prop_assert!(f_same.is_none());

        // Same transfer/scope/policy/auth/overlapping interval but different digest => DivergentCommitments.
        let body_div = build_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/main".to_owned(),
            policy,
            auth,
            150,
            250,
            "peer-a".to_owned(),
            vk,
        );
        let ver_div = verify_commitment(&registry, &sign_commitment(&body_div, &key), 150).unwrap();
        let (v_div, f_div) = evaluate_commitments(&ver_a, &ver_div);
        prop_assert_eq!(v_div, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(v_div.is_contradiction());
        let finding = f_div.unwrap();
        prop_assert_eq!(finding.case, ContradictionCase::DivergentCommitments);
        prop_assert_eq!(finding.transfer_id, transfer_id);
        prop_assert_eq!(finding.peer, "peer-a");

        // Different transfer_id => Dimension(ObjectDigest), no finding.
        let body_other_tx = build_body(
            other_transfer,
            digest_b,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/main".to_owned(),
            policy,
            auth,
            100,
            200,
            "peer-a".to_owned(),
            vk,
        );
        let ver_other_tx = verify_commitment(&registry, &sign_commitment(&body_other_tx, &key), 150).unwrap();
        let (v_tx, f_tx) = evaluate_commitments(&ver_a, &ver_other_tx);
        prop_assert_eq!(
            v_tx,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::ObjectDigest))
        );
        prop_assert!(f_tx.is_none());

        // Disjoint validity intervals => Dimension(Interval), no finding.
        let body_disjoint = build_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/main".to_owned(),
            policy,
            auth,
            201,
            300,
            "peer-a".to_owned(),
            vk,
        );
        let ver_disjoint = verify_commitment(&registry, &sign_commitment(&body_disjoint, &key), 250).unwrap();
        let (v_int, f_int) = evaluate_commitments(&ver_a, &ver_disjoint);
        prop_assert_eq!(
            v_int,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
        );
        prop_assert!(f_int.is_none());
    }

    #[test]
    fn contradiction_counter_dedups_objects_respects_expiry_and_prunes_cleanly(
        peer in "[a-z0-9_-]{1,16}",
        transfer_a in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        transfer_b in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        exp_a in 10_u64..=10_000_u64,
        exp_b in 10_u64..=10_000_u64,
    ) {
        prop_assume!((transfer_a, digest_a) != (transfer_b, digest_b));
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let f_a = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id: transfer_a,
            payload_digest: digest_a,
            peer: peer.clone(),
            at: 1,
            retention_policy: [1_u8; 32],
            retention_expires: exp_a,
        };
        let f_b = Contradiction {
            case: ContradictionCase::DivergentCommitments,
            transfer_id: transfer_b,
            payload_digest: digest_b,
            peer: peer.clone(),
            at: 2,
            retention_policy: [2_u8; 32],
            retention_expires: exp_b,
        };

        // Recording f_a twice must count as 1 distinct object.
        counter.record(&f_a);
        counter.record(&f_a);
        counter.record(&f_b);
        prop_assert_eq!(counter.len(), 3);

        let earliest = exp_a.min(exp_b);
        let latest = exp_a.max(exp_b);

        prop_assert_eq!(counter.count_attributable(&peer, earliest), 2);
        prop_assert!(counter.meets_threshold(&peer, 2, earliest));
        prop_assert!(!counter.meets_threshold(&peer, 3, earliest));
        prop_assert_eq!(counter.count_attributable("other-peer", earliest), 0);

        // After latest + 1, all findings are expired and pruned.
        prop_assert_eq!(counter.count_attributable(&peer, latest + 1), 0);
        let pruned = counter.prune_expired(latest + 1);
        prop_assert_eq!(pruned, 3);
        prop_assert!(counter.is_empty());
    }

    #[test]
    fn finding_statement_is_deterministic_domain_prefixed_and_bounded(
        peer in "[a-z0-9_-]{1,32}",
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        at in any::<u64>(),
        retention_policy in any::<[u8; 32]>(),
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
            peer,
            at,
            retention_policy,
            retention_expires,
        };
        let stmt_a = finding_statement(&finding).unwrap();
        let stmt_b = finding_statement(&finding).unwrap();
        prop_assert_eq!(&stmt_a, &stmt_b);
        prop_assert!(stmt_a.starts_with(FINDING_STATEMENT_DOMAIN));
        prop_assert!(stmt_a.len() <= MAX_STATEMENT_BYTES);
    }
}

#[test]
fn b29_constants_and_telemetry_labels_are_injective() {
    assert_eq!(COMMITMENT_DOMAIN, b"id-sync/b29-commitment/v1");
    assert_eq!(FINDING_STATEMENT_DOMAIN, b"id-sync/b29-finding/v1");
    assert_eq!(MAX_RECIPIENTS, 1024);

    let err_labels: BTreeSet<&str> = [
        CommitmentError::EmptyRecipients,
        CommitmentError::TooManyRecipients { len: 1025 },
        CommitmentError::InvalidInterval,
        CommitmentError::BadSignature,
        CommitmentError::NotYetValid,
        CommitmentError::Expired,
        CommitmentError::StatementTooLarge { len: 2048 },
    ]
    .iter()
    .map(CommitmentError::label)
    .collect();
    assert_eq!(err_labels.len(), 7);

    let verdict_labels: BTreeSet<&str> = [
        Verdict::Contradiction(ContradictionCase::NonMemberAdmission),
        Verdict::Contradiction(ContradictionCase::DivergentCommitments),
        Verdict::InsufficientEvidence(InsufficientReason::Consistent),
        Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ObjectDigest,
        )),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope)),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy)),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval)),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::Authorization,
        )),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ClaimSemantics,
        )),
    ]
    .iter()
    .map(|v| v.label())
    .collect();
    assert_eq!(verdict_labels.len(), 10);
}
