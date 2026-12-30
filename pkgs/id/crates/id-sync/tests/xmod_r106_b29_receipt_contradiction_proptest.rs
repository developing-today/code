//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction` (Run 106).
//!
//! Covers `RecipientSet` Merkle root permutation/duplicate invariance and
//! membership checks, `ContradictionCounter` deduplication/expiry/threshold/
//! pruning invariants, and `finding_statement` determinism, domain prefix,
//! case-tag separation, and `StatementTooLarge` bounds.
//!
//! Refs #4406

use std::collections::BTreeSet;

use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    FINDING_STATEMENT_DOMAIN, MembershipProof, RecipientSet, finding_statement,
};
use proptest::prelude::*;

fn arb_case() -> impl Strategy<Value = ContradictionCase> {
    prop_oneof![
        Just(ContradictionCase::NonMemberAdmission),
        Just(ContradictionCase::DivergentCommitments),
    ]
}

fn arb_contradiction() -> impl Strategy<Value = Contradiction> {
    (
        arb_case(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        "[a-z0-9_-]{1,24}",
        0_u64..=10_000,
        any::<[u8; 32]>(),
        0_u64..=20_000,
    )
        .prop_map(
            |(case, transfer_id, payload_digest, peer, at, retention_policy, retention_expires)| {
                Contradiction {
                    case,
                    transfer_id,
                    payload_digest,
                    peer,
                    at,
                    retention_policy,
                    retention_expires,
                }
            },
        )
}

proptest! {
    /// `RecipientSet::Exact::root` is invariant under key reordering and
    /// duplication, maps the empty set to `[0u8; 32]`, and `contains` matches
    /// exact set membership.
    #[test]
    fn prop_recipient_set_root_permutation_and_dedup_invariance(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        probe in any::<[u8; 32]>(),
    ) {
        let exact = RecipientSet::Exact(keys.clone());
        let mut reversed = keys.clone();
        reversed.reverse();
        let rev_set = RecipientSet::Exact(reversed);

        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);
        let dup_set = RecipientSet::Exact(duplicated);

        prop_assert_eq!(exact.root(), rev_set.root());
        prop_assert_eq!(exact.root(), dup_set.root());
        if keys.is_empty() {
            prop_assert_eq!(exact.root(), [0_u8; 32]);
        }
        prop_assert_eq!(exact.contains(&probe), keys.contains(&probe));

        // A single-key exact root matches an empty-path Root proof for that exact key.
        let singleton = RecipientSet::Exact(vec![probe]);
        let root_witness = RecipientSet::Root {
            root: singleton.root(),
            proof: MembershipProof {
                leaf_key: probe,
                path: Vec::new(),
            },
        };
        prop_assert!(root_witness.contains(&probe));
        let mut other = probe;
        other[0] ^= 0x01;
        prop_assert!(!root_witness.contains(&other));
    }

    /// `ContradictionCounter` deduplicates re-reported `(transfer_id,
    /// payload_digest)` pairs per peer, excludes expired findings, satisfies
    /// `meets_threshold == (count_attributable >= threshold)`, and pruning
    /// expired entries never changes `count_attributable(peer, now)`.
    #[test]
    fn prop_contradiction_counter_dedup_expiry_and_prune(
        findings in prop::collection::vec(arb_contradiction(), 0..=24),
        query_peer in "[a-z0-9_-]{1,24}",
        threshold in 0_u32..=10,
        now in 0_u64..=25_000,
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        for f in &findings {
            counter.record(f);
            // Re-record a duplicate to verify deduplication.
            counter.record(f);
        }
        prop_assert_eq!(counter.len(), findings.len() * 2);

        let mut expected_objects = BTreeSet::new();
        for f in &findings {
            if f.peer == query_peer && now <= f.retention_expires {
                expected_objects.insert((f.transfer_id, f.payload_digest));
            }
        }
        let expected_count = expected_objects.len() as u32;
        prop_assert_eq!(counter.count_attributable(&query_peer, now), expected_count);
        prop_assert_eq!(
            counter.meets_threshold(&query_peer, threshold, now),
            expected_count >= threshold
        );

        let expected_expired = findings
            .iter()
            .filter(|f| now > f.retention_expires)
            .count()
            * 2;
        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(counter.count_attributable(&query_peer, now), expected_count);
    }

    /// `finding_statement` is deterministic, prefixed with
    /// `FINDING_STATEMENT_DOMAIN`, distinguishes `ContradictionCase` variants,
    /// and rejects oversized peer strings with `CommitmentError::StatementTooLarge`.
    #[test]
    fn prop_finding_statement_determinism_separation_and_size_bound(
        finding in arb_contradiction(),
        extra_bytes in 1_024_usize..=2_048,
    ) {
        let Ok(stmt_a) = finding_statement(&finding) else {
            return Err(TestCaseError::fail("valid finding_statement failed"));
        };
        let Ok(stmt_b) = finding_statement(&finding) else {
            return Err(TestCaseError::fail("second finding_statement failed"));
        };
        prop_assert_eq!(&stmt_a, &stmt_b);
        prop_assert!(stmt_a.starts_with(FINDING_STATEMENT_DOMAIN));

        let mut flipped = finding.clone();
        flipped.case = match finding.case {
            ContradictionCase::NonMemberAdmission => ContradictionCase::DivergentCommitments,
            ContradictionCase::DivergentCommitments => ContradictionCase::NonMemberAdmission,
        };
        let Ok(stmt_flipped) = finding_statement(&flipped) else {
            return Err(TestCaseError::fail("flipped finding_statement failed"));
        };
        prop_assert_ne!(stmt_a, stmt_flipped);

        let mut oversized = finding;
        oversized.peer = "p".repeat(extra_bytes);
        let res = finding_statement(&oversized);
        prop_assert!(matches!(res, Err(CommitmentError::StatementTooLarge { .. })), "expected CommitmentError::StatementTooLarge");
    }
}
