#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::graph_index` key/value codecs and pattern planning
//! (slice A-GRAPH-9125-02, #10234; Track C §1.4, #18437; #4405).

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, IndexError, IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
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

fn arb_indexed_triple() -> impl Strategy<Value = IndexedTriple> {
    (
        arb_assertion_key(),
        arb_bytes32(),
        arb_term(64),
        arb_term(64),
        arb_term(64),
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
        arb_term(128),
        any::<u64>(),
        arb_term(128),
        arb_assertion_key(),
        arb_term(256),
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
        arb_term(128),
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
    fn primary_row_key_roundtrips_for_all_orders(triple in arb_indexed_triple()) {
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order).expect("valid encoded row must decode");
            prop_assert_eq!(&decoded, &triple);
            // Canonical re-encoding is byte-for-byte identical.
            prop_assert_eq!(row_key(&decoded, order), encoded);
        }
    }

    #[test]
    fn plan_prefix_matches_encoded_row_key_for_all_eight_masks(
        triple in arb_indexed_triple(),
        mask in 0_u8..8_u8,
    ) {
        let pattern = Pattern {
            graph: triple.graph,
            subject: (mask & 1 != 0).then(|| triple.subject.clone()),
            predicate: (mask & 2 != 0).then(|| triple.predicate.clone()),
            object: (mask & 4 != 0).then(|| triple.object.clone()),
        };
        let (order, prefix) = plan(&pattern);
        let key = row_key(&triple, order);
        prop_assert!(
            key.starts_with(&prefix),
            "planned prefix for mask {mask} and order {order:?} must be a prefix of row_key"
        );
    }

    #[test]
    fn type_time_roundtrips_and_orders_by_created_or_seq(
        entry in arb_type_time_entry(),
        ts_a in any::<u64>(),
        ts_b in any::<u64>(),
    ) {
        let key = type_time_key(&entry);
        let decoded = decode_type_time(&key, &entry.summary_bytes)
            .expect("valid type_time entry must decode");
        prop_assert_eq!(&decoded, &entry);

        let mut e_a = entry.clone();
        e_a.created_or_seq = ts_a;
        let mut e_b = entry;
        e_b.created_or_seq = ts_b;
        let k_a = type_time_key(&e_a);
        let k_b = type_time_key(&e_b);
        prop_assert_eq!(k_a.cmp(&k_b), ts_a.cmp(&ts_b));
    }

    #[test]
    fn author_seq_roundtrips_and_orders_by_seq(
        entry in arb_author_seq_entry(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
    ) {
        let key = author_seq_key(&entry);
        let decoded = decode_author_seq(&key).expect("valid author_seq entry must decode");
        prop_assert_eq!(decoded, entry);

        let mut e_a = entry;
        e_a.seq = seq_a;
        let mut e_b = entry;
        e_b.seq = seq_b;
        prop_assert_eq!(author_seq_key(&e_a).cmp(&author_seq_key(&e_b)), seq_a.cmp(&seq_b));
    }

    #[test]
    fn willow_3d_roundtrips_and_preserves_72_byte_value(entry in arb_willow_entry()) {
        let key = willow_3d_key(&entry);
        let value = willow_3d_value(&entry);
        prop_assert_eq!(value.len(), WILLOW_VALUE_BYTES);
        let decoded = decode_willow_3d(&key, &value).expect("valid willow_3d entry must decode");
        prop_assert_eq!(&decoded, &entry);
    }

    #[test]
    fn retraction_roundtrips_whole_and_assertion(entry in arb_retraction_entry()) {
        let key = retraction_key(&entry);
        let decoded = decode_retraction(&key).expect("valid retraction entry must decode");
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn decoders_never_panic_on_arbitrary_corrupt_bytes(
        key in prop::collection::vec(any::<u8>(), 0..=256),
        val in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        for order in Order::ALL {
            let _ = decode_row(&key, order);
        }
        let _ = decode_type_time(&key, &val);
        let _ = decode_author_seq(&key);
        let _ = decode_willow_3d(&key, &val);
        let _ = decode_retraction(&key);
    }

    #[test]
    fn truncated_primary_row_keys_always_fail_closed(
        triple in arb_indexed_triple(),
        order_idx in 0_usize..3_usize,
    ) {
        let order = Order::ALL[order_idx];
        let encoded = row_key(&triple, order);
        for cut in 0..encoded.len() {
            let err = decode_row(&encoded[..cut], order);
            prop_assert!(
                matches!(err, Err(IndexError::Corrupt { .. })),
                "truncated key of length {cut} must fail closed as Corrupt"
            );
        }
    }
}

#[test]
fn boundary_length_caps_accept_exact_max_and_reject_over_max() {
    let base_tt = TypeTimeEntry {
        graph: [0x11; 32],
        type_tag: vec![b't'; MAX_TYPE_TAG_BYTES],
        created_or_seq: u64::MAX,
        subject_id: vec![b's'; MAX_SUMMARY_BYTES],
        key: AssertionKey {
            record: [0x22; 32],
            index: u32::MAX,
        },
        summary_bytes: vec![b'v'; MAX_SUMMARY_BYTES],
    };
    let k_ok = type_time_key(&base_tt);
    assert_eq!(
        decode_type_time(&k_ok, &base_tt.summary_bytes).unwrap(),
        base_tt
    );

    // Over-cap type_tag rejected
    let mut over_tag = base_tt.clone();
    over_tag.type_tag.push(b'x');
    assert!(matches!(
        decode_type_time(&type_time_key(&over_tag), &[]),
        Err(IndexError::Corrupt { .. })
    ));

    // Over-cap subject_id rejected
    let mut over_subj = base_tt.clone();
    over_subj.subject_id.push(b'x');
    assert!(matches!(
        decode_type_time(&type_time_key(&over_subj), &[]),
        Err(IndexError::Corrupt { .. })
    ));

    // Over-cap summary value rejected
    let over_val = vec![0_u8; MAX_SUMMARY_BYTES + 1];
    assert!(matches!(
        decode_type_time(&k_ok, &over_val),
        Err(IndexError::Corrupt { .. })
    ));

    // Willow path exact max accepted, +1 rejected, wrong value length rejected
    let base_w = WillowEntry {
        namespace_id: [0x33; 32],
        subspace_id: [0x44; 32],
        path: vec![b'p'; MAX_WILLOW_PATH_BYTES],
        timestamp: u64::MAX,
        record: [0x55; 32],
        payload_digest: [0x66; 32],
        payload_len: u64::MAX,
        auth_ref: [0x77; 32],
    };
    let wk = willow_3d_key(&base_w);
    let wv = willow_3d_value(&base_w);
    assert_eq!(decode_willow_3d(&wk, &wv).unwrap(), base_w);
    assert!(matches!(
        decode_willow_3d(&wk, &wv[..WILLOW_VALUE_BYTES - 1]),
        Err(IndexError::Corrupt { .. })
    ));
    let mut over_path = base_w;
    over_path.path.push(b'z');
    assert!(matches!(
        decode_willow_3d(&willow_3d_key(&over_path), &wv),
        Err(IndexError::Corrupt { .. })
    ));
}
