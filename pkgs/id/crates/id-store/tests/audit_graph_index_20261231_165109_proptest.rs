//! Property-based audit tests for `id_store::graph_index`.
//!
//! Validates primary SPO/POS/OSP & secondary key/value codecs, `plan()` prefix
//! invariants, order-independent XOR digests, bounded pagination, retraction
//! filtering, range/direction queries, byte-cap enforcement, and snapshot-isolated
//! `GraphReadSession` monotonicity.
//!
//! Refs #10234, #18437, #4405.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, GraphIndex, IndexBatch,
    IndexDurability, IndexError, IndexedTriple, MAX_TYPE_TAG_BYTES, MAX_WILLOW_PATH_BYTES, Order,
    Pattern, ROW_CEILING, RetractionEntry, ScanDirection, ScanOptions, TypeTimeEntry,
    TypeTimeQuery, WILLOW_VALUE_BYTES, Willow3dQuery, WillowEntry, author_seq_key,
    decode_author_seq, decode_retraction, decode_row, decode_type_time, decode_willow_3d, plan,
    retraction_key, row_key, type_time_key, willow_3d_key, willow_3d_value,
};
use proptest::prelude::*;
use tempfile::tempdir;

const fn id_from(seed: u8, tag: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[31] = seed;
    out
}

fn open_temp_index() -> Result<(tempfile::TempDir, GraphIndex), TestCaseError> {
    let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let db_path = dir.path().join("graph_index.redb");
    let idx = GraphIndex::open(&db_path)
        .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
    Ok((dir, idx))
}

proptest! {
    #[test]
    fn primary_triple_row_key_roundtrip_across_all_orders(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        index in any::<u32>(),
        subject in prop::collection::vec(any::<u8>(), 0..32),
        predicate in prop::collection::vec(any::<u8>(), 0..32),
        object in prop::collection::vec(any::<u8>(), 0..32),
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
            let decoded = decode_row(&encoded, order);
            prop_assert_eq!(decoded, Ok(triple.clone()));
        }

        // Verify all 8 fixed/open term pattern combinations select a table whose
        // planned prefix matches the encoded row_key.
        for mask in 0u8..8u8 {
            let pat = Pattern {
                graph,
                subject: if (mask & 1) != 0 { Some(triple.subject.clone()) } else { None },
                predicate: if (mask & 2) != 0 { Some(triple.predicate.clone()) } else { None },
                object: if (mask & 4) != 0 { Some(triple.object.clone()) } else { None },
            };
            let (chosen_order, prefix) = plan(&pat);
            let encoded = row_key(&triple, chosen_order);
            prop_assert!(encoded.starts_with(&prefix));
        }
    }

    #[test]
    fn secondary_codecs_roundtrip_and_corrupt_rejection(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        retraction_record in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        auth_ref in any::<[u8; 32]>(),
        ts in any::<u64>(),
        payload_len in any::<u64>(),
        index in any::<u32>(),
        target_index in prop::option::of(any::<u32>()),
        type_tag in prop::collection::vec(any::<u8>(), 0..32),
        subject_id in prop::collection::vec(any::<u8>(), 0..32),
        summary_bytes in prop::collection::vec(any::<u8>(), 0..64),
        path in prop::collection::vec(any::<u8>(), 0..32),
        bad_val_len in 0usize..WILLOW_VALUE_BYTES,
    ) {
        let tt = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq: ts,
            subject_id,
            key: AssertionKey { record, index },
            summary_bytes: summary_bytes.clone(),
        };
        let tt_key = type_time_key(&tt);
        prop_assert_eq!(decode_type_time(&tt_key, &summary_bytes), Ok(tt));

        let aseq = AuthorSeqEntry {
            graph,
            author_pk,
            seq: ts,
            key: AssertionKey { record, index },
        };
        let aseq_key = author_seq_key(&aseq);
        prop_assert_eq!(decode_author_seq(&aseq_key), Ok(aseq));

        let willow = WillowEntry {
            namespace_id: graph,
            subspace_id: author_pk,
            path,
            timestamp: ts,
            record,
            payload_digest,
            payload_len,
            auth_ref,
        };
        let w_key = willow_3d_key(&willow);
        let w_val = willow_3d_value(&willow);
        prop_assert_eq!(w_val.len(), WILLOW_VALUE_BYTES);
        prop_assert_eq!(decode_willow_3d(&w_key, &w_val), Ok(willow));

        // Short value must fail closed with Corrupt on willow_3d.
        let short_val = vec![0u8; bad_val_len];
        let short_res = decode_willow_3d(&w_key, &short_val);
        let is_willow_corrupt = matches!(
            short_res,
            Err(IndexError::Corrupt { table: "willow_3d", .. })
        );
        prop_assert!(is_willow_corrupt);

        let ret = RetractionEntry {
            graph,
            target_record: record,
            target_index,
            retraction_record,
        };
        let ret_key = retraction_key(&ret);
        prop_assert_eq!(decode_retraction(&ret_key), Ok(ret));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn graph_index_rebuild_verify_and_order_independent_digest(
        seeds in prop::collection::vec(1u8..=30u8, 1..12),
    ) {
        let (_dir_a, idx_a) = open_temp_index()?;
        let (_dir_b, idx_b) = open_temp_index()?;
        let graph = id_from(1, 0x10);

        let triples: Vec<IndexedTriple> = seeds
            .iter()
            .copied()
            .map(|s| IndexedTriple {
                key: AssertionKey {
                    record: id_from(s, 0x20),
                    index: u32::from(s % 4),
                },
                graph,
                subject: vec![b's', s],
                predicate: vec![b'p', s % 3],
                object: vec![b'o', s],
            })
            .collect();

        let mut reversed_with_dups = triples.clone();
        reversed_with_dups.reverse();
        if let Some(first) = triples.first().cloned() {
            reversed_with_dups.push(first);
        }

        let state_a = idx_a
            .rebuild(triples)
            .map_err(|err| TestCaseError::fail(format!("rebuild a failed: {err}")))?;
        let state_b = idx_b
            .rebuild(reversed_with_dups)
            .map_err(|err| TestCaseError::fail(format!("rebuild b failed: {err}")))?;

        prop_assert_eq!(state_a, state_b);
        prop_assert_eq!(idx_a.verify(), Ok(state_a));
        prop_assert_eq!(idx_b.verify(), Ok(state_b));

        let unique_keys: BTreeSet<u8> = seeds.into_iter().collect();
        let expected_count = u64::try_from(unique_keys.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(state_a.count, expected_count);
    }

    #[test]
    fn graph_index_primary_scan_pagination_and_limit_bounds(
        seeds in prop::collection::btree_set(1u8..=40u8, 1..14),
        page_size in 1usize..=5usize,
    ) {
        let (_dir, idx) = open_temp_index()?;
        let graph = id_from(2, 0x10);

        let triples: Vec<IndexedTriple> = seeds
            .iter()
            .copied()
            .map(|s| IndexedTriple {
                key: AssertionKey {
                    record: id_from(s, 0x21),
                    index: 0,
                },
                graph,
                subject: vec![b's', s],
                predicate: b"pred".to_vec(),
                object: vec![b'o', s],
            })
            .collect();

        idx.rebuild(triples)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let pat = Pattern {
            graph,
            subject: None,
            predicate: Some(b"pred".to_vec()),
            object: None,
        };

        // Out-of-range page sizes fail closed.
        prop_assert_eq!(idx.scan(&pat, None, 0), Err(IndexError::LimitOutOfRange(0)));
        prop_assert_eq!(
            idx.scan(&pat, None, ROW_CEILING + 1),
            Err(IndexError::LimitOutOfRange(ROW_CEILING + 1))
        );

        // Invalid continuation token fails closed with CursorMismatch.
        let bogus = Continuation::from_bytes(b"not-a-valid-cursor".to_vec());
        prop_assert_eq!(
            idx.scan(&pat, Some(&bogus), page_size),
            Err(IndexError::CursorMismatch)
        );

        let single = idx
            .scan(&pat, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("single scan failed: {err}")))?;
        prop_assert!(single.complete());
        prop_assert_eq!(single.rows.len(), seeds.len());

        let mut paged = Vec::new();
        let mut cursor: Option<Continuation> = None;
        loop {
            let page = idx
                .scan(&pat, cursor.as_ref(), page_size)
                .map_err(|err| TestCaseError::fail(format!("paged scan failed: {err}")))?;
            prop_assert!(page.rows.len() <= page_size);
            paged.extend(page.rows);
            if page.next.is_none() {
                break;
            }
            cursor = page.next;
        }
        prop_assert_eq!(paged, single.rows);
    }

    #[test]
    fn graph_index_retraction_filtering_and_raw_scan_parity(
        seeds in prop::collection::btree_set(1u8..=25u8, 2..10),
    ) {
        let (_dir, idx) = open_temp_index()?;
        let graph = id_from(3, 0x10);
        let ordered: Vec<u8> = seeds.into_iter().collect();

        let triples: Vec<IndexedTriple> = ordered
            .iter()
            .copied()
            .map(|s| IndexedTriple {
                key: AssertionKey {
                    record: id_from(s, 0x30),
                    index: 0,
                },
                graph,
                subject: vec![b's', s],
                predicate: b"p".to_vec(),
                object: vec![b'o', s],
            })
            .collect();

        idx.rebuild(triples)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let target_a = AssertionKey {
            record: id_from(ordered[0], 0x30),
            index: 0,
        };
        let target_b = id_from(ordered[1], 0x30);
        let ret_rec = id_from(99, 0x90);

        idx.retract(RetractionEntry::assertion(graph, target_a, ret_rec))
            .map_err(|err| TestCaseError::fail(format!("retract assertion failed: {err}")))?;
        idx.retract(RetractionEntry::whole_record(graph, target_b, ret_rec))
            .map_err(|err| TestCaseError::fail(format!("retract whole_record failed: {err}")))?;

        prop_assert_eq!(idx.is_retracted(graph, target_a), Ok(true));
        prop_assert_eq!(idx.is_record_retracted(graph, target_b), Ok(true));

        let pat = Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        };
        let live = idx
            .scan(&pat, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("live scan failed: {err}")))?;
        let raw = idx
            .scan_with_options(
                &pat,
                None,
                ROW_CEILING,
                ScanOptions {
                    include_retracted: true,
                },
            )
            .map_err(|err| TestCaseError::fail(format!("raw scan failed: {err}")))?;

        prop_assert_eq!(raw.rows.len(), ordered.len());
        prop_assert_eq!(live.rows.len(), ordered.len().saturating_sub(2));
        prop_assert!(idx.verify_all().is_ok());
    }

    #[test]
    fn graph_index_type_time_and_author_seq_range_and_direction(
        timestamps in prop::collection::btree_set(0u64..500u64, 2..10),
        lo in 0u64..250u64,
        span in 1u64..250u64,
    ) {
        let (_dir, idx) = open_temp_index()?;
        let graph = id_from(4, 0x10);
        let author = id_from(4, 0x40);
        let hi = lo.saturating_add(span);

        let mut batch = IndexBatch::default();
        for (i, ts) in timestamps.iter().copied().enumerate() {
            let rec = id_from(u8::try_from(i).unwrap_or(0), 0x41);
            batch.type_time.push(TypeTimeEntry {
                graph,
                type_tag: b"note".to_vec(),
                created_or_seq: ts,
                subject_id: vec![b'n', u8::try_from(i).unwrap_or(0)],
                key: AssertionKey { record: rec, index: 0 },
                summary_bytes: vec![1, 2, 3],
            });
            batch.author_seq.push(AuthorSeqEntry {
                graph,
                author_pk: author,
                seq: ts,
                key: AssertionKey { record: rec, index: 0 },
            });
        }

        idx.rebuild_all(batch)
            .map_err(|err| TestCaseError::fail(format!("rebuild_all failed: {err}")))?;

        // Inverted range fails closed with InvalidRange.
        let inverted_tt = TypeTimeQuery {
            graph,
            type_tag: b"note".to_vec(),
            time_start: Some(hi.saturating_add(1)),
            time_end: Some(lo),
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        prop_assert_eq!(idx.scan_type_time(&inverted_tt, None, 10), Err(IndexError::InvalidRange));

        let asc_q = TypeTimeQuery {
            graph,
            type_tag: b"note".to_vec(),
            time_start: Some(lo),
            time_end: Some(hi),
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let desc_q = TypeTimeQuery {
            direction: ScanDirection::Desc,
            ..asc_q.clone()
        };
        let asc_page = idx
            .scan_type_time(&asc_q, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("asc type_time failed: {err}")))?;
        let mut desc_page = idx
            .scan_type_time(&desc_q, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("desc type_time failed: {err}")))?;
        desc_page.rows.reverse();
        prop_assert_eq!(asc_page.rows, desc_page.rows);

        let aseq_q = AuthorSeqQuery {
            graph,
            author_pk: author,
            seq_start: Some(lo),
            seq_end: Some(hi),
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let aseq_page = idx
            .scan_author_seq(&aseq_q, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("author_seq failed: {err}")))?;
        let expected_in_window = timestamps
            .iter()
            .filter(|&&t| t >= lo && t < hi)
            .count();
        prop_assert_eq!(aseq_page.rows.len(), expected_in_window);

        // Oversized type_tag fails closed with ValueTooLarge.
        let oversized = TypeTimeEntry {
            graph,
            type_tag: vec![b't'; MAX_TYPE_TAG_BYTES + 1],
            created_or_seq: 1,
            subject_id: b"s".to_vec(),
            key: AssertionKey {
                record: id_from(9, 0x49),
                index: 0,
            },
            summary_bytes: Vec::new(),
        };
        let cap_res = idx.append_type_time([oversized]);
        let is_type_tag_too_large = matches!(
            cap_res,
            Err(IndexError::ValueTooLarge { field: "type_tag", .. })
        );
        prop_assert!(is_type_tag_too_large);
    }

    #[test]
    fn graph_index_willow_3d_exact_vs_prefix_and_value_cap(
        ts_a in 10u64..100u64,
        ts_b in 10u64..100u64,
    ) {
        let (_dir, idx) = open_temp_index()?;
        let ns = id_from(5, 0x50);
        let sub = id_from(5, 0x51);

        let e1 = WillowEntry {
            namespace_id: ns,
            subspace_id: sub,
            path: b"/notes/a".to_vec(),
            timestamp: ts_a,
            record: id_from(1, 0x52),
            payload_digest: id_from(1, 0x53),
            payload_len: 42,
            auth_ref: [0u8; 32],
        };
        let e2 = WillowEntry {
            namespace_id: ns,
            subspace_id: sub,
            path: b"/notes/a/child".to_vec(),
            timestamp: ts_b,
            record: id_from(2, 0x52),
            payload_digest: id_from(2, 0x53),
            payload_len: 84,
            auth_ref: [0u8; 32],
        };

        let batch = IndexBatch {
            willow_3d: vec![e1, e2],
            ..IndexBatch::default()
        };
        idx.rebuild_all(batch)
            .map_err(|err| TestCaseError::fail(format!("rebuild_all failed: {err}")))?;

        let exact_q = Willow3dQuery {
            namespace_id: ns,
            subspace_id: Some(sub),
            path_prefix: b"/notes/a".to_vec(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        };
        let prefix_q = Willow3dQuery {
            exact_path: false,
            ..exact_q.clone()
        };

        let exact_page = idx
            .scan_willow_3d(&exact_q, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("exact willow scan failed: {err}")))?;
        let prefix_page = idx
            .scan_willow_3d(&prefix_q, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("prefix willow scan failed: {err}")))?;

        prop_assert_eq!(exact_page.rows.len(), 1);
        prop_assert_eq!(prefix_page.rows.len(), 2);

        let too_long = WillowEntry {
            namespace_id: ns,
            subspace_id: sub,
            path: vec![b'x'; MAX_WILLOW_PATH_BYTES + 1],
            timestamp: 1,
            record: id_from(3, 0x52),
            payload_digest: [0u8; 32],
            payload_len: 0,
            auth_ref: [0u8; 32],
        };
        let cap_res = idx.append_willow_3d([too_long]);
        let is_willow_path_too_large = matches!(
            cap_res,
            Err(IndexError::ValueTooLarge { field: "willow_path", .. })
        );
        prop_assert!(is_willow_path_too_large);
    }

    #[test]
    fn graph_index_read_session_snapshot_isolation_and_epoch_monotonicity(
        initial_count in 1u8..5u8,
        added_count in 1u8..5u8,
    ) {
        let (_dir, idx) = open_temp_index()?;
        let graph = id_from(6, 0x10);

        let initial: Vec<IndexedTriple> = (0..initial_count)
            .map(|i| IndexedTriple {
                key: AssertionKey {
                    record: id_from(i, 0x60),
                    index: 0,
                },
                graph,
                subject: vec![b's', i],
                predicate: b"p".to_vec(),
                object: vec![b'o', i],
            })
            .collect();
        idx.rebuild(initial)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let session = idx
            .open_read_session()
            .map_err(|err| TestCaseError::fail(format!("open_read_session failed: {err}")))?;
        let snap_epoch = session.epoch();
        let snap_count = session.state().triples.count;

        let added: Vec<IndexedTriple> = (0..added_count)
            .map(|i| IndexedTriple {
                key: AssertionKey {
                    record: id_from(i.saturating_add(100), 0x60),
                    index: 0,
                },
                graph,
                subject: vec![b'n', i],
                predicate: b"p".to_vec(),
                object: vec![b'o', i],
            })
            .collect();

        let commit = idx
            .commit_batch(
                IndexBatch {
                    triples: added,
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit_batch failed: {err}")))?;

        prop_assert_eq!(commit.prev_epoch, snap_epoch);
        prop_assert_eq!(commit.new_epoch, snap_epoch.saturating_add(1));
        prop_assert_eq!(
            commit.state.triples.count,
            snap_count.saturating_add(u64::from(added_count))
        );

        // Snapshot session must remain isolated at its original epoch and count.
        prop_assert_eq!(session.epoch(), snap_epoch);
        prop_assert_eq!(session.state().triples.count, snap_count);

        let frontier = idx
            .per_graph_frontier(&graph)
            .map_err(|err| TestCaseError::fail(format!("per_graph_frontier failed: {err}")))?;
        prop_assert!(frontier.is_some());
        if let Some(f) = frontier {
            prop_assert_eq!(f.count, commit.state.triples.count);
        }
    }
}
