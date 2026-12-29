//! Property-based tests for `id_store::graph_index` key/value codecs and prefix planning.
//!
//! Run `195434` (`Gemini` generic runtime, `2026-12-26T19:54:34Z` / `2026-12-26T13:54:34-06:00`).
//! Audits `pkgs/id/crates/id-store/src/graph_index/codec.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Order, Pattern, RetractionEntry, TypeTimeEntry, WILLOW_VALUE_BYTES,
    WillowEntry, author_seq_key, decode_author_seq, decode_retraction, decode_row,
    decode_type_time, decode_willow_3d, plan, retraction_key, row_key, type_time_key,
    willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_term(max_len: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=max_len)
}

fn arb_assertion_key() -> impl Strategy<Value = AssertionKey> {
    (arb_bytes32(), any::<u32>()).prop_map(|(record, index)| AssertionKey { record, index })
}

fn arb_order() -> impl Strategy<Value = Order> {
    prop_oneof![Just(Order::Spo), Just(Order::Pos), Just(Order::Osp)]
}

fn arb_indexed_triple() -> impl Strategy<Value = IndexedTriple> {
    (
        arb_assertion_key(),
        arb_bytes32(),
        arb_term(48),
        arb_term(48),
        arb_term(48),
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
        arb_bytes32(),
        arb_term(64),
        any::<u64>(),
        arb_term(64),
        arb_assertion_key(),
        arb_term(128),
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
    (
        arb_bytes32(),
        arb_bytes32(),
        any::<u64>(),
        arb_assertion_key(),
    )
        .prop_map(|(graph, author_pk, seq, key)| AuthorSeqEntry {
            graph,
            author_pk,
            seq,
            key,
        })
}

fn arb_willow_entry() -> impl Strategy<Value = WillowEntry> {
    (
        arb_bytes32(),
        arb_bytes32(),
        arb_term(96),
        any::<u64>(),
        arb_bytes32(),
        arb_bytes32(),
        any::<u64>(),
        arb_bytes32(),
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
        arb_bytes32(),
        arb_bytes32(),
        prop::option::of(any::<u32>()),
        arb_bytes32(),
    )
        .prop_map(
            |(graph, target_record, target_index, retraction_record)| match target_index {
                Some(index) => RetractionEntry::assertion(
                    graph,
                    AssertionKey {
                        record: target_record,
                        index,
                    },
                    retraction_record,
                ),
                None => RetractionEntry::whole_record(graph, target_record, retraction_record),
            },
        )
}

proptest! {
    #[test]
    fn row_key_round_trips_for_every_order(triple in arb_indexed_triple(), order in arb_order()) {
        let encoded = row_key(&triple, order);
        let decoded = decode_row(&encoded, order).expect("valid encoded row key must decode");
        prop_assert_eq!(decoded, triple);
    }

    #[test]
    fn plan_prefix_matches_row_key_across_all_eight_pattern_masks(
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
        let key = row_key(&triple, order);
        prop_assert!(
            key.starts_with(&prefix),
            "planned prefix for ({fix_s}, {fix_p}, {fix_o}) must prefix row_key in order {:?}",
            order
        );
    }

    #[test]
    fn type_time_round_trips_and_orders_monotonically_by_timestamp(
        entry in arb_type_time_entry(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let key = type_time_key(&entry);
        let decoded = decode_type_time(&key, &entry.summary_bytes)
            .expect("valid type_time key/value must decode");
        prop_assert_eq!(decoded, entry.clone());

        let mut e1 = entry.clone();
        e1.created_or_seq = t1;
        let mut e2 = entry;
        e2.created_or_seq = t2;
        prop_assert_eq!(type_time_key(&e1).cmp(&type_time_key(&e2)), t1.cmp(&t2));
    }

    #[test]
    fn author_seq_round_trips_and_orders_monotonically_by_seq(
        entry in arb_author_seq_entry(),
        s1 in any::<u64>(),
        s2 in any::<u64>(),
    ) {
        let key = author_seq_key(&entry);
        let decoded = decode_author_seq(&key).expect("valid author_seq key must decode");
        prop_assert_eq!(decoded, entry);

        let mut e1 = entry;
        e1.seq = s1;
        let mut e2 = entry;
        e2.seq = s2;
        prop_assert_eq!(author_seq_key(&e1).cmp(&author_seq_key(&e2)), s1.cmp(&s2));
    }

    #[test]
    fn willow_3d_round_trips_and_orders_monotonically_by_timestamp(
        entry in arb_willow_entry(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let key = willow_3d_key(&entry);
        let value = willow_3d_value(&entry);
        prop_assert_eq!(value.len(), WILLOW_VALUE_BYTES);
        let decoded = decode_willow_3d(&key, &value).expect("valid willow_3d k/v must decode");
        prop_assert_eq!(decoded, entry.clone());

        let mut e1 = entry.clone();
        e1.timestamp = t1;
        let mut e2 = entry;
        e2.timestamp = t2;
        prop_assert_eq!(willow_3d_key(&e1).cmp(&willow_3d_key(&e2)), t1.cmp(&t2));
    }

    #[test]
    fn retraction_round_trips_for_whole_record_and_assertion(entry in arb_retraction_entry()) {
        let key = retraction_key(&entry);
        let decoded = decode_retraction(&key).expect("valid retraction key must decode");
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn willow_3d_rejects_non_72_byte_values(
        entry in arb_willow_entry(),
        bad_len in (0usize..=144usize).prop_filter("must not equal WILLOW_VALUE_BYTES", |&n| n != WILLOW_VALUE_BYTES),
    ) {
        let key = willow_3d_key(&entry);
        let bad_val = vec![0xAAu8; bad_len];
        prop_assert!(decode_willow_3d(&key, &bad_val).is_err());
    }

    #[test]
    fn arbitrary_bytes_never_panic_any_decoder(
        raw_key in prop::collection::vec(any::<u8>(), 0..=160),
        raw_val in prop::collection::vec(any::<u8>(), 0..=96),
        order in arb_order(),
    ) {
        let _ = decode_row(&raw_key, order);
        let _ = decode_type_time(&raw_key, &raw_val);
        let _ = decode_author_seq(&raw_key);
        let _ = decode_willow_3d(&raw_key, &raw_val);
        let _ = decode_retraction(&raw_key);
    }
}

#[test]
fn cap_boundaries_reject_oversized_type_tag_summary_and_willow_path() {
    let base_tt = TypeTimeEntry {
        graph: [0x11; 32],
        type_tag: vec![b't'; MAX_TYPE_TAG_BYTES + 1],
        created_or_seq: 42,
        subject_id: b"subj".to_vec(),
        key: AssertionKey {
            record: [0x22; 32],
            index: 0,
        },
        summary_bytes: Vec::new(),
    };
    assert!(decode_type_time(&type_time_key(&base_tt), &[]).is_err());

    let valid_tt = TypeTimeEntry {
        type_tag: b"doc".to_vec(),
        ..base_tt
    };
    let oversized_summary = vec![0x55; MAX_SUMMARY_BYTES + 1];
    assert!(decode_type_time(&type_time_key(&valid_tt), &oversized_summary).is_err());

    let oversized_willow = WillowEntry {
        namespace_id: [0x01; 32],
        subspace_id: [0x02; 32],
        path: vec![b'p'; MAX_WILLOW_PATH_BYTES + 1],
        timestamp: 7,
        record: [0x03; 32],
        payload_digest: [0x04; 32],
        payload_len: 10,
        auth_ref: [0x00; 32],
    };
    let w_val = willow_3d_value(&oversized_willow);
    assert!(decode_willow_3d(&willow_3d_key(&oversized_willow), &w_val).is_err());
}
