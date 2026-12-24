//! Property-based tests for `b07_conflict_report`, `b15_peer_priority`, `b16_fanout_budget`, and `b19_signed_receipt`.
//!
//! Producer batch `20261224-180928` (Run 62, Rank #3).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b07_conflict_report::{
    VERSION_DOMAIN, VersionHeader, conflict_key,
};
use id_sync::federation::slices::b16_fanout_budget::{ChildAllocator, Dimension, Grant};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, ReceiptLedger, presence_response,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_b07_version_header_canonical_roundtrip_and_conflict_key_invariance(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).expect("encoded VersionHeader must decode");
        let expected_parents: Vec<[u8; 32]> = parents.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Order and duplication invariance of conflict_key
        let mut rev_duped = parents.clone();
        rev_duped.reverse();
        rev_duped.extend_from_slice(&parents);
        prop_assert_eq!(conflict_key(&parents), conflict_key(&rev_duped));

        // Corrupt domain prefix must fail decode
        let mut bad = encoded;
        bad[0] ^= 0xff;
        prop_assert!(VersionHeader::decode(&bad).is_none());
    }

    #[test]
    fn prop_b16_child_allocator_conservation_and_deadline(
        request_id in any::<[u8; 32]>(),
        hops in 1u64..=8,
        work in 10u64..=1_000,
        bytes in 100u64..=10_000,
        deadline in 100u64..=10_000,
        spend_work in 0u64..=500,
        child_work in 1u64..=500,
    ) {
        let mut vector = BTreeMap::new();
        vector.insert(Dimension::Hops, hops);
        vector.insert(Dimension::Work, work);
        vector.insert(Dimension::Bytes, bytes);

        let grant = Grant {
            request_id,
            vector,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        let mut delta = BTreeMap::new();
        delta.insert(Dimension::Work, spend_work);
        let consume_res = alloc.consume(&delta, deadline - 1);
        let expected_work = if spend_work <= work {
            prop_assert!(consume_res.is_ok());
            work - spend_work
        } else {
            prop_assert!(consume_res.is_err());
            work
        };
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0), expected_work);

        let mut child_vec = BTreeMap::new();
        child_vec.insert(Dimension::Work, child_work);
        let alloc_res = alloc.allocate("peer-a", child_vec, deadline - 1);
        if child_work <= expected_work {
            let child_grant = alloc_res.expect("within-budget child allocation must succeed");
            prop_assert_eq!(child_grant.deadline, deadline);
            prop_assert_eq!(
                alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
                expected_work - child_work
            );
        } else {
            prop_assert!(alloc_res.is_err());
        }
    }

    #[test]
    fn prop_b19_presence_response_determinism_and_sensitivity(
        c1 in any::<[u8; 32]>(),
        c2 in any::<[u8; 32]>(),
        data1 in prop::collection::vec(any::<u8>(), 0..=128),
        data2 in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let r1 = presence_response(&c1, &data1);
        prop_assert_eq!(r1, presence_response(&c1, &data1));
        if c1 != c2 || data1 != data2 {
            prop_assert_ne!(r1, presence_response(&c2, &data2));
        }
    }
}

#[test]
fn b19_assertions_and_empty_ledger() {
    let labels: BTreeSet<&str> = Assertion::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(labels.len(), 3);
    let ledger = ReceiptLedger::new();
    assert!(ledger.is_empty());
    assert_eq!(ledger.len(), 0);
}
