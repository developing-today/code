#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::graph_index` codec functions
//! (`src/graph_index/codec.rs`).
//!
//! Covers:
//! - Primary triple `row_key` / `decode_row` bijective round-trip across `Spo`, `Pos`, `Osp`.
//! - `plan(&Pattern)` order routing and prefix-matching invariant across all 8 fixed/open masks.
//! - Secondary index key/value round-trips and lexicographic order preservation for
//!   `TypeTimeEntry`, `AuthorSeqEntry`, `WillowEntry`, and `RetractionEntry`.
//! - Fail-closed corruption rejection on malformed bytes, oversized fields, and wrong value sizes.

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, IndexError, IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Order, Pattern, RetractionEntry, TypeTimeEntry, WILLOW_VALUE_BYTES,
    WillowEntry, author_seq_key, decode_author_seq, decode_retraction, decode_row,
    decode_type_time, decode_willow_3d, plan, retraction_key, row_key, type_time_key,
    willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_bytes(max_len: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=max_len)
}

fn arb_assertion_key() -> impl Strategy<Value = AssertionKey> {
    (arb_id32(), any::<u32>()).prop_map(|(record, index)| AssertionKey { record, index })
}

fn arb_indexed_triple() -> impl Strategy<Value = IndexedTriple> {
    (
        arb_assertion_key(),
        arb_id32(),
        arb_bytes(32),
        arb_bytes(32),
        arb_bytes(32),
    )
        .prop_map(|(key, graph, subject, predicate, object)| IndexedTriple {
            key,
            graph,
            subject,
            predicate,
            object,
        })
}

fn arb_type_time_entry() -> impl Strategy<Value = TypeTimeEntry> {
    (
        arb_id32(),
        arb_bytes(48),
        any::<u64>(),
        arb_bytes(48),
        arb_assertion_key(),
        arb_bytes(64),
    )
        .prop_map(
            |(graph, type_tag, created_or_seq, subject_id, key, summary_bytes)| TypeTimeEntry {
                graph,
                type_tag,
                created_or_seq,
                subject_id,
                key,
                summary_bytes,
            },
        )
}

fn arb_author_seq_entry() -> impl Strategy<Value = AuthorSeqEntry> {
    (arb_id32(), arb_id32(), any::<u64>(), arb_assertion_key()).prop_map(
        |(graph, author_pk, seq, key)| AuthorSeqEntry {
            graph,
            author_pk,
            seq,
            key,
        },
    )
}

fn arb_willow_entry() -> impl Strategy<Value = WillowEntry> {
    (
        arb_id32(),
        arb_id32(),
        arb_bytes(64),
        any::<u64>(),
        arb_id32(),
        arb_id32(),
        any::<u64>(),
        arb_id32(),
    )
        .prop_map(
            |(
                namespace_id,
                subspace_id,
                path,
                timestamp,
                record,
                payload_digest,
                payload_len,
                auth_ref,
            )| WillowEntry {
                namespace_id,
                subspace_id,
                path,
                timestamp,
                record,
                payload_digest,
                payload_len,
                auth_ref,
            },
        )
}

fn arb_retraction_entry() -> impl Strategy<Value = RetractionEntry> {
    (
        arb_id32(),
        arb_id32(),
        prop::option::of(any::<u32>()),
        arb_id32(),
    )
        .prop_map(
            |(graph, target_record, target_index, retraction_record)| RetractionEntry {
                graph,
                target_record,
                target_index,
                retraction_record,
            },
        )
}

proptest! {
    #[test]
    fn primary_triple_round_trips_across_all_orders(triple in arb_indexed_triple()) {
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order).expect("encoded primary key must decode");
            prop_assert_eq!(decoded, triple.clone());
        }
    }

    #[test]
    fn plan_routes_all_eight_masks_and_prefixes_matching_rows(
        triple in arb_indexed_triple(),
        fix_s in any::<bool>(),
        fix_p in any::<bool>(),
        fix_o in any::<bool>(),
    ) {
        let pattern = Pattern {
            graph: triple.graph,
            subject: fix_s.then(|| triple.subject.clone()),
            predicate: fix_p.then(|| triple.predicate.clone()),
            object: fix_o.then(|| triple.object.clone()),
        };
        let (order, prefix) = plan(&pattern);
        let expected_order = match (fix_s, fix_p, fix_o) {
            (true, true, true)
            | (true, true, false)
            | (true, false, false)
            | (false, false, false) => Order::Spo,
            (false, true, true) | (false, true, false) => Order::Pos,
            (true, false, true) | (false, false, true) => Order::Osp,
        };
        prop_assert_eq!(order, expected_order);

        let full_key = row_key(&triple, order);
        prop_assert!(full_key.starts_with(&prefix));
    }

    #[test]
    fn type_time_round_trips_and_preserves_timestamp_order(
        entry in arb_type_time_entry(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let key = type_time_key(&entry);
        let decoded = decode_type_time(&key, &entry.summary_bytes)
            .expect("encoded type_time entry must decode");
        prop_assert_eq!(decoded, entry.clone());

        if t1 != t2 {
            let mut a = entry.clone();
            let mut b = entry;
            a.created_or_seq = t1.min(t2);
            b.created_or_seq = t1.max(t2);
            prop_assert!(type_time_key(&a) < type_time_key(&b));
        }
    }

    #[test]
    fn author_seq_round_trips_and_preserves_seq_order(
        entry in arb_author_seq_entry(),
        s1 in any::<u64>(),
        s2 in any::<u64>(),
    ) {
        let key = author_seq_key(&entry);
        let decoded = decode_author_seq(&key).expect("encoded author_seq key must decode");
        prop_assert_eq!(decoded, entry);

        if s1 != s2 {
            let mut a = entry;
            let mut b = entry;
            a.seq = s1.min(s2);
            b.seq = s1.max(s2);
            prop_assert!(author_seq_key(&a) < author_seq_key(&b));
        }
    }

    #[test]
    fn willow_3d_round_trips_preserves_timestamp_order_and_enforces_value_len(
        entry in arb_willow_entry(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        bad_len in (0_usize..128).prop_filter("not 72", |n| *n != WILLOW_VALUE_BYTES),
    ) {
        let key = willow_3d_key(&entry);
        let val = willow_3d_value(&entry);
        prop_assert_eq!(val.len(), WILLOW_VALUE_BYTES);
        let decoded = decode_willow_3d(&key, &val).expect("encoded willow_3d entry must decode");
        prop_assert_eq!(decoded, entry.clone());

        let bad_val = vec![0_u8; bad_len];
        prop_assert!(matches!(
            decode_willow_3d(&key, &bad_val),
            Err(IndexError::Corrupt { .. })
        ), "expected the asserted condition to hold");

        if t1 != t2 {
            let mut a = entry.clone();
            let mut b = entry;
            a.timestamp = t1.min(t2);
            b.timestamp = t1.max(t2);
            prop_assert!(willow_3d_key(&a) < willow_3d_key(&b));
        }
    }

    #[test]
    fn retraction_round_trips_for_assertion_and_whole_record(entry in arb_retraction_entry()) {
        let key = retraction_key(&entry);
        let decoded = decode_retraction(&key).expect("encoded retraction key must decode");
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn decoders_never_panic_on_arbitrary_bytes(
        raw_key in arb_bytes(96),
        raw_val in arb_bytes(96),
    ) {
        for order in Order::ALL {
            let _ = decode_row(&raw_key, order);
        }
        let _ = decode_type_time(&raw_key, &raw_val);
        let _ = decode_author_seq(&raw_key);
        let _ = decode_willow_3d(&raw_key, &raw_val);
        let _ = decode_retraction(&raw_key);
    }

    #[test]
    fn oversized_type_tag_summary_and_willow_path_fail_closed(
        base_tt in arb_type_time_entry(),
        base_w in arb_willow_entry(),
    ) {
        let mut big_tag = base_tt.clone();
        big_tag.type_tag = vec![0xAA; MAX_TYPE_TAG_BYTES + 1];
        prop_assert!(matches!(
            decode_type_time(&type_time_key(&big_tag), &[]),
            Err(IndexError::Corrupt { .. })
        ), "expected the asserted condition to hold");

        let big_summary = vec![0xBB; MAX_SUMMARY_BYTES + 1];
        prop_assert!(matches!(
            decode_type_time(&type_time_key(&base_tt), &big_summary),
            Err(IndexError::Corrupt { .. })
        ), "expected the asserted condition to hold");

        let mut big_path = base_w;
        big_path.path = vec![0xCC; MAX_WILLOW_PATH_BYTES + 1];
        let val = willow_3d_value(&big_path);
        prop_assert!(matches!(
            decode_willow_3d(&willow_3d_key(&big_path), &val),
            Err(IndexError::Corrupt { .. })
        ), "expected the asserted condition to hold");
    }
}
