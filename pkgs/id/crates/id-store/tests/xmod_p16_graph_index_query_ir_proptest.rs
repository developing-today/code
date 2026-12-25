//! Phase 16 Part 4 cross-module property-based integration tests for
//! `graph_index` (`mod.rs`, `codec.rs`, `secondary.rs`, `types.rs`) and
//! `graph_query_ir` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, INDEX_SCHEMA, Order, Pattern, ROW_CEILING, RetractionEntry,
    TypeTimeEntry, WillowEntry, author_seq_key, decode_author_seq, decode_retraction,
    decode_type_time, decode_willow_3d, plan, retraction_key, type_time_key, willow_3d_key,
    willow_3d_value,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_graph_index_secondary_codecs_roundtrip(
        graph in any::<[u8; 32]>(),
        type_id in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        target in any::<[u8; 32]>(),
        assertion_id in any::<[u8; 32]>(),
        timestamp_ms in any::<u64>(),
        seq in any::<u64>(),
        subspace in any::<[u8; 32]>(),
        path in proptest::collection::vec(0x61u8..=0x7au8, 1..=32),
        payload_digest in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
        auth_ref in any::<[u8; 32]>(),
    ) {
        prop_assert!(ROW_CEILING > 0);
        prop_assert!(INDEX_SCHEMA > 0);

        // Current codec shape: entries carry an AssertionKey (record,
        // index); type-time values ride in the entry's summary bytes and
        // decode takes (key, value).
        let tt_entry = TypeTimeEntry {
            graph,
            type_tag: type_id.to_vec(),
            created_or_seq: timestamp_ms,
            subject_id: assertion_id.to_vec(),
            key: AssertionKey {
                record: assertion_id,
                index: 0,
            },
            summary_bytes: target.to_vec(),
        };
        let tt_key = type_time_key(&tt_entry);
        prop_assert_eq!(
            decode_type_time(&tt_key, &tt_entry.summary_bytes).unwrap(),
            tt_entry
        );

        let as_entry = AuthorSeqEntry {
            graph,
            author_pk: author,
            seq,
            key: AssertionKey {
                record: assertion_id,
                index: 0,
            },
        };
        let as_key = author_seq_key(&as_entry);
        prop_assert_eq!(decode_author_seq(&as_key).unwrap(), as_entry);

        let ret_entry = RetractionEntry {
            graph,
            target_record: target,
            target_index: Some(0),
            retraction_record: assertion_id,
        };
        let ret_key = retraction_key(&ret_entry);
        prop_assert_eq!(decode_retraction(&ret_key).unwrap(), ret_entry);

        let w_entry = WillowEntry {
            namespace_id: graph,
            subspace_id: subspace,
            path,
            timestamp: timestamp_ms,
            record: assertion_id,
            payload_digest,
            payload_len,
            auth_ref,
        };
        let w_key = willow_3d_key(&w_entry);
        let w_val = willow_3d_value(&w_entry);
        prop_assert_eq!(decode_willow_3d(&w_key, &w_val).unwrap(), w_entry);
    }

    #[test]
    fn prop_graph_index_plan_selects_consistent_order(
        s in prop::option::of(any::<[u8; 32]>()),
        p in prop::option::of(any::<[u8; 32]>()),
        o in prop::option::of(any::<[u8; 32]>()),
        graph in any::<[u8; 32]>(),
    ) {
        let pat = Pattern {
            graph,
            subject: s.map(<[u8; 32]>::to_vec),
            predicate: p.map(<[u8; 32]>::to_vec),
            object: o.map(<[u8; 32]>::to_vec),
        };
        let planned = plan(&pat);
        let planned_again = plan(&pat);
        prop_assert_eq!(planned.0, planned_again.0);
        prop_assert_eq!(planned.1, planned_again.1);

        // Current plan() truth table: subject-led patterns plan Spo,
        // except subject+object without predicate, which plans Osp;
        // predicate-led patterns plan Pos; object-only plans Osp; the
        // empty pattern defaults to Spo.
        if s.is_some() && p.is_none() && o.is_some() {
            prop_assert_eq!(planned.0, Order::Osp);
        } else if s.is_some() {
            prop_assert_eq!(planned.0, Order::Spo);
        } else if p.is_some() {
            prop_assert_eq!(planned.0, Order::Pos);
        } else if o.is_some() {
            prop_assert_eq!(planned.0, Order::Osp);
        } else {
            prop_assert_eq!(planned.0, Order::Spo);
        }
        let _ak = AssertionKey {
            record: s.unwrap_or([0u8; 32]),
            index: 0,
        };
    }
}
