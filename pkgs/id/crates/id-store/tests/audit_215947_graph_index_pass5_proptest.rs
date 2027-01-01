//! Pass 5 Batch 20 (`215947`) property-based audit tests for `id_store::graph_index`.
//!
//! Covers `GraphIndex::rebuild`, `GraphIndex::append` idempotence and epoch monotonicity,
//! `GraphIndex::verify`, paginated `GraphIndex::scan` completeness, and `GraphReadSession`
//! snapshot consistency (`epoch`, `is_retracted`, `lookup_assertion`).

use std::collections::BTreeSet;

use id_core::graph::term::Term;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use proptest::prelude::*;
use tempfile::tempdir;

fn encode_term(text: &str) -> Result<Vec<u8>, TestCaseError> {
    Term::typed(1, text.as_bytes().to_vec())
        .to_bytes()
        .map_err(|err| TestCaseError::fail(format!("Term::to_bytes failed: {err}")))
}

fn build_triple(
    rec_id: u8,
    index: u32,
    graph: [u8; 32],
    subj: &str,
    pred: &str,
    obj: &str,
) -> Result<IndexedTriple, TestCaseError> {
    Ok(IndexedTriple {
        key: AssertionKey {
            record: [rec_id; 32],
            index,
        },
        graph,
        subject: encode_term(subj)?,
        predicate: encode_term(pred)?,
        object: encode_term(obj)?,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20))]

    #[test]
    fn rebuild_deduplicates_and_passes_verify(
        graph in any::<[u8; 32]>(),
        ids in prop::collection::vec(1_u8..=40_u8, 1..=12),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("rebuild.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;

        let mut triples = Vec::with_capacity(ids.len() * 2);
        let mut distinct = BTreeSet::new();
        for rec_id in ids {
            distinct.insert(rec_id);
            let t = build_triple(rec_id, 0, graph, &format!("s{rec_id}"), "p", &format!("o{rec_id}"))?;
            triples.push(t.clone());
            triples.push(t);
        }

        let state = index
            .rebuild(triples)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        prop_assert_eq!(state.count, u64::try_from(distinct.len()).unwrap_or(u64::MAX));

        let verified = index
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        prop_assert_eq!(verified, state);

        let reread = index
            .state()
            .map_err(|err| TestCaseError::fail(format!("state failed: {err}")))?;
        prop_assert_eq!(reread, state);
    }

    #[test]
    fn append_is_idempotent_and_advances_epoch_only_on_new_rows(
        graph in any::<[u8; 32]>(),
        initial_ids in prop::collection::btree_set(1_u8..=30_u8, 1..=6),
        extra_ids in prop::collection::btree_set(31_u8..=60_u8, 1..=6),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("append.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;

        let initial_triples: Vec<IndexedTriple> = initial_ids
            .iter()
            .map(|&id| build_triple(id, 0, graph, &format!("s{id}"), "p", &format!("o{id}")))
            .collect::<Result<_, _>>()?;
        let state_after_rebuild = index
            .rebuild(initial_triples.clone())
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        let epoch_after_rebuild = index
            .epoch()
            .map_err(|err| TestCaseError::fail(format!("epoch failed: {err}")))?;

        // Re-appending identical rows is a no-op and must not bump epoch.
        let state_dup = index
            .append(initial_triples)
            .map_err(|err| TestCaseError::fail(format!("dup append failed: {err}")))?;
        prop_assert_eq!(state_dup, state_after_rebuild);
        prop_assert_eq!(
            index.epoch().map_err(|err| TestCaseError::fail(format!("epoch failed: {err}")))?,
            epoch_after_rebuild
        );

        // Appending strictly new rows bumps epoch by 1 and updates count accurately.
        let extra_triples: Vec<IndexedTriple> = extra_ids
            .iter()
            .map(|&id| build_triple(id, 0, graph, &format!("s{id}"), "p", &format!("o{id}")))
            .collect::<Result<_, _>>()?;
        let state_new = index
            .append(extra_triples)
            .map_err(|err| TestCaseError::fail(format!("new append failed: {err}")))?;
        let expected_total = u64::try_from(initial_ids.len() + extra_ids.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(state_new.count, expected_total);
        prop_assert_eq!(
            index.epoch().map_err(|err| TestCaseError::fail(format!("epoch failed: {err}")))?,
            epoch_after_rebuild.saturating_add(1)
        );
        prop_assert_eq!(
            index.verify().map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?,
            state_new
        );
    }

    #[test]
    fn paginated_scan_returns_exact_graph_partition_without_duplicates(
        graph_a in any::<[u8; 32]>(),
        graph_b in any::<[u8; 32]>(),
        ids_a in prop::collection::btree_set(1_u8..=40_u8, 1..=10),
        ids_b in prop::collection::btree_set(41_u8..=80_u8, 1..=6),
        page_size in 1_usize..=4_usize,
    ) {
        prop_assume!(graph_a != graph_b);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("scan.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;

        let mut all = Vec::new();
        for &id in &ids_a {
            all.push(build_triple(id, 0, graph_a, &format!("sa{id}"), "rel", &format!("oa{id}"))?);
        }
        for &id in &ids_b {
            all.push(build_triple(id, 0, graph_b, &format!("sb{id}"), "rel", &format!("ob{id}"))?);
        }
        index
            .rebuild(all)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let pattern = Pattern {
            graph: graph_a,
            subject: None,
            predicate: None,
            object: None,
        };
        let mut collected = BTreeSet::new();
        let mut cursor = None;
        for _ in 0..32 {
            let page = index
                .scan(&pattern, cursor.as_ref(), page_size)
                .map_err(|err| TestCaseError::fail(format!("scan failed: {err}")))?;
            prop_assert!(page.rows.len() <= page_size);
            for row in page.rows {
                prop_assert_eq!(row.graph, graph_a);
                let inserted = collected.insert(row.key.record[0]);
                prop_assert!(inserted);
            }
            if page.next.is_none() {
                break;
            }
            cursor = page.next;
        }
        prop_assert_eq!(collected, ids_a);
    }

    #[test]
    fn read_session_lookup_and_retraction_status_match_committed_state(
        graph in any::<[u8; 32]>(),
        present_id in 1_u8..=100_u8,
        absent_id in 101_u8..=200_u8,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("session.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;

        let triple = build_triple(present_id, 0, graph, "alice", "knows", "bob")?;
        index
            .rebuild([triple.clone()])
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let session = index
            .open_read_session()
            .map_err(|err| TestCaseError::fail(format!("open_read_session failed: {err}")))?;
        let idx_epoch = index
            .epoch()
            .map_err(|err| TestCaseError::fail(format!("epoch failed: {err}")))?;
        prop_assert_eq!(session.epoch(), idx_epoch);

        let present_key = triple.key;
        let absent_key = AssertionKey {
            record: [absent_id; 32],
            index: 0,
        };
        prop_assert_eq!(
            session
                .is_retracted(&graph, present_key)
                .map_err(|err| TestCaseError::fail(format!("is_retracted failed: {err}")))?,
            false
        );
        prop_assert_eq!(
            session
                .lookup_assertion(&graph, present_key)
                .map_err(|err| TestCaseError::fail(format!("lookup_assertion failed: {err}")))?,
            Some(triple)
        );
        prop_assert_eq!(
            session
                .lookup_assertion(&graph, absent_key)
                .map_err(|err| TestCaseError::fail(format!("lookup_assertion absent failed: {err}")))?,
            None
        );
    }
}
