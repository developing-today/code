#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::graph_index` secondary indexes
//! (`src/graph_index/secondary.rs`).
//!
//! Covers:
//! - Order-independent `rebuild_all` counts and XOR digests + `verify_all` agreement.
//! - Bounded paginated scans (`scan_type_time`, `scan_author_seq`) across `Asc` / `Desc`
//!   directions and half-open `[start, end)` bounds.
//! - Incremental retraction (`retract`, `is_retracted`, `is_record_retracted`) filtering
//!   live scans (`include_retracted: false`) while preserving raw scans (`include_retracted: true`).
//! - `prune_willow_prefix` timestamp cutoff and post-prune `verify_all` integrity.

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphIndex, IndexBatch, RetractionEntry,
    ScanDirection, TypeTimeEntry, TypeTimeQuery, Willow3dQuery, WillowEntry,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_type_time(graph: [u8; 32], tag: &[u8], ts: u64, idx: u32) -> TypeTimeEntry {
    let mut rec = [0_u8; 32];
    rec[0..8].copy_from_slice(&ts.to_be_bytes());
    rec[8..12].copy_from_slice(&idx.to_be_bytes());
    TypeTimeEntry {
        graph,
        type_tag: tag.to_vec(),
        created_or_seq: ts,
        subject_id: format!("subj-{idx}").into_bytes(),
        key: AssertionKey {
            record: rec,
            index: idx,
        },
        summary_bytes: format!("sum-{ts}-{idx}").into_bytes(),
    }
}

fn make_author_seq(graph: [u8; 32], author_pk: [u8; 32], seq: u64, idx: u32) -> AuthorSeqEntry {
    let mut rec = [0_u8; 32];
    rec[0..8].copy_from_slice(&seq.to_be_bytes());
    rec[8..12].copy_from_slice(&idx.to_be_bytes());
    AuthorSeqEntry {
        graph,
        author_pk,
        seq,
        key: AssertionKey {
            record: rec,
            index: idx,
        },
    }
}

fn make_willow(
    ns: [u8; 32],
    sub: [u8; 32],
    path: &[u8],
    ts: u64,
    rec_byte: u8,
) -> WillowEntry {
    let mut record = [0_u8; 32];
    record[0] = rec_byte;
    record[1..9].copy_from_slice(&ts.to_be_bytes());
    WillowEntry {
        namespace_id: ns,
        subspace_id: sub,
        path: path.to_vec(),
        timestamp: ts,
        record,
        payload_digest: [rec_byte; 32],
        payload_len: u64::from(rec_byte) * 16,
        auth_ref: [0_u8; 32],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn rebuild_all_is_permutation_invariant_and_passes_verify_all(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        timestamps in prop::collection::vec(0_u64..10_000, 1..10),
    ) {
        let dir = tempdir().unwrap();
        let idx_a = GraphIndex::open(dir.path().join("a.redb")).unwrap();
        let idx_b = GraphIndex::open(dir.path().join("b.redb")).unwrap();

        let type_time: Vec<TypeTimeEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_type_time(graph, b"note", ts, u32::try_from(i).unwrap()))
            .collect();
        let author_seq: Vec<AuthorSeqEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_author_seq(graph, author_pk, ts, u32::try_from(i).unwrap()))
            .collect();
        let willow_3d: Vec<WillowEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| {
                make_willow(
                    graph,
                    author_pk,
                    b"/docs/a",
                    ts,
                    u8::try_from(i).unwrap(),
                )
            })
            .collect();

        let batch_a = IndexBatch {
            triples: Vec::new(),
            type_time: type_time.clone(),
            author_seq: author_seq.clone(),
            willow_3d: willow_3d.clone(),
            retractions: Vec::new(),
        };

        let mut tt_rev = type_time;
        tt_rev.reverse();
        let mut as_rev = author_seq;
        as_rev.reverse();
        let mut w_rev = willow_3d;
        w_rev.reverse();
        let batch_b = IndexBatch {
            triples: Vec::new(),
            type_time: tt_rev,
            author_seq: as_rev,
            willow_3d: w_rev,
            retractions: Vec::new(),
        };

        let state_a = idx_a.rebuild_all(batch_a).unwrap();
        let state_b = idx_b.rebuild_all(batch_b).unwrap();
        prop_assert_eq!(state_a, state_b);
        prop_assert_eq!(idx_a.verify_all().unwrap(), state_a);
        prop_assert_eq!(idx_b.verify_all().unwrap(), state_b);
    }

    #[test]
    fn type_time_and_author_seq_pagination_matches_full_scan_and_direction(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        timestamps in prop::collection::vec(0_u64..500, 1..12),
        page_limit in 1_usize..=4,
        desc in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("page.redb")).unwrap();

        let type_time: Vec<TypeTimeEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_type_time(graph, b"item", ts, u32::try_from(i).unwrap()))
            .collect();
        let author_seq: Vec<AuthorSeqEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_author_seq(graph, author_pk, ts, u32::try_from(i).unwrap()))
            .collect();

        index
            .rebuild_all(IndexBatch {
                triples: Vec::new(),
                type_time,
                author_seq,
                willow_3d: Vec::new(),
                retractions: Vec::new(),
            })
            .unwrap();

        let direction = if desc {
            ScanDirection::Desc
        } else {
            ScanDirection::Asc
        };

        let tt_query = TypeTimeQuery {
            graph,
            type_tag: b"item".to_vec(),
            time_start: Some(50),
            time_end: Some(450),
            direction,
            include_retracted: false,
        };
        let full_tt = index.scan_type_time(&tt_query, None, 100).unwrap();
        let mut paged_tt = Vec::new();
        let mut cursor = None;
        loop {
            let page = index
                .scan_type_time(&tt_query, cursor.as_ref(), page_limit)
                .unwrap();
            prop_assert!(page.rows.len() <= page_limit);
            paged_tt.extend(page.rows);
            if page.next.is_none() {
                break;
            }
            cursor = page.next;
        }
        prop_assert_eq!(&paged_tt, &full_tt.rows);
        for row in &paged_tt {
            prop_assert!(row.created_or_seq >= 50 && row.created_or_seq < 450);
        }

        let as_query = AuthorSeqQuery {
            graph,
            author_pk,
            seq_start: Some(50),
            seq_end: Some(450),
            direction,
            include_retracted: false,
        };
        let full_as = index.scan_author_seq(&as_query, None, 100).unwrap();
        let mut paged_as = Vec::new();
        let mut as_cursor = None;
        loop {
            let page = index
                .scan_author_seq(&as_query, as_cursor.as_ref(), page_limit)
                .unwrap();
            prop_assert!(page.rows.len() <= page_limit);
            paged_as.extend(page.rows);
            if page.next.is_none() {
                break;
            }
            as_cursor = page.next;
        }
        prop_assert_eq!(paged_as, full_as.rows);
    }

    #[test]
    fn retract_hides_from_live_scan_but_retains_in_raw_scan_and_willow_prune_cuts_below_ts(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        retract_rec in any::<[u8; 32]>(),
        timestamps in prop::collection::vec(0_u64..1_000, 2..8),
        cutoff in 0_u64..1_000,
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("ret.redb")).unwrap();

        let type_time: Vec<TypeTimeEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_type_time(graph, b"doc", ts, u32::try_from(i).unwrap()))
            .collect();
        let willow_3d: Vec<WillowEntry> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_willow(graph, author_pk, b"/p/file", ts, u8::try_from(i).unwrap()))
            .collect();

        let target_key = type_time[0].key;
        index
            .rebuild_all(IndexBatch {
                triples: Vec::new(),
                type_time,
                author_seq: Vec::new(),
                willow_3d,
                retractions: Vec::new(),
            })
            .unwrap();

        prop_assert!(!index.is_retracted(graph, target_key).unwrap());
        index
            .retract(RetractionEntry::assertion(graph, target_key, retract_rec))
            .unwrap();
        prop_assert!(index.is_retracted(graph, target_key).unwrap());

        let live = index
            .scan_type_time(
                &TypeTimeQuery {
                    graph,
                    type_tag: b"doc".to_vec(),
                    time_start: None,
                    time_end: None,
                    direction: ScanDirection::Asc,
                    include_retracted: false,
                },
                None,
                100,
            )
            .unwrap();
        let raw = index
            .scan_type_time(
                &TypeTimeQuery {
                    graph,
                    type_tag: b"doc".to_vec(),
                    time_start: None,
                    time_end: None,
                    direction: ScanDirection::Asc,
                    include_retracted: true,
                },
                None,
                100,
            )
            .unwrap();
        prop_assert_eq!(raw.rows.len(), timestamps.len());
        prop_assert_eq!(live.rows.len(), timestamps.len() - 1);
        prop_assert!(live.rows.iter().all(|r| r.key != target_key));

        let expected_pruned = u64::try_from(timestamps.iter().filter(|&&t| t < cutoff).count()).unwrap();
        let pruned = index
            .prune_willow_prefix(graph, Some(author_pk), b"/p/", false, cutoff)
            .unwrap();
        prop_assert_eq!(pruned, expected_pruned);

        let remaining = index
            .scan_willow_3d(
                &Willow3dQuery {
                    namespace_id: graph,
                    subspace_id: Some(author_pk),
                    path_prefix: b"/p/".to_vec(),
                    exact_path: false,
                    time_start: None,
                    time_end: None,
                    include_retracted: true,
                },
                None,
                100,
            )
            .unwrap();
        prop_assert!(remaining.rows.iter().all(|w| w.timestamp >= cutoff));
        index.verify_all().unwrap();
    }
}
