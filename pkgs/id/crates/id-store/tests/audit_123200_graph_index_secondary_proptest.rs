//! Property-based audit tests for `id_store::graph_index::secondary`
//! (`GraphIndex::{rebuild_all, append_batch, retract, is_retracted, is_record_retracted,
//! scan_author_seq, scan_retractions, verify_all}`).

use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphIndex, IndexBatch, IndexError, ROW_CEILING,
    RetractionEntry, RetractionFilter, RetractionQuery, ScanDirection,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn tagged_bytes(tag: u8, salt: u64) -> [u8; 32] {
    let mut out = [0_u8; 32];
    out[0] = tag;
    out[1..9].copy_from_slice(&salt.to_le_bytes());
    out
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_rebuild_all_verify_all_and_reopen_consistency(
        salt in any::<u64>(),
        count in 1_u64..=8,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let db_path = dir.path().join("sec_rebuild.redb");
        let graph = tagged_bytes(1, salt);
        let author = tagged_bytes(2, salt);

        let entries: Vec<AuthorSeqEntry> = (0..count)
            .map(|seq| AuthorSeqEntry {
                graph,
                author_pk: author,
                seq,
                key: AssertionKey {
                    record: tagged_bytes(10 + u8::try_from(seq).unwrap_or(0), salt),
                    index: 0,
                },
            })
            .collect();

        let state = {
            let idx = GraphIndex::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("open 1: {err}")))?;
            let batch = IndexBatch {
                author_seq: entries,
                ..IndexBatch::default()
            };
            let built = idx
                .rebuild_all(batch)
                .map_err(|err| TestCaseError::fail(format!("rebuild_all: {err}")))?;
            let verified = idx
                .verify_all()
                .map_err(|err| TestCaseError::fail(format!("verify_all 1: {err}")))?;
            prop_assert_eq!(built, verified);
            built
        };

        let reopened = GraphIndex::open(&db_path)
            .map_err(|err| TestCaseError::fail(format!("open 2: {err}")))?;
        let verified2 = reopened
            .verify_all()
            .map_err(|err| TestCaseError::fail(format!("verify_all 2: {err}")))?;
        prop_assert_eq!(verified2, state);
    }

    #[test]
    fn prop_author_seq_scan_range_direction_and_retraction_filter(
        salt in any::<u64>(),
        count in 3_u64..=8,
        retract_idx in 0_u64..3,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let idx = GraphIndex::open(dir.path().join("sec_scan.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let graph = tagged_bytes(1, salt);
        let author = tagged_bytes(2, salt);

        let entries: Vec<AuthorSeqEntry> = (0..count)
            .map(|seq| AuthorSeqEntry {
                graph,
                author_pk: author,
                seq,
                key: AssertionKey {
                    record: tagged_bytes(20 + u8::try_from(seq).unwrap_or(0), salt),
                    index: 0,
                },
            })
            .collect();
        let retracted_key = entries[usize::try_from(retract_idx).unwrap_or(0)].key;

        idx.rebuild_all(IndexBatch {
            author_seq: entries,
            ..IndexBatch::default()
        })
        .map_err(|err| TestCaseError::fail(format!("rebuild_all: {err}")))?;

        let ret = RetractionEntry::assertion(graph, retracted_key, tagged_bytes(99, salt));
        idx.retract(ret)
            .map_err(|err| TestCaseError::fail(format!("retract: {err}")))?;

        let live_asc = idx
            .scan_author_seq(
                &AuthorSeqQuery {
                    graph,
                    author_pk: author,
                    seq_start: Some(0),
                    seq_end: Some(count),
                    direction: ScanDirection::Asc,
                    include_retracted: false,
                },
                None,
                32,
            )
            .map_err(|err| TestCaseError::fail(format!("scan live asc: {err}")))?;
        prop_assert_eq!(live_asc.rows.len(), usize::try_from(count - 1).unwrap_or(0));
        prop_assert!(live_asc.rows.iter().all(|e| e.key != retracted_key));

        let all_desc = idx
            .scan_author_seq(
                &AuthorSeqQuery {
                    graph,
                    author_pk: author,
                    seq_start: Some(0),
                    seq_end: Some(count),
                    direction: ScanDirection::Desc,
                    include_retracted: true,
                },
                None,
                32,
            )
            .map_err(|err| TestCaseError::fail(format!("scan all desc: {err}")))?;
        prop_assert_eq!(all_desc.rows.len(), usize::try_from(count).unwrap_or(0));
        for pair in all_desc.rows.windows(2) {
            prop_assert!(pair[0].seq >= pair[1].seq);
        }
    }

    #[test]
    fn prop_retract_assertion_vs_whole_record_queries(
        salt in any::<u64>(),
        idx_a in 0_u32..16,
        idx_b in 16_u32..32,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let idx = GraphIndex::open(dir.path().join("sec_retract.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        idx.rebuild_all(IndexBatch::default())
            .map_err(|err| TestCaseError::fail(format!("rebuild empty: {err}")))?;

        let graph = tagged_bytes(1, salt);
        let rec1 = tagged_bytes(2, salt);
        let rec2 = tagged_bytes(3, salt);
        let ret_rec = tagged_bytes(4, salt);
        let key_a = AssertionKey { record: rec1, index: idx_a };
        let key_b = AssertionKey { record: rec1, index: idx_b };

        idx.retract(RetractionEntry::assertion(graph, key_a, ret_rec))
            .map_err(|err| TestCaseError::fail(format!("retract assertion: {err}")))?;
        let hoisted_1 = idx.is_retracted(graph, key_a).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(hoisted_1);
        let hoisted_2 = idx.is_retracted(graph, key_b).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(!hoisted_2);
        let hoisted_3 = idx.is_record_retracted(graph, rec1).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(!hoisted_3);

        idx.retract(RetractionEntry::whole_record(graph, rec2, ret_rec))
            .map_err(|err| TestCaseError::fail(format!("retract whole: {err}")))?;
        let hoisted_4 = idx.is_record_retracted(graph, rec2).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(hoisted_4);
        let hoisted_rec2 = idx
            .is_retracted(graph, AssertionKey { record: rec2, index: idx_b })
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(hoisted_rec2);
    }

    #[test]
    fn prop_scan_author_seq_rejects_bad_limits_and_inverted_range(
        salt in any::<u64>(),
        start in 10_u64..1000,
        delta in 1_u64..10,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let idx = GraphIndex::open(dir.path().join("sec_err.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        idx.rebuild_all(IndexBatch::default())
            .map_err(|err| TestCaseError::fail(format!("rebuild: {err}")))?;

        let q_ok = AuthorSeqQuery {
            graph: tagged_bytes(1, salt),
            author_pk: tagged_bytes(2, salt),
            seq_start: None,
            seq_end: None,
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        prop_assert_eq!(idx.scan_author_seq(&q_ok, None, 0), Err(IndexError::LimitOutOfRange(0)));
        prop_assert_eq!(
            idx.scan_author_seq(&q_ok, None, ROW_CEILING + 1),
            Err(IndexError::LimitOutOfRange(ROW_CEILING + 1))
        );

        let q_inv = AuthorSeqQuery {
            seq_start: Some(start),
            seq_end: Some(start - delta),
            ..q_ok
        };
        prop_assert_eq!(idx.scan_author_seq(&q_inv, None, 10), Err(IndexError::InvalidRange));
    }

    #[test]
    fn prop_scan_retractions_narrowing_filters_are_exact(
        salt in any::<u64>(),
        assertion_idx in 0_u32..100,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let idx = GraphIndex::open(dir.path().join("sec_ret_filter.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let graph = tagged_bytes(1, salt);
        let rec1 = tagged_bytes(2, salt);
        let rec2 = tagged_bytes(3, salt);
        let ret_rec = tagged_bytes(4, salt);
        let key1 = AssertionKey { record: rec1, index: assertion_idx };

        idx.rebuild_all(IndexBatch {
            retractions: vec![
                RetractionEntry::assertion(graph, key1, ret_rec),
                RetractionEntry::whole_record(graph, rec2, ret_rec),
            ],
            ..IndexBatch::default()
        })
        .map_err(|err| TestCaseError::fail(format!("rebuild: {err}")))?;

        let all = idx
            .scan_retractions(&RetractionQuery { graph, filter: RetractionFilter::All }, None, 16)
            .map_err(|err| TestCaseError::fail(format!("all: {err}")))?;
        prop_assert_eq!(all.rows.len(), 2);

        let only_whole = idx
            .scan_retractions(
                &RetractionQuery { graph, filter: RetractionFilter::WholeRecord(rec2) },
                None,
                16,
            )
            .map_err(|err| TestCaseError::fail(format!("whole: {err}")))?;
        prop_assert_eq!(only_whole.rows.len(), 1);
        prop_assert_eq!(only_whole.rows[0].target_record, rec2);

        let only_assertion = idx
            .scan_retractions(
                &RetractionQuery { graph, filter: RetractionFilter::Assertion(key1) },
                None,
                16,
            )
            .map_err(|err| TestCaseError::fail(format!("assertion: {err}")))?;
        prop_assert_eq!(only_assertion.rows.len(), 1);
        prop_assert_eq!(only_assertion.rows[0].target_index, Some(assertion_idx));
    }
}
