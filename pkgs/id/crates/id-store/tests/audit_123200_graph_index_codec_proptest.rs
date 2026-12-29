//! Property-based audit tests for `id_store::graph_index::codec`
//! (`row_key`/`decode_row`, `type_time_key`/`decode_type_time`,
//! `author_seq_key`/`decode_author_seq`, `willow_3d_key`/`willow_3d_value`/`decode_willow_3d`,
//! `retraction_key`/`decode_retraction`, `plan`, and corrupt-input fail-closed behavior).

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, IndexedTriple, Order, Pattern, RetractionEntry, TypeTimeEntry,
    WILLOW_VALUE_BYTES, WillowEntry, author_seq_key, decode_author_seq, decode_retraction,
    decode_row, decode_type_time, decode_willow_3d, plan, retraction_key, row_key, type_time_key,
    willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

proptest! {
    #![proptest_config(proptest_cfg(32))]

    #[test]
    fn prop_row_key_decode_row_roundtrip_across_all_orders(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        index in any::<u32>(),
        subject in proptest::collection::vec(any::<u8>(), 0..=48),
        predicate in proptest::collection::vec(any::<u8>(), 0..=48),
        object in proptest::collection::vec(any::<u8>(), 0..=48),
    ) {
        let triple = IndexedTriple {
            key: AssertionKey { record, index },
            graph,
            subject,
            predicate,
            object,
        };
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order)
                .map_err(|err| TestCaseError::fail(format!("decode_row({order:?}): {err}")))?;
            prop_assert_eq!(&decoded, &triple);
        }
    }

    #[test]
    fn prop_type_time_and_author_seq_codec_roundtrip(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        index in any::<u32>(),
        created_or_seq in any::<u64>(),
        type_tag in proptest::collection::vec(any::<u8>(), 1..=32),
        subject_id in proptest::collection::vec(any::<u8>(), 1..=32),
        summary_bytes in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let tt = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq,
            subject_id,
            key: AssertionKey { record, index },
            summary_bytes: summary_bytes.clone(),
        };
        let tt_key = type_time_key(&tt);
        let tt_dec = decode_type_time(&tt_key, &summary_bytes)
            .map_err(|err| TestCaseError::fail(format!("decode_type_time: {err}")))?;
        prop_assert_eq!(tt_dec, tt);

        let aseq = AuthorSeqEntry {
            graph,
            author_pk,
            seq: created_or_seq,
            key: AssertionKey { record, index },
        };
        let aseq_key = author_seq_key(&aseq);
        let aseq_dec = decode_author_seq(&aseq_key)
            .map_err(|err| TestCaseError::fail(format!("decode_author_seq: {err}")))?;
        prop_assert_eq!(aseq_dec, aseq);
    }

    #[test]
    fn prop_willow_3d_and_retraction_codec_roundtrip(
        namespace_id in any::<[u8; 32]>(),
        subspace_id in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        auth_ref in any::<[u8; 32]>(),
        path in proptest::collection::vec(any::<u8>(), 0..=64),
        timestamp in any::<u64>(),
        payload_len in any::<u64>(),
        target_index in prop::option::of(any::<u32>()),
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
        let key = willow_3d_key(&entry);
        let val = willow_3d_value(&entry);
        prop_assert_eq!(val.len(), WILLOW_VALUE_BYTES);
        let decoded = decode_willow_3d(&key, &val)
            .map_err(|err| TestCaseError::fail(format!("decode_willow_3d: {err}")))?;
        prop_assert_eq!(decoded, entry);

        let ret = RetractionEntry {
            graph: namespace_id,
            target_record: record,
            target_index,
            retraction_record: payload_digest,
        };
        let ret_key = retraction_key(&ret);
        let ret_dec = decode_retraction(&ret_key)
            .map_err(|err| TestCaseError::fail(format!("decode_retraction: {err}")))?;
        prop_assert_eq!(ret_dec, ret);
    }

    #[test]
    fn prop_plan_prefix_matches_row_key_in_chosen_order(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        index in any::<u32>(),
        subject in proptest::collection::vec(any::<u8>(), 1..=24),
        predicate in proptest::collection::vec(any::<u8>(), 1..=24),
        object in proptest::collection::vec(any::<u8>(), 1..=24),
        fix_s in any::<bool>(),
        fix_p in any::<bool>(),
        fix_o in any::<bool>(),
    ) {
        let triple = IndexedTriple {
            key: AssertionKey { record, index },
            graph,
            subject: subject.clone(),
            predicate: predicate.clone(),
            object: object.clone(),
        };
        let pattern = Pattern {
            graph,
            subject: fix_s.then_some(subject),
            predicate: fix_p.then_some(predicate),
            object: fix_o.then_some(object),
        };
        let (order, prefix) = plan(&pattern);
        let full_key = row_key(&triple, order);
        prop_assert!(full_key.starts_with(&prefix));
    }

    #[test]
    fn prop_decoders_arbitrary_bytes_fail_closed_never_panic(
        raw in proptest::collection::vec(any::<u8>(), 0..=96),
        val in proptest::collection::vec(any::<u8>(), 0..=96),
    ) {
        let _ = decode_row(&raw, Order::Spo);
        let _ = decode_type_time(&raw, &val);
        let _ = decode_author_seq(&raw);
        let _ = decode_willow_3d(&raw, &val);
        let _ = decode_retraction(&raw);
    }
}
