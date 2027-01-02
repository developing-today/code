#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet` Merkle root order/duplicate invariance and membership,
//! `CommitmentBody::canonical_bytes` determinism, `ContradictionCounter`
//! deduplication/expiry/pruning/threshold checks, `finding_statement` domain
//! separation and bounds, and telemetry labels.

use std::collections::BTreeSet;

use id_sync::federation::slices::b19_signed_receipt::{Digest32, KeyBytes};
use id_sync::federation::slices::b27_claim_log::MAX_STATEMENT_BYTES;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, DEFAULT_COLLUSION_THRESHOLD, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MembershipProof, MismatchDimension, RecipientSet, TransferId, Verdict,
    finding_statement,
};
use proptest::prelude::*;

#[test]
fn telemetry_labels_and_verdict_classification() {
    let dim_labels: BTreeSet<&str> = [
        MismatchDimension::ObjectDigest.label(),
        MismatchDimension::Scope.label(),
        MismatchDimension::Policy.label(),
        MismatchDimension::Interval.label(),
        MismatchDimension::Authorization.label(),
        MismatchDimension::ClaimSemantics.label(),
    ]
    .into_iter()
    .collect();
    assert_eq!(dim_labels.len(), 6);
    assert!(dim_labels.iter().all(|label| !label.is_empty()));

    assert_eq!(InsufficientReason::Consistent.label(), "consistent");
    assert_eq!(InsufficientReason::NoCounterpart.label(), "no_counterpart");
    assert_eq!(
        InsufficientReason::Dimension(MismatchDimension::Scope).label(),
        "scope"
    );

    let v_non_member = Verdict::Contradiction(ContradictionCase::NonMemberAdmission);
    let v_divergent = Verdict::Contradiction(ContradictionCase::DivergentCommitments);
    let v_consistent = Verdict::InsufficientEvidence(InsufficientReason::Consistent);
    assert!(v_non_member.is_contradiction());
    assert!(v_divergent.is_contradiction());
    assert!(!v_consistent.is_contradiction());
    assert_eq!(v_non_member.label(), "non_member_admission");
    assert_eq!(v_divergent.label(), "divergent_commitments");
    assert_eq!(v_consistent.label(), "consistent");

    assert_eq!(CommitmentError::EmptyRecipients.label(), "empty_recipients");
    assert_eq!(
        CommitmentError::TooManyRecipients { len: 2048 }.label(),
        "too_many_recipients"
    );
    assert_eq!(CommitmentError::InvalidInterval.label(), "invalid_interval");
    assert_eq!(CommitmentError::BadSignature.label(), "bad_signature");
    assert_eq!(CommitmentError::NotYetValid.label(), "not_yet_valid");
    assert_eq!(CommitmentError::Expired.label(), "expired");
    assert_eq!(
        CommitmentError::StatementTooLarge { len: 9999 }.label(),
        "statement_too_large"
    );
}

proptest! {
    #[test]
    fn recipient_set_root_is_order_and_duplicate_invariant(
        keys in prop::collection::vec(any::<KeyBytes>(), 0..16),
        probe in any::<KeyBytes>(),
    ) {
        let exact = RecipientSet::Exact(keys.clone());

        let mut reversed = keys.clone();
        reversed.reverse();
        let exact_rev = RecipientSet::Exact(reversed);

        let mut duplicated = keys.clone();
        duplicated.extend(keys.iter().copied());
        let exact_dup = RecipientSet::Exact(duplicated);

        prop_assert_eq!(exact.root(), exact_rev.root());
        prop_assert_eq!(exact.root(), exact_dup.root());
        prop_assert_eq!(exact.contains(&probe), keys.contains(&probe));

        if keys.is_empty() {
            prop_assert_eq!(exact.root(), [0u8; 32]);
            prop_assert!(!exact.contains(&probe));
        }

        // Single-leaf Merkle root matches zero-path inclusion proof for the leaf key.
        let single_root = RecipientSet::Exact(vec![probe]).root();
        let proof_set = RecipientSet::Root {
            root: single_root,
            proof: MembershipProof {
                leaf_key: probe,
                path: Vec::new(),
            },
        };
        prop_assert_eq!(proof_set.root(), single_root);
        prop_assert!(proof_set.contains(&probe));
    }

    #[test]
    fn commitment_body_canonical_bytes_domain_prefixed_and_order_invariant(
        transfer_id in any::<TransferId>(),
        payload_digest in any::<Digest32>(),
        keys in prop::collection::vec(any::<KeyBytes>(), 1..8),
        scope in "[a-z0-9_/-]{1,24}",
        policy_digest in any::<Digest32>(),
        authorization in any::<Digest32>(),
        issued_at in 0u64..10_000,
        valid_from in 0u64..10_000,
        valid_span in 0u64..10_000,
        retention_policy in any::<Digest32>(),
        retention_expires in 0u64..20_000,
        signer in "[a-z0-9-]{1,24}",
        signer_key in any::<KeyBytes>(),
    ) {
        let valid_until = valid_from.saturating_add(valid_span);
        let body_a = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: RecipientSet::Exact(keys.clone()),
            scope: scope.clone(),
            policy_digest,
            authorization,
            issued_at,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires,
            signer: signer.clone(),
            signer_key,
        };

        let mut reordered = keys;
        reordered.reverse();
        if let Some(first) = reordered.first().copied() {
            reordered.push(first);
        }
        let body_b = CommitmentBody {
            recipients: RecipientSet::Exact(reordered),
            ..body_a.clone()
        };

        let bytes_a = body_a.canonical_bytes();
        let bytes_b = body_b.canonical_bytes();
        prop_assert!(bytes_a.starts_with(COMMITMENT_DOMAIN));
        prop_assert_eq!(bytes_a, bytes_b);
    }

    #[test]
    fn contradiction_counter_deduplicates_enforces_expiry_and_prunes(
        t1 in any::<TransferId>(),
        t2 in any::<TransferId>(),
        t3 in any::<TransferId>(),
        d1 in any::<Digest32>(),
        d2 in any::<Digest32>(),
        d3 in any::<Digest32>(),
        policy in any::<Digest32>(),
        expiry_early in 10u64..1_000,
        expiry_delta in 1u64..1_000,
        peer in "[a-z0-9-]{1,16}",
        other_peer in "[a-z0-9-]{1,16}",
    ) {
        prop_assume!(peer != other_peer);
        prop_assume!((t1, d1) != (t2, d2) && (t2, d2) != (t3, d3) && (t1, d1) != (t3, d3));

        let expiry_late = expiry_early.saturating_add(expiry_delta);
        let make = |transfer_id: TransferId,
                    payload_digest: Digest32,
                    p: &str,
                    retention_expires: u64| Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id,
            payload_digest,
            peer: p.to_owned(),
            at: 5,
            retention_policy: policy,
            retention_expires,
        };

        let f1 = make(t1, d1, &peer, expiry_early);
        let f2 = make(t2, d2, &peer, expiry_late);
        let f3 = make(t3, d3, &peer, expiry_late);
        let f_other = make(t1, d1, &other_peer, expiry_late);

        prop_assert!(f1.is_live(expiry_early));
        prop_assert!(!f1.is_live(expiry_early.saturating_add(1)));

        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());
        prop_assert_eq!(counter.len(), 0);

        // Re-reporting f1 must count only once toward attributable objects.
        counter.record(&f1);
        counter.record(&f1);
        counter.record(&f2);
        counter.record(&f3);
        counter.record(&f_other);
        prop_assert_eq!(counter.len(), 5);
        prop_assert!(!counter.is_empty());

        prop_assert_eq!(counter.count_attributable(&peer, expiry_early), 3);
        prop_assert!(counter.meets_threshold(&peer, DEFAULT_COLLUSION_THRESHOLD, expiry_early));
        prop_assert_eq!(counter.count_attributable(&other_peer, expiry_early), 1);

        // After expiry_early, f1 is excluded from counts and pruned.
        let after_early = expiry_early.saturating_add(1);
        prop_assert_eq!(counter.count_attributable(&peer, after_early), 2);
        prop_assert!(!counter.meets_threshold(&peer, DEFAULT_COLLUSION_THRESHOLD, after_early));

        let pruned = counter.prune_expired(after_early);
        prop_assert_eq!(pruned, 2);
        prop_assert_eq!(counter.len(), 3);

        // Pruning after expiry_late empties the counter completely.
        let after_late = expiry_late.saturating_add(1);
        let pruned_rest = counter.prune_expired(after_late);
        prop_assert_eq!(pruned_rest, 3);
        prop_assert!(counter.is_empty());
    }

    #[test]
    fn finding_statement_domain_separated_and_bounded(
        transfer_id in any::<TransferId>(),
        payload_digest in any::<Digest32>(),
        retention_policy in any::<Digest32>(),
        peer in "[a-z0-9-]{1,32}",
        at in 0u64..10_000,
        retention_expires in 0u64..20_000,
        divergent in any::<bool>(),
    ) {
        let case = if divergent {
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

        let stmt = finding_statement(&finding)
            .map_err(|err| TestCaseError::fail(format!("finding_statement failed: {err}")))?;
        prop_assert!(stmt.starts_with(FINDING_STATEMENT_DOMAIN));
        prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);
        prop_assert_eq!(
            finding_statement(&finding)
                .map_err(|err| TestCaseError::fail(format!("second call failed: {err}")))?,
            stmt
        );

        let oversized = Contradiction {
            peer: "x".repeat(MAX_STATEMENT_BYTES.saturating_add(1)),
            ..finding
        };
        let oversized_refused = matches!(
            finding_statement(&oversized),
            Err(CommitmentError::StatementTooLarge { .. })
        );
        prop_assert!(oversized_refused);
    }
}
