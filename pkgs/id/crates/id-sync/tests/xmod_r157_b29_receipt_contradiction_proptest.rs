//! Property-based audit suite for `id_sync::federation::slices::b29_receipt_contradiction`
//! (Run 157, Refs #10266).
//!
//! Covers `RecipientSet::Exact` canonical-root invariance, `CommitmentBody::canonical_bytes`
//! determinism and sensitivity, `verify_commitment` interval/signature/shape validation,
//! `evaluate_commitments` dimension-mismatch precedence and divergence detection,
//! `ContradictionCounter` deduplication/expiry/pruning monotonicity, `finding_statement`
//! domain separation and size bounds, and metric label injectivity.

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

fn bind_key(
    registry: &mut BindingRegistry,
    identity: &str,
    vk: [u8; 32],
) -> Result<(), TestCaseError> {
    registry
        .bind(identity, vk)
        .map_err(|err| TestCaseError::fail(format!("failed to bind signer {identity}: {err:?}")))
}

#[allow(clippy::too_many_arguments)]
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
        retention_expires: valid_until.saturating_add(600),
        signer,
        signer_key,
    }
}

proptest! {
    #[test]
    fn recipient_set_exact_root_and_canonical_bytes_are_order_and_dup_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..10),
        probe in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        signer_key in any::<[u8; 32]>(),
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

        let body_a = build_body(
            transfer_id,
            payload_digest,
            set_a,
            "scope/alpha".to_owned(),
            policy_digest,
            authorization,
            100,
            200,
            "peer-a".to_owned(),
            signer_key,
        );
        let body_b = build_body(
            transfer_id,
            payload_digest,
            set_b,
            "scope/alpha".to_owned(),
            policy_digest,
            authorization,
            100,
            200,
            "peer-a".to_owned(),
            signer_key,
        );
        let bytes_a = body_a.canonical_bytes();
        prop_assert!(bytes_a.starts_with(COMMITMENT_DOMAIN));
        prop_assert_eq!(bytes_a, body_b.canonical_bytes());
    }

    #[test]
    fn verify_commitment_enforces_bounds_signature_and_recipient_limits(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        scope in "[a-z0-9:/_-]{1,20}",
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        valid_from in 1_u64..=1_000_000_u64,
        span in 0_u64..=50_000_u64,
    ) {
        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, "committer", vk)?;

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

        let mut tampered = signed;
        tampered.signature[0] ^= 0x80;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from),
            Err(CommitmentError::BadSignature)
        );

        let empty = build_body(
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
            verify_commitment(&registry, &sign_commitment(&empty, &key), valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        let inverted = build_body(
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
            verify_commitment(&registry, &sign_commitment(&inverted, &key), valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Exceeding MAX_RECIPIENTS must fail with TooManyRecipients.
        let oversized_keys: Vec<[u8; 32]> = (0..=MAX_RECIPIENTS)
            .map(|idx| {
                let mut k = [0_u8; 32];
                k[..8].copy_from_slice(&(idx as u64).to_be_bytes());
                k
            })
            .collect();
        let oversized = build_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(oversized_keys),
            "scope/oversized".to_owned(),
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            "committer".to_owned(),
            vk,
        );
        prop_assert!(matches!(
            verify_commitment(&registry, &sign_commitment(&oversized, &key), valid_from),
            Err(CommitmentError::TooManyRecipients { .. })
        ), "expected TooManyRecipients error");
    }

    #[test]
    fn evaluate_commitments_classifies_consistent_divergent_and_dimension_mismatches(
        seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        recipient_a in any::<[u8; 32]>(),
        recipient_b in any::<[u8; 32]>(),
        policy_a in any::<[u8; 32]>(),
        policy_b in any::<[u8; 32]>(),
        auth_a in any::<[u8; 32]>(),
        auth_b in any::<[u8; 32]>(),
        valid_from in 10_u64..=100_000_u64,
    ) {
        prop_assume!(payload_a != payload_b);
        prop_assume!(recipient_a != recipient_b);
        prop_assume!(policy_a != policy_b);
        prop_assume!(auth_a != auth_b);

        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, "peer-x", vk)?;

        let valid_until = valid_from + 100;
        let base = build_body(
            transfer_id,
            payload_a,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/a".to_owned(),
            policy_a,
            auth_a,
            valid_from,
            valid_until,
            "peer-x".to_owned(),
            vk,
        );
        let v_base = verify_commitment(&registry, &sign_commitment(&base, &key), valid_from)
            .map_err(|err| TestCaseError::fail(format!("base verify failed: {err:?}")))?;

        // Identical commitments are consistent (not a contradiction).
        let (verdict_same, finding_same) = evaluate_commitments(&v_base, &v_base);
        prop_assert_eq!(
            verdict_same,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(!verdict_same.is_contradiction());
        prop_assert!(finding_same.is_none());

        // Different payload digest on same transfer/scope/policy/auth/overlapping interval => contradiction.
        let mut diff_payload = base.clone();
        diff_payload.payload_digest = payload_b;
        let v_diff_payload =
            verify_commitment(&registry, &sign_commitment(&diff_payload, &key), valid_from)
                .map_err(|err| TestCaseError::fail(format!("diff_payload verify failed: {err:?}")))?;
        let (verdict_div, finding_div) = evaluate_commitments(&v_base, &v_diff_payload);
        prop_assert_eq!(
            verdict_div,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(verdict_div.is_contradiction());
        prop_assert!(finding_div.is_some());

        // Different recipient set on same transfer/scope/policy/auth/overlapping interval => contradiction.
        let mut diff_recips = base.clone();
        diff_recips.recipients = RecipientSet::Exact(vec![recipient_b]);
        let v_diff_recips =
            verify_commitment(&registry, &sign_commitment(&diff_recips, &key), valid_from)
                .map_err(|err| TestCaseError::fail(format!("diff_recips verify failed: {err:?}")))?;
        let (verdict_rec, finding_rec) = evaluate_commitments(&v_base, &v_diff_recips);
        prop_assert_eq!(
            verdict_rec,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(finding_rec.is_some());

        // Policy mismatch must return InsufficientEvidence(Dimension(Policy)).
        let mut diff_policy = diff_payload.clone();
        diff_policy.policy_digest = policy_b;
        let v_diff_policy =
            verify_commitment(&registry, &sign_commitment(&diff_policy, &key), valid_from)
                .map_err(|err| TestCaseError::fail(format!("diff_policy verify failed: {err:?}")))?;
        let (verdict_pol, finding_pol) = evaluate_commitments(&v_base, &v_diff_policy);
        prop_assert_eq!(
            verdict_pol,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
        );
        prop_assert!(finding_pol.is_none());

        // Authorization mismatch must return InsufficientEvidence(Dimension(Authorization)).
        let mut diff_auth = diff_payload.clone();
        diff_auth.authorization = auth_b;
        let v_diff_auth =
            verify_commitment(&registry, &sign_commitment(&diff_auth, &key), valid_from)
                .map_err(|err| TestCaseError::fail(format!("diff_auth verify failed: {err:?}")))?;
        let (verdict_auth, finding_auth) = evaluate_commitments(&v_base, &v_diff_auth);
        prop_assert_eq!(
            verdict_auth,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            ))
        );
        prop_assert!(finding_auth.is_none());

        // Disjoint validity intervals must return InsufficientEvidence(Dimension(Interval)).
        let mut disjoint = diff_payload;
        disjoint.valid_from = valid_until + 10;
        disjoint.valid_until = valid_until + 20;
        let v_disjoint = verify_commitment(
            &registry,
            &sign_commitment(&disjoint, &key),
            disjoint.valid_from,
        )
        .map_err(|err| TestCaseError::fail(format!("disjoint verify failed: {err:?}")))?;
        let (verdict_int, finding_int) = evaluate_commitments(&v_base, &v_disjoint);
        prop_assert_eq!(
            verdict_int,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );
        prop_assert!(finding_int.is_none());
    }

    #[test]
    fn contradiction_counter_deduplicates_prunes_and_formats_bounded_statements(
        objects in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>(), 100_u64..=500_u64), 1..10),
        query_now in 50_u64..=600_u64,
        policy_digest in any::<[u8; 32]>(),
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let mut expected_live = BTreeSet::new();
        for (tid, digest, exp) in &objects {
            let finding = Contradiction {
                case: ContradictionCase::DivergentCommitments,
                transfer_id: *tid,
                payload_digest: *digest,
                peer: "peer-target".to_owned(),
                at: 50,
                retention_policy: policy_digest,
                retention_expires: *exp,
            };
            // Recording twice must deduplicate in count_attributable.
            counter.record(&finding);
            counter.record(&finding);

            let stmt = finding_statement(&finding)
                .map_err(|err| TestCaseError::fail(format!("finding_statement failed: {err:?}")))?;
            prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);

            if query_now <= *exp {
                expected_live.insert((*tid, *digest));
            }
        }

        let live_count = counter.count_attributable("peer-target", query_now);
        prop_assert_eq!(live_count, expected_live.len() as u32);
        prop_assert_eq!(counter.count_attributable("other-peer", query_now), 0);
        prop_assert_eq!(
            counter.meets_threshold("peer-target", live_count, query_now),
            true
        );
        prop_assert_eq!(
            counter.meets_threshold("peer-target", live_count + 1, query_now),
            false
        );

        let before_len = counter.len();
        let pruned = counter.prune_expired(query_now);
        prop_assert_eq!(counter.len() + pruned, before_len);
        // Pruning must not change the live attributable count at query_now.
        prop_assert_eq!(counter.count_attributable("peer-target", query_now), live_count);
    }
}

#[test]
fn b29_verdict_and_error_labels_are_non_empty_and_distinct() {
    let verdict_labels = [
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
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::Authorization,
        ))
        .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Interval))
            .label(),
        Verdict::InsufficientEvidence(InsufficientReason::Dimension(
            MismatchDimension::ClaimSemantics,
        ))
        .label(),
    ];
    let unique: BTreeSet<&str> = verdict_labels.into_iter().collect();
    assert_eq!(unique.len(), verdict_labels.len());
    for label in unique {
        assert!(!label.is_empty());
    }

    let err_labels = [
        CommitmentError::EmptyRecipients.label(),
        CommitmentError::TooManyRecipients { len: 2048 }.label(),
        CommitmentError::InvalidInterval.label(),
        CommitmentError::BadSignature.label(),
        CommitmentError::NotYetValid.label(),
        CommitmentError::Expired.label(),
        CommitmentError::StatementTooLarge { len: 9999 }.label(),
    ];
    let unique_err: BTreeSet<&str> = err_labels.into_iter().collect();
    assert_eq!(unique_err.len(), err_labels.len());
}
