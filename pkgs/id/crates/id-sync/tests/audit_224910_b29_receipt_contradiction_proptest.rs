//! Property-based tests for `id_sync::federation::slices::b29_receipt_contradiction`.
//!
//! Covers `RecipientSet::Exact` permutation and duplicate invariance, `RecipientSet::Root`
//! witness verification and tamper rejection, `Contradiction::is_live` retention boundary,
//! `ContradictionCounter` deduplication/expiry/threshold/pruning invariants,
//! `finding_statement` domain separation and determinism, and low-cardinality label stability.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b29_receipt_contradiction::{
    Contradiction, ContradictionCase, ContradictionCounter, FINDING_STATEMENT_DOMAIN,
    InsufficientReason, MembershipProof, MismatchDimension, RecipientSet, Verdict,
    finding_statement,
};
use proptest::prelude::*;

fn arb_case() -> impl Strategy<Value = ContradictionCase> {
    prop_oneof![
        Just(ContradictionCase::NonMemberAdmission),
        Just(ContradictionCase::DivergentCommitments),
    ]
}

fn arb_mismatch_dim() -> impl Strategy<Value = MismatchDimension> {
    prop_oneof![
        Just(MismatchDimension::ObjectDigest),
        Just(MismatchDimension::Scope),
        Just(MismatchDimension::Policy),
        Just(MismatchDimension::Interval),
        Just(MismatchDimension::Authorization),
        Just(MismatchDimension::ClaimSemantics),
    ]
}

proptest! {
    #[test]
    fn recipient_set_exact_root_is_order_and_duplicate_invariant(
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..16),
        probe in prop::array::uniform32(any::<u8>())
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();

        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);

        let set_orig = RecipientSet::Exact(keys.clone());
        let set_rev = RecipientSet::Exact(reversed);
        let set_dup = RecipientSet::Exact(duplicated);

        prop_assert_eq!(set_orig.root(), set_rev.root());
        prop_assert_eq!(set_orig.root(), set_dup.root());

        for k in &keys {
            prop_assert!(set_orig.contains(k));
            prop_assert!(set_rev.contains(k));
            prop_assert!(set_dup.contains(k));
        }
        prop_assert_eq!(set_orig.contains(&probe), keys.contains(&probe));
    }

    #[test]
    fn recipient_set_root_single_leaf_accepts_exact_key_and_rejects_tampered(
        key in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
        flip_idx in 0usize..32
    ) {
        let exact = RecipientSet::Exact(vec![key]);
        let root = exact.root();

        let root_set = RecipientSet::Root {
            root,
            proof: MembershipProof {
                leaf_key: key,
                path: Vec::new(),
            },
        };
        prop_assert_eq!(root_set.root(), root);
        prop_assert!(root_set.contains(&key));
        if other != key {
            prop_assert!(!root_set.contains(&other));
        }

        let mut bad_root = root;
        bad_root[flip_idx] ^= 0x01;
        let tampered = RecipientSet::Root {
            root: bad_root,
            proof: MembershipProof {
                leaf_key: key,
                path: Vec::new(),
            },
        };
        prop_assert!(!tampered.contains(&key));
    }

    #[test]
    fn contradiction_is_live_exact_retention_boundary(
        case in arb_case(),
        transfer_id in prop::array::uniform32(any::<u8>()),
        payload_digest in prop::array::uniform32(any::<u8>()),
        retention_policy in prop::array::uniform32(any::<u8>()),
        at in 0u64..100_000,
        expires in 1u64..100_000,
        now in 0u64..150_000
    ) {
        let finding = Contradiction {
            case,
            transfer_id,
            payload_digest,
            peer: "peer.example".to_owned(),
            at,
            retention_policy,
            retention_expires: expires,
        };
        prop_assert_eq!(finding.is_live(now), now <= expires);
        prop_assert!(finding.is_live(expires));
        prop_assert!(!finding.is_live(expires.saturating_add(1)));
    }

    #[test]
    fn counter_deduplicates_objects_respects_expiry_and_prunes_accurately(
        entries in prop::collection::vec(
            (
                prop_oneof![Just("alice".to_owned()), Just("bob".to_owned())],
                0u8..6,
                0u8..6,
                0u64..500,
                arb_case(),
            ),
            0..32
        ),
        now in 0u64..500,
        threshold in 0u32..10
    ) {
        let mut counter = ContradictionCounter::new();
        prop_assert!(counter.is_empty());

        let mut expected_alice = BTreeSet::new();
        let mut expected_bob = BTreeSet::new();
        let mut expected_expired = 0usize;

        for (peer, t_byte, p_byte, expires, case) in &entries {
            let finding = Contradiction {
                case: *case,
                transfer_id: [*t_byte; 32],
                payload_digest: [*p_byte; 32],
                peer: peer.clone(),
                at: 0,
                retention_policy: [0u8; 32],
                retention_expires: *expires,
            };
            counter.record(&finding);

            if now <= *expires {
                if peer == "alice" {
                    expected_alice.insert((*t_byte, *p_byte));
                } else {
                    expected_bob.insert((*t_byte, *p_byte));
                }
            } else {
                expected_expired += 1;
            }
        }

        prop_assert_eq!(counter.len(), entries.len());
        prop_assert_eq!(counter.is_empty(), entries.is_empty());

        let alice_count = counter.count_attributable("alice", now);
        let bob_count = counter.count_attributable("bob", now);
        prop_assert_eq!(alice_count as usize, expected_alice.len());
        prop_assert_eq!(bob_count as usize, expected_bob.len());
        prop_assert_eq!(
            counter.meets_threshold("alice", threshold, now),
            alice_count >= threshold
        );
        prop_assert_eq!(
            counter.meets_threshold("bob", threshold, now),
            bob_count >= threshold
        );

        let pruned = counter.prune_expired(now);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(counter.len(), entries.len() - expected_expired);
        // Pruning never changes live attributable counts.
        prop_assert_eq!(counter.count_attributable("alice", now), alice_count);
        prop_assert_eq!(counter.count_attributable("bob", now), bob_count);
    }

    #[test]
    fn finding_statement_is_domain_separated_deterministic_and_field_sensitive(
        case in arb_case(),
        transfer_id in prop::array::uniform32(any::<u8>()),
        payload_digest in prop::array::uniform32(any::<u8>()),
        retention_policy in prop::array::uniform32(any::<u8>()),
        peer in "[a-z0-9.-]{1,32}",
        at in any::<u64>(),
        retention_expires in any::<u64>()
    ) {
        let finding = Contradiction {
            case,
            transfer_id,
            payload_digest,
            peer,
            at,
            retention_policy,
            retention_expires,
        };
        let s1 = finding_statement(&finding).expect("bounded finding renders");
        let s2 = finding_statement(&finding).expect("deterministic render");
        prop_assert_eq!(&s1, &s2);
        prop_assert!(s1.starts_with(FINDING_STATEMENT_DOMAIN));

        // Flipping case must alter the statement bytes.
        let mut flipped = finding;
        flipped.case = match flipped.case {
            ContradictionCase::NonMemberAdmission => ContradictionCase::DivergentCommitments,
            ContradictionCase::DivergentCommitments => ContradictionCase::NonMemberAdmission,
        };
        let s_flipped = finding_statement(&flipped).expect("flipped case renders");
        prop_assert_ne!(s1, s_flipped);
    }

    #[test]
    fn verdict_labels_and_is_contradiction_match_variants(
        case in arb_case(),
        dim in arb_mismatch_dim()
    ) {
        let v_pos = Verdict::Contradiction(case);
        prop_assert!(v_pos.is_contradiction());
        prop_assert_eq!(v_pos.label(), case.label());

        let v_consistent = Verdict::InsufficientEvidence(InsufficientReason::Consistent);
        prop_assert!(!v_consistent.is_contradiction());
        prop_assert_eq!(v_consistent.label(), "consistent");

        let v_none = Verdict::InsufficientEvidence(InsufficientReason::NoCounterpart);
        prop_assert!(!v_none.is_contradiction());
        prop_assert_eq!(v_none.label(), "no_counterpart");

        let v_dim = Verdict::InsufficientEvidence(InsufficientReason::Dimension(dim));
        prop_assert!(!v_dim.is_contradiction());
        prop_assert_eq!(v_dim.label(), dim.label());
    }
}
