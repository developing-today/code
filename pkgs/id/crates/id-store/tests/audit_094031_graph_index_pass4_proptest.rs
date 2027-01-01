#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_store::graph_index` key/value codecs,
//! planner order selection, and corrupt-input rejection.
//!
//! Pass 4 audit (`094031`), `Refs #10234, Refs #18437`.

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, INDEX_SCHEMA, IndexedTriple, Order, Pattern, ROW_CEILING,
    RetractionEntry, TypeTimeEntry, WILLOW_VALUE_BYTES, WillowEntry, author_seq_key,
    decode_author_seq, decode_retraction, decode_row, decode_type_time, decode_willow_3d, plan,
    retraction_key, row_key, type_time_key, willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;

fn arb_assertion_key() -> impl Strategy<Value = AssertionKey> {
    (any::<[u8; 32]>(), any::<u32>()).prop_map(|(record, index)| AssertionKey { record, index })
}

fn arb_indexed_triple() -> impl Strategy<Value = IndexedTriple> {
    (
        arb_assertion_key(),
        any::<[u8; 32]>(),
        proptest::collection::vec(any::<u8>(), 0..48),
        proptest::collection::vec(any::<u8>(), 0..48),
        proptest::collection::vec(any::<u8>(), 0..48),
    )
        .prop_map(|(key, graph, subject, predicate, object)| IndexedTriple {
            key,
            graph,
            subject,
            predicate,
            object,
        })
}

#[test]
fn graph_index_constants_and_orders() {
    assert_eq!(INDEX_SCHEMA, 2);
    assert!(ROW_CEILING > 0);
    assert_eq!(WILLOW_VALUE_BYTES, 72);
    assert_eq!(Order::ALL, [Order::Spo, Order::Pos, Order::Osp]);
    assert_eq!(Order::Spo.name(), "spo");
    assert_eq!(Order::Pos.name(), "pos");
    assert_eq!(Order::Osp.name(), "osp");
}

proptest! {
    #[test]
    fn prop_primary_row_codec_roundtrips_across_all_orders(
        triple in arb_indexed_triple(),
    ) {
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order).unwrap();
            prop_assert_eq!(decoded, triple.clone());
        }
    }

    #[test]
    fn prop_plan_prefix_matches_encoded_row_key(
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
        let full_key = row_key(&triple, order);
        prop_assert!(full_key.starts_with(&prefix));
    }

    #[test]
    fn prop_type_time_codec_roundtrip(
        graph in any::<[u8; 32]>(),
        type_tag in proptest::collection::vec(any::<u8>(), 0..64),
        created_or_seq in any::<u64>(),
        subject_id in proptest::collection::vec(any::<u8>(), 0..64),
        key in arb_assertion_key(),
        summary_bytes in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let entry = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq,
            subject_id,
            key,
            summary_bytes: summary_bytes.clone(),
        };
        let k = type_time_key(&entry);
        let decoded = decode_type_time(&k, &summary_bytes).unwrap();
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_author_seq_codec_roundtrip_and_monotonic_order(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
        key in arb_assertion_key(),
    ) {
        let entry_a = AuthorSeqEntry { graph, author_pk, seq: seq_a, key };
        let entry_b = AuthorSeqEntry { graph, author_pk, seq: seq_b, key };
        let ka = author_seq_key(&entry_a);
        let kb = author_seq_key(&entry_b);
        prop_assert_eq!(decode_author_seq(&ka).unwrap(), entry_a);
        prop_assert_eq!(ka.cmp(&kb), seq_a.cmp(&seq_b));
    }

    #[test]
    fn prop_willow_3d_codec_roundtrip(
        namespace_id in any::<[u8; 32]>(),
        subspace_id in any::<[u8; 32]>(),
        path in proptest::collection::vec(any::<u8>(), 0..64),
        timestamp in any::<u64>(),
        record in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
        auth_ref in any::<[u8; 32]>(),
    ) {
        let entry = WillowEntry {
            namespace_id,
            subspace_id,
            path,
            timestamp,
            record,
            payload_digest,
            payload_len,
            auth_ref,
        };
        let k = willow_3d_key(&entry);
        let v = willow_3d_value(&entry);
        prop_assert_eq!(v.len(), WILLOW_VALUE_BYTES);
        let decoded = decode_willow_3d(&k, &v).unwrap();
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_retraction_codec_roundtrip(
        graph in any::<[u8; 32]>(),
        target_record in any::<[u8; 32]>(),
        target_index in proptest::option::of(any::<u32>()),
        retraction_record in any::<[u8; 32]>(),
    ) {
        let entry = RetractionEntry {
            graph,
            target_record,
            target_index,
            retraction_record,
        };
        let k = retraction_key(&entry);
        let decoded = decode_retraction(&k).unwrap();
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_corrupt_bytes_never_panic_any_decoder(
        raw_k in proptest::collection::vec(any::<u8>(), 0..128),
        raw_v in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        for order in Order::ALL {
            let _ = decode_row(&raw_k, order);
        }
        let _ = decode_type_time(&raw_k, &raw_v);
        let _ = decode_author_seq(&raw_k);
        let _ = decode_willow_3d(&raw_k, &raw_v);
        let _ = decode_retraction(&raw_k);
    }
}
