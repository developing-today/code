//! Pass-3 property-based audit tests for `id_store::graph_index`.
//!
//! Covers order-independent `rebuild` / `verify` round-trips, `append`
//! idempotence and epoch monotonicity, bounded continuation pagination across
//! arbitrary page sizes, incremental assertion retraction vs raw scans, and
//! `GraphReadSession` snapshot isolation across concurrent writes.
//!
//! Refs #10234, #18437.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexedTriple, Pattern, RetractionEntry, ScanOptions,
};
use proptest::prelude::*;

fn make_triple(graph: u8, rec: u8, idx: u32, s: &str, p: &str, o: &str) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph: [graph; 32],
        subject: s.as_bytes().to_vec(),
        predicate: p.as_bytes().to_vec(),
        object: o.as_bytes().to_vec(),
    }
}

fn arb_triples(graph_byte: u8) -> impl Strategy<Value = Vec<IndexedTriple>> {
    prop::collection::vec(
        (
            1_u8..40_u8,
            0_u32..4_u32,
            "[a-d]{1,4}",
            "[p-s]{1,4}",
            "[w-z]{1,4}",
        ),
        1..=8,
    )
    .prop_map(move |rows| {
        rows.into_iter()
            .enumerate()
            .map(|(i, (rec, idx, s, p, o))| {
                make_triple(graph_byte, rec.wrapping_add(i as u8), idx, &s, &p, &o)
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    /// Rebuilding `GraphIndex` from arbitrary triples or their reversed order
    /// yields identical `IndexState` (`count` and order-independent XOR-BLAKE3
    /// `digest`) and passes `verify()` / `verify_all()`.
    #[test]
    fn rebuild_is_permutation_invariant_and_verifies(
        graph_byte in 1_u8..250_u8,
        triples in arb_triples(1),
    ) {
        let triples: Vec<IndexedTriple> = triples
            .into_iter()
            .map(|mut t| {
                t.graph = [graph_byte; 32];
                t
            })
            .collect();
        let mut reversed = triples.clone();
        reversed.reverse();

        let dir = tempfile::tempdir().unwrap();
        let idx_a = GraphIndex::open(dir.path().join("a.redb")).unwrap();
        let idx_b = GraphIndex::open(dir.path().join("b.redb")).unwrap();

        let st_a = idx_a.rebuild(triples).unwrap();
        let st_b = idx_b.rebuild(reversed).unwrap();

        prop_assert_eq!(st_a, st_b);
        prop_assert_eq!(idx_a.verify().unwrap(), st_a);
        prop_assert_eq!(idx_b.verify().unwrap(), st_b);
        prop_assert_eq!(idx_a.verify_all().unwrap().triples, st_a);
    }

    /// Re-appending already-indexed triples is a no-op (preserving `count`,
    /// `digest`, and `epoch`), while appending a fresh triple increments `epoch`
    /// by 1 and updates `per_graph_frontier`.
    #[test]
    fn append_is_idempotent_and_increments_epoch_only_on_new_rows(
        graph_byte in 1_u8..200_u8,
        s1 in "[a-m]{1,6}",
        s2 in "[n-z]{1,6}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("append.redb")).unwrap();

        let t1 = make_triple(graph_byte, 1, 0, &s1, "pred", "obj1");
        let t2 = make_triple(graph_byte, 2, 0, &s2, "pred", "obj2");

        let st1 = idx.rebuild(vec![t1.clone()]).unwrap();
        let ep1 = idx.epoch().unwrap();

        // Duplicate append must be a complete no-op.
        let st_dup = idx.append(vec![t1]).unwrap();
        prop_assert_eq!(st_dup, st1);
        prop_assert_eq!(idx.epoch().unwrap(), ep1);

        // Fresh append must increment count and epoch by 1.
        let st2 = idx.append(vec![t2]).unwrap();
        prop_assert_eq!(st2.count, 2);
        prop_assert_eq!(idx.epoch().unwrap(), ep1 + 1);

        let frontier = idx.per_graph_frontier(&[graph_byte; 32]).unwrap().unwrap();
        prop_assert_eq!(frontier.count, 2);
        prop_assert_eq!(idx.verify().unwrap(), st2);
    }

    /// Paginating a full-graph `Pattern` scan with any page size `1..=5`
    /// via `Continuation` returns the exact set of triples with zero duplicates.
    #[test]
    fn continuation_pagination_reconstructs_exact_triple_set(
        triples in arb_triples(9),
        page_limit in 1_usize..=5_usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("page.redb")).unwrap();
        // A single assertion key can index several distinct term tuples.
        let expected: HashSet<_> = triples.iter().cloned().collect();
        let state = idx.rebuild(triples).unwrap();
        prop_assert_eq!(state.count, expected.len() as u64);

        let pattern = Pattern {
            graph: [9; 32],
            subject: None,
            predicate: None,
            object: None,
        };
        let mut collected = Vec::new();
        let mut cursor = None;
        loop {
            let page = idx.scan(&pattern, cursor.as_ref(), page_limit).unwrap();
            prop_assert!(page.rows.len() <= page_limit);
            prop_assert!(page.next.is_none() || !page.rows.is_empty());
            collected.extend(page.rows);
            prop_assert!(collected.len() <= expected.len());
            match page.next {
                Some(tok) => cursor = Some(tok),
                None => break,
            }
        }

        prop_assert_eq!(collected.len() as u64, state.count);
        prop_assert_eq!(collected.into_iter().collect::<HashSet<_>>(), expected);
    }

    /// Retracting a specific assertion hides it from live scans and
    /// `lookup_assertions` (`is_retracted == true`), while `include_retracted: true`
    /// still surfaces it.
    #[test]
    fn retraction_hides_assertion_from_live_scan_but_preserves_raw_scan(
        graph_byte in 1_u8..200_u8,
        s1 in "[a-m]{1,6}",
        s2 in "[n-z]{1,6}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("retract.redb")).unwrap();

        let t1 = make_triple(graph_byte, 10, 0, &s1, "p", "o1");
        let t2 = make_triple(graph_byte, 20, 0, &s2, "p", "o2");
        let ret = RetractionEntry::assertion([graph_byte; 32], t1.key, [99; 32]);

        let batch = IndexBatch {
            triples: vec![t1.clone(), t2.clone()],
            retractions: vec![ret],
            ..IndexBatch::default()
        };
        idx.rebuild_all(batch).unwrap();

        let pattern = Pattern {
            graph: [graph_byte; 32],
            subject: None,
            predicate: None,
            object: None,
        };
        let live = idx.scan(&pattern, None, 10).unwrap();
        prop_assert_eq!(live.rows.len(), 1);
        prop_assert_eq!(live.rows[0].key, t2.key);

        let raw = idx
            .scan_with_options(&pattern, None, 10, ScanOptions { include_retracted: true })
            .unwrap();
        prop_assert_eq!(raw.rows.len(), 2);

        let session = idx.open_read_session().unwrap();
        prop_assert!(session.is_retracted(&[graph_byte; 32], t1.key).unwrap());
        prop_assert!(!session.is_retracted(&[graph_byte; 32], t2.key).unwrap());
        prop_assert!(session.lookup_assertions(&[graph_byte; 32], t1.key).unwrap().is_empty());
        prop_assert_eq!(session.lookup_assertions(&[graph_byte; 32], t2.key).unwrap().len(), 1);
    }

    /// A `GraphReadSession` holds a consistent snapshot that is unaffected by
    /// subsequent `append` commits on the same `GraphIndex`.
    #[test]
    fn read_session_preserves_snapshot_isolation_across_append(
        graph_byte in 1_u8..200_u8,
        s1 in "[a-m]{1,6}",
        s2 in "[n-z]{1,6}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("iso.redb")).unwrap();

        let t1 = make_triple(graph_byte, 1, 0, &s1, "p", "v1");
        let t2 = make_triple(graph_byte, 2, 0, &s2, "p", "v2");

        idx.rebuild(vec![t1]).unwrap();
        let session = idx.open_read_session().unwrap();
        let snap_epoch = session.epoch();
        let snap_count = session.state().triples.count;

        idx.append(vec![t2]).unwrap();
        prop_assert_eq!(idx.epoch().unwrap(), snap_epoch + 1);
        prop_assert_eq!(idx.state().unwrap().count, 2);

        // Snapshot session still observes the pre-append state.
        prop_assert_eq!(session.epoch(), snap_epoch);
        prop_assert_eq!(session.state().triples.count, snap_count);
    }
}

/// The primary scan and the assertion lookup agree on distinct terms sharing
/// a key. Only identical rows collapse, even across one-row page boundaries.
#[test]
fn shared_assertion_key_survives_pagination_and_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("shared-key.redb")).unwrap();
    let first = make_triple(9, 2, 2, "a", "p", "w");
    let second = make_triple(9, 2, 2, "a", "p", "x");
    let other = make_triple(9, 3, 2, "a", "p", "w");
    let rows = [first.clone(), second.clone(), first.clone(), other.clone()];
    let state = idx.rebuild(rows).unwrap();
    assert_eq!(state.count, 3);
    assert_eq!(idx.verify().unwrap(), state);

    let session = idx.open_read_session().unwrap();
    let matches = session.lookup_assertions(&first.graph, first.key).unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(
        matches.into_iter().collect::<HashSet<_>>(),
        HashSet::from([first.clone(), second.clone()])
    );

    let pattern = Pattern {
        graph: first.graph,
        subject: None,
        predicate: None,
        object: None,
    };
    let mut cursor = None;
    let mut remaining = HashSet::from([first, second, other]);
    for _ in 0..3 {
        let page = idx.scan(&pattern, cursor.as_ref(), 1).unwrap();
        assert_eq!(page.rows.len(), 1);
        assert!(remaining.remove(&page.rows[0]));
        cursor = page.next;
        assert_eq!(cursor.is_none(), remaining.is_empty());
    }
}
