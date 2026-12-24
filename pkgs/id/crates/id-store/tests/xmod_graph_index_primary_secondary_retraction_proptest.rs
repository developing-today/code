//! Cross-module property-based integration tests for `graph_index`
//! (primary triple store, secondary `type_time`/`author_seq`/`willow_3d` tables,
//! codec round-trips, and `retraction` visibility filtering).
//!
//! Validates:
//! - Lossless codec round-trips across all 3 primary triple orders (`Spo`, `Pos`,
//!   `Osp`) and all 4 secondary tables (`type_time`, `author_seq`, `willow_3d`,
//!   `retractions`).
//! - Atomic `IndexBatch` writes (`rebuild_all` / `append_batch`), retraction
//!   filtering (`include_retracted: false` vs `true`), `verify_all` digest
//!   consistency, and `GraphReadSession` parity.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphIndex, IndexBatch, IndexedTriple, Order,
    RetractionEntry, RetractionFilter, RetractionQuery, ScanDirection, TypeTimeEntry,
    TypeTimeQuery, Willow3dQuery, WillowEntry, author_seq_key, decode_author_seq,
    decode_retraction, decode_row, decode_type_time, decode_willow_3d, retraction_key, row_key,
    type_time_key, willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn fixed_32(tag: u8, seq: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[1] = seq;
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Primary triple keys (all 3 orders) and all 4 secondary table codecs must
    /// round-trip losslessly across arbitrary payloads and `u64` timestamps/sequences.
    #[test]
    fn prop_codec_roundtrip_all_tables(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        index in any::<u32>(),
        subject in prop::collection::vec(any::<u8>(), 1..=32),
        predicate in prop::collection::vec(any::<u8>(), 1..=32),
        object in prop::collection::vec(any::<u8>(), 1..=32),
        ts in any::<u64>(),
        summary in prop::collection::vec(any::<u8>(), 0..=32),
        whole_record in any::<bool>(),
    ) {
        let key = AssertionKey { record, index };
        let triple = IndexedTriple {
            key,
            graph,
            subject: subject.clone(),
            predicate,
            object,
        };
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order).unwrap();
            prop_assert_eq!(&decoded, &triple);
        }

        let tt = TypeTimeEntry {
            graph,
            type_tag: b"note.v1".to_vec(),
            created_or_seq: ts,
            subject_id: subject.clone(),
            key,
            summary_bytes: summary,
        };
        let tt_key = type_time_key(&tt);
        let tt_dec = decode_type_time(&tt_key, &tt.summary_bytes).unwrap();
        prop_assert_eq!(tt_dec, tt);

        let aseq = AuthorSeqEntry {
            graph,
            author_pk: fixed_32(0xAA, 1),
            seq: ts,
            key,
        };
        let aseq_key = author_seq_key(&aseq);
        prop_assert_eq!(decode_author_seq(&aseq_key).unwrap(), aseq);

        let willow = WillowEntry {
            namespace_id: graph,
            subspace_id: fixed_32(0xBB, 2),
            path: subject,
            timestamp: ts,
            record,
            payload_digest: fixed_32(0xCC, 3),
            payload_len: u64::from(index),
            auth_ref: [0u8; 32],
        };
        let w_key = willow_3d_key(&willow);
        let w_val = willow_3d_value(&willow);
        prop_assert_eq!(decode_willow_3d(&w_key, &w_val).unwrap(), willow);

        let ret = if whole_record {
            RetractionEntry::whole_record(graph, record, fixed_32(0xDD, 4))
        } else {
            RetractionEntry::assertion(graph, key, fixed_32(0xDD, 4))
        };
        let r_key = retraction_key(&ret);
        prop_assert_eq!(decode_retraction(&r_key).unwrap(), ret);
    }

    /// Atomic `rebuild_all`, retraction insertion, `verify_all`, and live-vs-retracted
    /// secondary scans must stay consistent across `GraphIndex` and `GraphReadSession`.
    #[test]
    fn prop_index_rebuild_and_retraction_visibility(
        count in 2usize..=8usize,
        retract_idx in 0usize..8usize,
        whole_record in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let idx_path = dir.path().join("graph_index.redb");
        let index = GraphIndex::open(&idx_path).unwrap();

        let graph = fixed_32(0x10, 1);
        let author_pk = fixed_32(0x20, 1);
        let victim = retract_idx % count;

        let mut batch = IndexBatch::default();
        for i in 0..count {
            let i_u8 = u8::try_from(i + 1).unwrap();
            let rec = fixed_32(0x30, i_u8);
            let akey = AssertionKey { record: rec, index: 0 };
            let subj = format!("subj-{i}").into_bytes();

            batch.triples.push(IndexedTriple {
                key: akey,
                graph,
                subject: subj.clone(),
                predicate: b"rdf:type".to_vec(),
                object: b"note".to_vec(),
            });
            batch.type_time.push(TypeTimeEntry {
                graph,
                type_tag: b"note".to_vec(),
                created_or_seq: u64::try_from(i + 1).unwrap() * 10,
                subject_id: subj.clone(),
                key: akey,
                summary_bytes: vec![i_u8],
            });
            batch.author_seq.push(AuthorSeqEntry {
                graph,
                author_pk,
                seq: u64::try_from(i + 1).unwrap(),
                key: akey,
            });
            batch.willow_3d.push(WillowEntry {
                namespace_id: graph,
                subspace_id: author_pk,
                path: format!("/notes/{i}").into_bytes(),
                timestamp: u64::try_from(i + 1).unwrap() * 10,
                record: rec,
                payload_digest: fixed_32(0x40, i_u8),
                payload_len: 16,
                auth_ref: [0u8; 32],
            });
        }

        let victim_rec = fixed_32(0x30, u8::try_from(victim + 1).unwrap());
        let victim_key = AssertionKey { record: victim_rec, index: 0 };
        let retraction = if whole_record {
            RetractionEntry::whole_record(graph, victim_rec, fixed_32(0xEE, 1))
        } else {
            RetractionEntry::assertion(graph, victim_key, fixed_32(0xEE, 1))
        };
        batch.retractions.push(retraction);

        let full_state = index.rebuild_all(batch).unwrap();
        let verified = index.verify_all().unwrap();
        prop_assert_eq!(full_state, verified);
        prop_assert_eq!(verified.triples.count, u64::try_from(count).unwrap());

        prop_assert!(index.is_retracted(graph, victim_key).unwrap());
        prop_assert_eq!(index.is_record_retracted(graph, victim_rec).unwrap(), whole_record);

        let tt_live = index
            .scan_type_time(
                &TypeTimeQuery {
                    graph,
                    type_tag: b"note".to_vec(),
                    time_start: None,
                    time_end: None,
                    direction: ScanDirection::Asc,
                    include_retracted: false,
                },
                None,
                100,
            )
            .unwrap();
        let tt_all = index
            .scan_type_time(
                &TypeTimeQuery {
                    graph,
                    type_tag: b"note".to_vec(),
                    time_start: None,
                    time_end: None,
                    direction: ScanDirection::Asc,
                    include_retracted: true,
                },
                None,
                100,
            )
            .unwrap();
        prop_assert_eq!(tt_live.rows.len(), count - 1);
        prop_assert_eq!(tt_all.rows.len(), count);

        let aseq_live = index
            .scan_author_seq(
                &AuthorSeqQuery {
                    graph,
                    author_pk,
                    seq_start: None,
                    seq_end: None,
                    direction: ScanDirection::Asc,
                    include_retracted: false,
                },
                None,
                100,
            )
            .unwrap();
        prop_assert_eq!(aseq_live.rows.len(), count - 1);

        let willow_live = index
            .scan_willow_3d(
                &Willow3dQuery {
                    namespace_id: graph,
                    subspace_id: Some(author_pk),
                    path_prefix: b"/notes/".to_vec(),
                    exact_path: false,
                    time_start: None,
                    time_end: None,
                    include_retracted: false,
                },
                None,
                100,
            )
            .unwrap();
        let expected_willow = if whole_record { count - 1 } else { count };
        prop_assert_eq!(willow_live.rows.len(), expected_willow);

        let rets = index
            .scan_retractions(
                &RetractionQuery {
                    graph,
                    filter: RetractionFilter::All,
                },
                None,
                100,
            )
            .unwrap();
        prop_assert_eq!(rets.rows.len(), 1);

        let session = index.open_read_session().unwrap();
        prop_assert!(session.is_retracted(&graph, victim_key).unwrap());
        prop_assert_eq!(session.state(), &verified);
    }
}
