//! Property-based audit suite for `id_sync::federation::slices::b29_receipt_contradiction`
//! (Run 205, Refs #10266, Refs #9110).
//!
//! Covers:
//! - `RecipientSet::Exact` canonical Merkle root permutation and duplicate invariance,
//!   plus empty-set zero-root and `RecipientSet::Root` single-leaf membership verification.
//! - `CommitmentBody::canonical_bytes` domain separation, determinism, and field sensitivity.
//! - `verify_commitment` shape, interval, signer-binding, signature, and validity bounds.
//! - `evaluate_commitments` dimension-mismatch precedence (`ObjectDigest`, `Scope`, `Policy`,
//!   `Authorization`, `Interval`) versus `DivergentCommitments` and `Consistent` verdicts.
//! - `ContradictionCounter` per-object deduplication, threshold checks, liveness boundary,
//!   and `prune_expired` storage bounding.
//! - `finding_statement`, `finding_claim_body`, `publish_finding`, and telemetry labels.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{ClaimLog, EventKind, MAX_STATEMENT_BYTES};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, DEFAULT_COLLUSION_THRESHOLD, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MAX_RECIPIENTS, MembershipProof, MismatchDimension, RecipientSet, Verdict,
    evaluate_commitments, finding_claim_body, finding_statement, publish_finding, sign_commitment,
    verify_commitment,
};
use proptest::prelude::*;

fn make_signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn bind_signer(
    registry: &mut BindingRegistry,
    identity: &str,
    verifying_key: [u8; 32],
) -> Result<(), TestCaseError> {
    registry
        .bind(identity, verifying_key)
        .map_err(|err| TestCaseError::fail(format!("binding failed for {identity}: {err:?}")))
}

#[allow(clippy::too_many_arguments)]
fn build_commitment_body(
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn recipient_set_exact_root_is_permutation_and_duplicate_invariant(
        mut keys in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        probe in any::<[u8; 32]>(),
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

        // Single-leaf root proof must verify for the leaf itself and reject any other key.
        let single = RecipientSet::Exact(vec![probe]);
        let single_root = single.root();
        let root_set = RecipientSet::Root {
            root: single_root,
            proof: MembershipProof {
                leaf_key: probe,
                path: Vec::new(),
            },
        };
        prop_assert_eq!(root_set.root(), single_root);
        prop_assert!(root_set.contains(&probe));

        let mut other = probe;
        other[0] ^= 0x01;
        prop_assert!(!root_set.contains(&other));
    }

    #[test]
    fn verify_commitment_enforces_shape_interval_binding_signature_and_validity(
        signer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        valid_from in 100_u64..=10_000_u64,
        span in 1_u64..=1_000_u64,
        scope in "[a-z][a-z0-9._-]{0,15}",
    ) {
        let sk = make_signing_key(signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let other_sk = make_signing_key(other_seed);
        let other_vk = other_sk.verifying_key().to_bytes();
        prop_assume!(vk != other_vk);

        let valid_until = valid_from + span;
        let retention_expires = valid_until + 600;
        let mut registry = BindingRegistry::new();
        bind_signer(&mut registry, "peer-alpha", vk)?;

        let valid_body = build_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient_key]),
            &scope,
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires,
            "peer-alpha",
            vk,
        );
        let canonical = valid_body.canonical_bytes();
        prop_assert!(canonical.starts_with(COMMITMENT_DOMAIN));
        prop_assert_eq!(canonical, valid_body.canonical_bytes());

        let signed = sign_commitment(&valid_body, &sk);
        let verified = verify_commitment(&registry, &signed, valid_from)
            .map_err(|err| TestCaseError::fail(format!("expected valid commitment: {err:?}")))?;
        prop_assert_eq!(&verified.commitment, &signed);

        // Inclusive end boundary is valid; before start or after end is rejected.
        let verified_at_end = verify_commitment(&registry, &signed, valid_until)
            .map_err(|err| TestCaseError::fail(format!("expected inclusive end valid: {err:?}")))?;
        prop_assert_eq!(&verified_at_end.commitment, &signed);
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Corrupted signature fails with BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_commitment(&registry, &bad_sig, valid_from),
            Err(CommitmentError::BadSignature)
        );

        // Empty recipient set fails before signature/validity checks.
        let mut empty_body = valid_body.clone();
        empty_body.recipients = RecipientSet::Exact(Vec::new());
        let empty_signed = sign_commitment(&empty_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        // Inverted validity interval fails with InvalidInterval.
        let mut inverted_body = valid_body.clone();
        inverted_body.valid_from = valid_until + 1;
        inverted_body.valid_until = valid_from;
        let inverted_signed = sign_commitment(&inverted_body, &sk);
        prop_assert_eq!(
            verify_commitment(&registry, &inverted_signed, valid_from),
            Err(CommitmentError::InvalidInterval)
        );

        // Unbound signer key fails with Binding(_).
        let mut unbound_body = valid_body;
        unbound_body.signer_key = other_vk;
        let unbound_signed = sign_commitment(&unbound_body, &other_sk);
        let Err(CommitmentError::Binding(_)) = verify_commitment(&registry, &unbound_signed, valid_from) else {
            return Err(TestCaseError::fail("expected Binding error for unbound key"));
        };
    }

    #[test]
    fn evaluate_commitments_separates_dimension_mismatches_from_divergence(
        signer_seed in any::<[u8; 32]>(),
        recipient_a in any::<[u8; 32]>(),
        recipient_b in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        valid_from in 1_000_u64..=10_000_u64,
        span in 5_u64..=500_u64,
    ) {
        prop_assume!(recipient_a != recipient_b);

        let sk = make_signing_key(signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let valid_until = valid_from + span;
        let retention_expires = valid_until + 600;

        let mut registry = BindingRegistry::new();
        bind_signer(&mut registry, "peer-committer", vk)?;

        let base_body = build_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![recipient_a]),
            "scope/main",
            policy_digest,
            authorization,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires,
            "peer-committer",
            vk,
        );
        let base_signed = sign_commitment(&base_body, &sk);
        let base_verified = verify_commitment(&registry, &base_signed, valid_from)
            .map_err(|err| TestCaseError::fail(format!("base verify failed: {err:?}")))?;

        // Identical commitments are consistent.
        let (same_verdict, same_finding) = evaluate_commitments(&base_verified, &base_verified);
        prop_assert_eq!(
            same_verdict,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(!same_verdict.is_contradiction());
        prop_assert!(same_finding.is_none());

        // Different recipient set under identical binding dimensions is DivergentCommitments.
        let mut div_body = base_body.clone();
        div_body.recipients = RecipientSet::Exact(vec![recipient_a, recipient_b]);
        let div_verified = verify_commitment(&registry, &sign_commitment(&div_body, &sk), valid_from)
            .map_err(|err| TestCaseError::fail(format!("div verify failed: {err:?}")))?;
        let (div_verdict, div_finding) = evaluate_commitments(&base_verified, &div_verified);
        prop_assert_eq!(
            div_verdict,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        prop_assert!(div_verdict.is_contradiction());
        let Some(finding) = div_finding else {
            return Err(TestCaseError::fail("expected Some(Contradiction) on divergence"));
        };
        prop_assert_eq!(finding.peer, "peer-committer");
        prop_assert_eq!(finding.transfer_id, transfer_id);

        // Single-dimension mismatches each yield their exact MismatchDimension.
        let mut diff_transfer = div_body.clone();
        diff_transfer.transfer_id[0] ^= 0x01;
        let diff_transfer_v =
            verify_commitment(&registry, &sign_commitment(&diff_transfer, &sk), valid_from)
                .map_err(|err| TestCaseError::fail(format!("transfer verify failed: {err:?}")))?;
        prop_assert_eq!(
            evaluate_commitments(&base_verified, &diff_transfer_v).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ObjectDigest
            ))
        );

        let mut diff_scope = div_body.clone();
        diff_scope.scope = "scope/other".to_owned();
        let diff_scope_v =
            verify_commitment(&registry, &sign_commitment(&diff_scope, &sk), valid_from)
                .map_err(|err| TestCaseError::fail(format!("scope verify failed: {err:?}")))?;
        prop_assert_eq!(
            evaluate_commitments(&base_verified, &diff_scope_v).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );

        let mut diff_policy = div_body.clone();
        diff_policy.policy_digest[0] ^= 0x01;
        let diff_policy_v =
            verify_commitment(&registry, &sign_commitment(&diff_policy, &sk), valid_from)
                .map_err(|err| TestCaseError::fail(format!("policy verify failed: {err:?}")))?;
        prop_assert_eq!(
            evaluate_commitments(&base_verified, &diff_policy_v).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Policy))
        );

        let mut diff_auth = div_body.clone();
        diff_auth.authorization[0] ^= 0x01;
        let diff_auth_v =
            verify_commitment(&registry, &sign_commitment(&diff_auth, &sk), valid_from)
                .map_err(|err| TestCaseError::fail(format!("auth verify failed: {err:?}")))?;
        prop_assert_eq!(
            evaluate_commitments(&base_verified, &diff_auth_v).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Authorization
            ))
        );

        let mut diff_interval = div_body;
        diff_interval.valid_from = valid_until + 10;
        diff_interval.valid_until = valid_until + 20;
        let diff_interval_v = verify_commitment(
            &registry,
            &sign_commitment(&diff_interval, &sk),
            diff_interval.valid_from,
        )
        .map_err(|err| TestCaseError::fail(format!("interval verify failed: {err:?}")))?;
        prop_assert_eq!(
            evaluate_commitments(&base_verified, &diff_interval_v).0,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::Interval
            ))
        );
    }

    #[test]
    fn contradiction_counter_deduplicates_prunes_and_publishes_to_claim_log(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        objects in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>(), 100_u64..=500_u64), 1..=10),
        now in 50_u64..=600_u64,
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let mut expected_live = BTreeSet::new();
        let mut last_finding = None;
        for (transfer_id, payload_digest, retention_expires) in &objects {
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *transfer_id,
                payload_digest: *payload_digest,
                peer: "peer-target".to_owned(),
                at: 50,
                retention_policy: [0x42; 32],
                retention_expires: *retention_expires,
            };
            prop_assert_eq!(finding.is_live(now), now <= *retention_expires);
            // Record twice to prove re-reports of the same object deduplicate.
            counter.record(&finding);
            counter.record(&finding);
            if now <= *retention_expires {
                expected_live.insert((*transfer_id, *payload_digest));
            }
            last_finding = Some(finding);
        }

        let expected_count = u32::try_from(expected_live.len())
            .map_err(|err| TestCaseError::fail(format!("expected count overflow: {err}")))?;
        prop_assert_eq!(counter.count_attributable("peer-target", now), expected_count);
        prop_assert_eq!(counter.count_attributable("peer-other", now), 0);
        prop_assert_eq!(
            counter.meets_threshold("peer-target", DEFAULT_COLLUSION_THRESHOLD, now),
            expected_count >= DEFAULT_COLLUSION_THRESHOLD
        );

        let before_prune = counter.len();
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(counter.len() + pruned, before_prune);
        prop_assert_eq!(counter.count_attributable("peer-target", now), expected_count);

        // Verify finding_statement framing, finding_claim_body, and ClaimLog publication.
        if let Some(finding) = last_finding {
            let stmt = finding_statement(&finding)
                .map_err(|err| TestCaseError::fail(format!("finding_statement failed: {err:?}")))?;
            prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
            prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);

            let author_sk = make_signing_key(author_seed);
            let author_vk = author_sk.verifying_key().to_bytes();
            let claim_body = finding_claim_body(&finding, event_id, "auditor", &author_vk, 55)
                .map_err(|err| TestCaseError::fail(format!("finding_claim_body failed: {err:?}")))?;
            prop_assert_eq!(claim_body.kind, EventKind::Claim);
            prop_assert_eq!(&claim_body.subject, &finding.peer);
            prop_assert!(claim_body.in_reply_to.is_none());

            let mut registry = BindingRegistry::new();
            bind_signer(&mut registry, "auditor", author_vk)?;
            let mut log = ClaimLog::new();
            let published_id =
                publish_finding(&mut log, &registry, &finding, event_id, "auditor", &author_sk, 55)
                    .map_err(|err| TestCaseError::fail(format!("publish_finding failed: {err:?}")))?;
            prop_assert_eq!(published_id, event_id);

            // Oversized peer string triggers StatementTooLarge.
            let mut oversized = finding;
            oversized.peer = "p".repeat(MAX_STATEMENT_BYTES + 1);
            let Err(CommitmentError::StatementTooLarge { len }) = finding_statement(&oversized) else {
                return Err(TestCaseError::fail("expected StatementTooLarge"));
            };
            prop_assert!(len > MAX_STATEMENT_BYTES);
        }
    }
}

#[test]
fn b29_constants_and_telemetry_labels_are_distinct() {
    assert_eq!(MAX_RECIPIENTS, 1024);
    let dim_labels: BTreeSet<&str> = [
        MismatchDimension::ObjectDigest,
        MismatchDimension::Scope,
        MismatchDimension::Policy,
        MismatchDimension::Interval,
        MismatchDimension::Authorization,
        MismatchDimension::ClaimSemantics,
    ]
    .into_iter()
    .map(MismatchDimension::label)
    .collect();
    assert_eq!(dim_labels.len(), 6);

    let err_labels: BTreeSet<&str> = [
        CommitmentError::EmptyRecipients,
        CommitmentError::TooManyRecipients { len: 1025 },
        CommitmentError::InvalidInterval,
        CommitmentError::BadSignature,
        CommitmentError::NotYetValid,
        CommitmentError::Expired,
        CommitmentError::StatementTooLarge { len: 9999 },
    ]
    .iter()
    .map(CommitmentError::label)
    .collect();
    assert_eq!(err_labels.len(), 7);
}
