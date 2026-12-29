//! Property-based tests for `id_store::graph_index` (`codec`, `types`, and `GraphIndex`).
//!
//! Covers primary/secondary key-value codec round-trips across `Order::ALL`,
//! `plan(&Pattern)` prefix soundness against `row_key`, and `GraphIndex`
//! `rebuild` / `verify` / `scan` integrity invariants.

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, GraphIndex, IndexedTriple, Order, Pattern, RetractionEntry,
    TypeTimeEntry, WILLOW_VALUE_BYTES, WillowEntry, author_seq_key, decode_author_seq,
    decode_retraction, decode_row, decode_type_time, decode_willow_3d, plan, retraction_key,
    row_key, type_time_key, willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn small_term() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=32)
}

fn assertion_key_strategy() -> impl Strategy<Value = AssertionKey> {
    (bytes32(), any::<u32>()).prop_map(|(record, index)| AssertionKey { record, index })
}

fn indexed_triple_strategy() -> impl Strategy<Value = IndexedTriple> {
    (
        assertion_key_strategy(),
        bytes32(),
        small_term(),
        small_term(),
        small_term(),
    )
        .prop_map(|(key, graph, subject, predicate, object)| IndexedTriple {
            key,
            graph,
            subject,
            predicate,
            object,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_row_key_decode_roundtrip_all_orders(triple in indexed_triple_strategy()) {
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = match decode_row(&encoded, order) {
                Ok(t) => t,
                Err(err) => return Err(TestCaseError::fail(format!("decode_row({order:?}) failed: {err}"))),
            };
            prop_assert_eq!(decoded, triple.clone());
        }
    }

    #[test]
    fn prop_type_time_key_decode_roundtrip(
        graph in bytes32(),
        type_tag in prop::collection::vec(any::<u8>(), 1..=64),
        created_or_seq in any::<u64>(),
        subject_id in prop::collection::vec(any::<u8>(), 1..=64),
        key in assertion_key_strategy(),
        summary_bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let entry = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq,
            subject_id,
            key,
            summary_bytes: summary_bytes.clone(),
        };
        let encoded_key = type_time_key(&entry);
        let decoded = match decode_type_time(&encoded_key, &summary_bytes) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode_type_time failed: {err}"))),
        };
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_author_seq_key_decode_roundtrip(
        graph in bytes32(),
        author_pk in bytes32(),
        seq in any::<u64>(),
        key in assertion_key_strategy(),
    ) {
        let entry = AuthorSeqEntry {
            graph,
            author_pk,
            seq,
            key,
        };
        let encoded = author_seq_key(&entry);
        let decoded = match decode_author_seq(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode_author_seq failed: {err}"))),
        };
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_willow_3d_key_value_decode_roundtrip(
        namespace_id in bytes32(),
        subspace_id in bytes32(),
        path in prop::collection::vec(any::<u8>(), 1..=64),
        timestamp in any::<u64>(),
        record in bytes32(),
        payload_digest in bytes32(),
        payload_len in any::<u64>(),
        auth_ref in bytes32(),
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
        let encoded_key = willow_3d_key(&entry);
        let encoded_val = willow_3d_value(&entry);
        prop_assert_eq!(encoded_val.len(), WILLOW_VALUE_BYTES);
        let decoded = match decode_willow_3d(&encoded_key, &encoded_val) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode_willow_3d failed: {err}"))),
        };
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_retraction_key_decode_roundtrip(
        graph in bytes32(),
        target_record in bytes32(),
        target_index in prop::option::of(any::<u32>()),
        retraction_record in bytes32(),
    ) {
        let entry = match target_index {
            Some(index) => RetractionEntry::assertion(
                graph,
                AssertionKey {
                    record: target_record,
                    index,
                },
                retraction_record,
            ),
            None => RetractionEntry::whole_record(graph, target_record, retraction_record),
        };
        let encoded = retraction_key(&entry);
        let decoded = match decode_retraction(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode_retraction failed: {err}"))),
        };
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn prop_plan_prefix_matches_row_key(
        triple in indexed_triple_strategy(),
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
        prop_assert!(key.starts_with(&prefix));
    }

    #[test]
    fn prop_graph_index_rebuild_verify_and_scan_roundtrip(
        graph in bytes32(),
        items in prop::collection::vec((bytes32(), small_term(), small_term(), small_term()), 1..=8),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let db_path = dir.path().join("graph_index.redb");
        let index = match GraphIndex::open(&db_path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("GraphIndex::open failed: {err}"))),
        };

        let triples: Vec<IndexedTriple> = items
            .into_iter()
            .enumerate()
            .map(|(idx, (record, subject, predicate, object))| IndexedTriple {
                key: AssertionKey {
                    record,
                    index: u32::try_from(idx).unwrap_or(0),
                },
                graph,
                subject,
                predicate,
                object,
            })
            .collect();

        let state_after_rebuild = match index.rebuild(triples.clone()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("rebuild failed: {err}"))),
        };
        let verified_state = match index.verify() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err}"))),
        };
        prop_assert_eq!(verified_state, state_after_rebuild);
        prop_assert_eq!(usize::try_from(verified_state.count).unwrap_or(0), triples.len());

        let pattern = Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        };
        let page = match index.scan(&pattern, None, triples.len() + 4) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("scan failed: {err}"))),
        };
        prop_assert_eq!(page.triples.len(), triples.len());
        prop_assert!(page.complete());
    }
}
