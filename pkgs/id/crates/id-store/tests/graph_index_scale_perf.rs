//! Scale micro-benchmark, frontier/retraction property tests, backtracking
//! `dfs_join` reference-oracle checks, and no-precheck error-diagnostic checks
//! for `id_store::graph_index` and `id_store::graph_query_ir`.
//!
//! Oracles named per test:
//! - `bench_graph_index_ingest_rebuild_and_cross_graph_retraction_scan`:
//!   **reference** (`verify_all` + exact `GraphFrontier` + expected row counts)
//!   plus deterministic wall-clock & on-disk byte-per-triple measurements.
//! - `prop_frontier_and_retraction_match_reference_model`: **reference**
//!   (in-memory `BTreeMap`/`BTreeSet` model of assertions, retractions, and
//!   per-graph `(count, digest, graph_epoch)` frontiers across 3 graphs).
//! - `prop_dfs_join_backtracking_matches_brute_force_oracle`: **reference**
//!   (independent brute-force nested-loop relational evaluator over active
//!   assertions, checking repeated variables, multi-pattern joins, retractions,
//!   collisions, empty results, and cursor pagination).
//! - `test_unavailable_and_corrupt_diagnostics_preserved_without_precheck`:
//!   **reference** (expected `IndexError::Unavailable` / `UnsupportedSchema`
//!   diagnostics on uninitialized and bad-schema databases).
//! - `leading_graph_escape_and_prefix_boundary_cases`: **reference**
//!   (in-memory `BTreeSet` and `GraphFrontier` model over `0x00`, `0xFF`,
//!   alternating `0x00`/`0xFF`, and shared-31-byte-prefix graph IDs with empty,
//!   truncated, and full-graph prefixes plus cross-graph tombstones).
//!
//! ABI.md drift audit (Run 20270101-111755, base 69063b8b2f45):
//! Pure Rust `id-store` scale/performance and reference-oracle test suite
//! for `graph_index` and `graph_query_ir`; no `extern "C"`, `#[no_mangle]`,
//! or Roc host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::time::Instant;

use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query as CoreQuery, TermPattern, TriplePattern,
    Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;
use id_core::tuple::TupleEncoder;
use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphFrontier, GraphIndex, IndexBatch,
    IndexDurability, IndexError, IndexedTriple, Order, Pattern, ROW_CEILING, RetractionEntry,
    ScanDirection, ScanOptions, TypeTimeEntry, TypeTimeQuery, WillowEntry, row_key,
};
use id_store::graph_query_ir::{GraphJoinIR, run_core_query};
use proptest::prelude::*;
use redb::{Database, TableDefinition};

const META_TABLE: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("graph_index_meta");
const ROW_DIGEST_CONTEXT: &str = "id graph index row v1";
const G_HOT: [u8; 32] = [0x11; 32];
const G_TOMB: [u8; 32] = [0x22; 32];
const G_THIRD: [u8; 32] = [0x33; 32];
const GRAPHS: [[u8; 32]; 3] = [G_HOT, G_TOMB, G_THIRD];

fn xor_into(acc: &mut [u8; 32], d: &[u8; 32]) {
    for (a, b) in acc.iter_mut().zip(d) {
        *a ^= b;
    }
}

fn ref_row_digest(t: &IndexedTriple) -> [u8; 32] {
    blake3::derive_key(ROW_DIGEST_CONTEXT, &row_key(t, Order::Spo))
}

fn term_bytes(s: &str) -> Vec<u8> {
    Term::typed(1, s.as_bytes().to_vec()).to_bytes().unwrap()
}

fn make_triple(
    graph: [u8; 32],
    rec_id: u64,
    index: u32,
    s: &str,
    p: &str,
    o: &str,
) -> IndexedTriple {
    let mut record = [0u8; 32];
    record[..8].copy_from_slice(&rec_id.to_be_bytes());
    IndexedTriple {
        key: AssertionKey { record, index },
        graph,
        subject: term_bytes(s),
        predicate: term_bytes(p),
        object: term_bytes(o),
    }
}

struct AllowSet(BTreeSet<[u8; 32]>);
impl GraphReadPolicy for AllowSet {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.0.contains(g.as_bytes())
    }
    fn authority_generation(&self) -> u64 {
        1
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

/// Computes the exact analytical primary-4-table raw payload bytes per triple:
/// `355 + 4*(s+p+o)` plus `0x00 -> 0x00 0xFF` tuple escaping inside `s, p, o`
/// and fixed 32-byte `graph`/`record`/`row_digest` fields.
fn raw_primary_payload_bytes(t: &IndexedTriple) -> usize {
    let enc_len = |b: &[u8]| b.len() + 3 + b.iter().filter(|&&x| x == 0).count();
    let g = enc_len(&t.graph);
    let r = enc_len(&t.key.record);
    let s = enc_len(&t.subject);
    let p = enc_len(&t.predicate);
    let o = enc_len(&t.object);
    let idx_len = if t.key.index == 0 {
        1
    } else if t.key.index < 256 {
        2
    } else {
        3
    };
    let spo_pos_osp = 3 * (g + s + p + o + r + idx_len);
    let assertions_key = g + r + idx_len + enc_len(&ref_row_digest(t));
    let assertions_val = s + p + o;
    spo_pos_osp + assertions_key + assertions_val
}

/// Measures append_batch, rebuild_all, on-disk bytes/triple, cross-graph
/// retraction scan, and 3-pattern `dfs_join` on a deterministic 2,100-triple corpus.
///
/// Oracle: **reference** (`verify_all`, exact counts, exact `GraphFrontier`,
/// exact join match count).
#[test]
fn bench_graph_index_ingest_rebuild_and_cross_graph_retraction_scan() {
    let scratch = tempfile::tempdir().unwrap();
    let hot_n = 2_000usize;
    let tomb_n = 100usize;

    let mut hot_triples = Vec::with_capacity(hot_n);
    for i in 0..hot_n {
        let s = format!("node:{:04}", i % 200);
        let p = match i % 4 {
            0 => "edge:link",
            1 => "edge:tag",
            2 => "edge:ref",
            _ => "edge:own",
        };
        let o = format!("node:{:04}", (i + 1) % 200);
        hot_triples.push(make_triple(G_HOT, i as u64 + 1, 0, &s, p, &o));
    }
    let mut tomb_triples = Vec::with_capacity(tomb_n);
    let mut tomb_entries = Vec::new();
    for i in 0..tomb_n {
        let rec = 100_000 + i as u64;
        let t = make_triple(
            G_TOMB,
            rec,
            0,
            &format!("t:{i:03}"),
            "edge:tomb",
            &format!("v:{i:03}"),
        );
        if i < 5 {
            let mut rrec = [0u8; 32];
            rrec[..8].copy_from_slice(&(200_000 + i as u64).to_be_bytes());
            tomb_entries.push(RetractionEntry::assertion(G_TOMB, t.key, rrec));
        }
        tomb_triples.push(t);
    }

    let raw_sum: usize = hot_triples
        .iter()
        .chain(tomb_triples.iter())
        .map(raw_primary_payload_bytes)
        .sum();
    let total_triples = hot_triples.len() + tomb_triples.len();

    // 1. Batched append_batch (210 small batches of 10 triples + 1 retraction batch).
    let append_path = scratch.path().join("append.redb");
    let append_idx = GraphIndex::open(&append_path).unwrap();
    append_idx.rebuild_all(IndexBatch::default()).unwrap();
    let t_append = Instant::now();
    for chunk in hot_triples.chunks(10) {
        append_idx
            .commit_batch(
                IndexBatch {
                    triples: chunk.to_vec(),
                    ..IndexBatch::default()
                },
                IndexDurability::Eventual,
            )
            .unwrap();
    }
    append_idx
        .commit_batch(
            IndexBatch {
                triples: tomb_triples.clone(),
                retractions: tomb_entries.clone(),
                ..IndexBatch::default()
            },
            IndexDurability::Immediate,
        )
        .unwrap();
    let append_ms = t_append.elapsed().as_secs_f64() * 1000.0;
    let append_state = append_idx.verify_all().unwrap();
    assert_eq!(append_state.triples.count, total_triples as u64);
    assert_eq!(append_state.retractions.count, 5);

    // 2. Shuffled rebuild_all (tests pre-sort B-tree leaf locality + batched frontiers).
    let mut shuffled: Vec<IndexedTriple> = hot_triples
        .iter()
        .chain(tomb_triples.iter())
        .cloned()
        .collect();
    // Deterministic Fisher-Yates shuffle.
    let mut rng = 0x5EED_CAFE_1234_5678_u64;
    for i in (1..shuffled.len()).rev() {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (rng as usize) % (i + 1);
        shuffled.swap(i, j);
    }
    let rebuild_path = scratch.path().join("rebuild.redb");
    let rebuild_idx = GraphIndex::open(&rebuild_path).unwrap();
    let t_rebuild = Instant::now();
    let rebuild_state = rebuild_idx
        .rebuild_all(IndexBatch {
            triples: shuffled,
            retractions: tomb_entries,
            ..IndexBatch::default()
        })
        .unwrap();
    let rebuild_ms = t_rebuild.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(rebuild_state, append_state);
    assert_eq!(rebuild_idx.verify_all().unwrap(), append_state);

    let disk_bytes = std::fs::metadata(&rebuild_path).unwrap().len();
    let bytes_per_triple = disk_bytes as f64 / total_triples as f64;
    let raw_bytes_per_triple = raw_sum as f64 / total_triples as f64;

    // Reference frontier check (G_HOT untouched by G_TOMB tombstones).
    let mut hot_exp = GraphFrontier::default();
    for t in &hot_triples {
        hot_exp.count += 1;
        xor_into(&mut hot_exp.digest, &ref_row_digest(t));
        hot_exp.graph_epoch += 1;
    }
    assert_eq!(
        rebuild_idx.per_graph_frontier(&G_HOT).unwrap(),
        Some(hot_exp)
    );
    assert_eq!(
        append_idx.per_graph_frontier(&G_HOT).unwrap(),
        Some(hot_exp)
    );
    let mut tomb_rebuild_exp = GraphFrontier::default();
    for t in &tomb_triples {
        tomb_rebuild_exp.count += 1;
        xor_into(&mut tomb_rebuild_exp.digest, &ref_row_digest(t));
        tomb_rebuild_exp.graph_epoch += 1;
    }
    for t in tomb_triples.iter().take(5) {
        tomb_rebuild_exp.count -= 1;
        xor_into(&mut tomb_rebuild_exp.digest, &ref_row_digest(t));
        tomb_rebuild_exp.graph_epoch += 1;
    }
    // `commit_batch` applies retractions before triples in the same batch, so
    // the 5 retracted rows never touch the frontier (same count/digest, epoch 95 vs 105).
    let tomb_append_exp = GraphFrontier {
        count: tomb_rebuild_exp.count,
        digest: tomb_rebuild_exp.digest,
        graph_epoch: (tomb_n - 5) as u64,
    };
    assert_eq!(tomb_rebuild_exp.count, (tomb_n - 5) as u64);
    assert_eq!(tomb_rebuild_exp.graph_epoch, (tomb_n + 5) as u64);
    assert_eq!(
        rebuild_idx.per_graph_frontier(&G_TOMB).unwrap(),
        Some(tomb_rebuild_exp)
    );
    assert_eq!(
        append_idx.per_graph_frontier(&G_TOMB).unwrap(),
        Some(tomb_append_exp)
    );

    // 3. Repeated full scans of G_HOT (0 retractions) while G_TOMB holds 5 tombstones.
    let session = rebuild_idx.open_read_session().unwrap();
    let pat_all = Pattern {
        graph: G_HOT,
        subject: None,
        predicate: None,
        object: None,
    };
    let t_scan = Instant::now();
    let mut scanned_total = 0usize;
    for _ in 0..50 {
        let mut after = None;
        loop {
            let page = session
                .scan_with_options(&pat_all, after.as_ref(), 500, ScanOptions::default())
                .unwrap();
            scanned_total += page.rows.len();
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
    }
    let scan_ms = t_scan.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(scanned_total, hot_n * 50);

    // 4. Multi-pattern 3-hop chain join in GraphJoinIR (exercises dfs_join backtracking + keyset cursor paging).
    let vx = Variable::new("x").unwrap();
    let vy = Variable::new("y").unwrap();
    let vz = Variable::new("z").unwrap();
    let p_link = Term::typed(1, b"edge:link".to_vec());
    let p_tag = Term::typed(1, b"edge:tag".to_vec());
    let p_ref = Term::typed(1, b"edge:ref".to_vec());
    let query = CoreQuery {
        patterns: vec![
            TriplePattern {
                graph: Some(LogicalGraphId::new(G_HOT)),
                subject: Some(TermPattern::Var(vx.clone())),
                predicate: Some(TermPattern::Exact(p_link)),
                object: Some(TermPattern::Var(vy.clone())),
            },
            TriplePattern {
                graph: Some(LogicalGraphId::new(G_HOT)),
                subject: Some(TermPattern::Var(vy)),
                predicate: Some(TermPattern::Exact(p_tag)),
                object: Some(TermPattern::Var(vz.clone())),
            },
            TriplePattern {
                graph: Some(LogicalGraphId::new(G_HOT)),
                subject: Some(TermPattern::Var(vz.clone())),
                predicate: Some(TermPattern::Exact(p_ref)),
                object: None,
            },
        ],
        projection: vec![vx, vz],
        limit: Some(ROW_CEILING as u32),
        cursor: None,
    };
    let policy = AllowSet(BTreeSet::from([G_HOT]));
    let t_join = Instant::now();
    let mut join_rows = 0usize;
    for iter in 0..20 {
        let mut cursor = None;
        let mut total_this_run = 0usize;
        loop {
            let mut q_page = query.clone();
            q_page.cursor = cursor;
            let page = GraphJoinIR::new(q_page)
                .unwrap()
                .execute(&rebuild_idx, &policy, &Profile::INITIAL)
                .unwrap();
            assert_eq!(page.complete, page.next_cursor.is_none());
            total_this_run += page.rows.len();
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        if iter == 0 {
            join_rows = total_this_run;
        } else {
            assert_eq!(
                total_this_run, join_rows,
                "join iteration {iter} count drifted"
            );
        }
    }
    let join_ms = t_join.elapsed().as_secs_f64() * 1000.0;

    // Reference check: count matching (i, j, k) chains independently.
    let links: Vec<_> = hot_triples
        .iter()
        .filter(|t| t.predicate == term_bytes("edge:link"))
        .collect();
    let tags: Vec<_> = hot_triples
        .iter()
        .filter(|t| t.predicate == term_bytes("edge:tag"))
        .collect();
    let refs: Vec<_> = hot_triples
        .iter()
        .filter(|t| t.predicate == term_bytes("edge:ref"))
        .collect();
    let mut ref_count = 0usize;
    for a in &links {
        for b in &tags {
            if a.object == b.subject {
                for c in &refs {
                    if b.object == c.subject {
                        ref_count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(join_rows, ref_count);

    eprintln!(
        "scale_perf triples={total_triples} append_ms={append_ms:.3} rebuild_ms={rebuild_ms:.3} \
         disk_bytes={disk_bytes} bytes_per_triple={bytes_per_triple:.1} raw_primary_bpt={raw_bytes_per_triple:.1} \
         scan_50x_ms={scan_ms:.3} join_20x_ms={join_ms:.3} join_rows={join_rows}"
    );
}

#[derive(Debug, Clone)]
enum ModelOp {
    Insert {
        graph_idx: usize,
        rec: u64,
        idx: u32,
        s: u8,
        p: u8,
        o: u8,
    },
    RetractAssertion {
        graph_idx: usize,
        rec: u64,
        idx: u32,
        rrec: u64,
    },
    RetractRecord {
        graph_idx: usize,
        rec: u64,
        rrec: u64,
    },
}

fn op_strategy() -> impl Strategy<Value = ModelOp> {
    prop_oneof![
        (0..3usize, 1..6u64, 0..3u32, 0..4u8, 0..3u8, 0..4u8).prop_map(
            |(graph_idx, rec, idx, s, p, o)| ModelOp::Insert {
                graph_idx,
                rec,
                idx,
                s,
                p,
                o
            }
        ),
        (0..3usize, 1..6u64, 0..3u32, 10..20u64).prop_map(|(graph_idx, rec, idx, rrec)| {
            ModelOp::RetractAssertion {
                graph_idx,
                rec,
                idx,
                rrec,
            }
        }),
        (0..3usize, 1..6u64, 20..30u64).prop_map(|(graph_idx, rec, rrec)| ModelOp::RetractRecord {
            graph_idx,
            rec,
            rrec
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Oracle: **reference** (exact in-memory BTreeSet/BTreeMap model of active
    /// assertions, retractions, per-graph `(count, digest, graph_epoch)`, and
    /// primary/secondary scan outputs across graphs with and without tombstones).
    #[test]
    fn prop_frontier_and_retraction_match_reference_model(
        ops in proptest::collection::vec(op_strategy(), 1..40),
    ) {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("prop-frontier.redb");
        let idx = GraphIndex::open(&path).unwrap();
        idx.rebuild_all(IndexBatch::default()).unwrap();

        let mut all_triples: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut stored_triples: Vec<IndexedTriple> = Vec::new();
        let mut retractions_whole: BTreeSet<([u8; 32], [u8; 32])> = BTreeSet::new();
        let mut retractions_one: BTreeSet<([u8; 32], AssertionKey)> = BTreeSet::new();
        let mut retraction_keys: BTreeSet<([u8; 32], [u8; 32], Option<u32>, [u8; 32])> = BTreeSet::new();
        let mut frontiers: BTreeMap<[u8; 32], GraphFrontier> = BTreeMap::new();

        let is_retracted = |g: [u8; 32], k: AssertionKey, rw: &BTreeSet<_>, ro: &BTreeSet<_>| {
            rw.contains(&(g, k.record)) || ro.contains(&(g, k))
        };

        for chunk in ops.chunks(4) {
            let mut batch = IndexBatch::default();
            for op in chunk {
                match *op {
                    ModelOp::Insert { graph_idx, rec, idx: i, s, p, o } => {
                        let t = make_triple(GRAPHS[graph_idx], rec, i, &format!("s{s}"), &format!("p{p}"), &format!("o{o}"));
                        batch.triples.push(t);
                    }
                    ModelOp::RetractAssertion { graph_idx, rec, idx: i, rrec } => {
                        let mut rr = [0u8; 32];
                        rr[..8].copy_from_slice(&rrec.to_be_bytes());
                        let mut tr = [0u8; 32];
                        tr[..8].copy_from_slice(&rec.to_be_bytes());
                        batch.retractions.push(RetractionEntry::assertion(
                            GRAPHS[graph_idx],
                            AssertionKey { record: tr, index: i },
                            rr,
                        ));
                    }
                    ModelOp::RetractRecord { graph_idx, rec, rrec } => {
                        let mut rr = [0u8; 32];
                        rr[..8].copy_from_slice(&rrec.to_be_bytes());
                        let mut tr = [0u8; 32];
                        tr[..8].copy_from_slice(&rec.to_be_bytes());
                        batch.retractions.push(RetractionEntry::whole_record(
                            GRAPHS[graph_idx],
                            tr,
                            rr,
                        ));
                    }
                }
            }
            // Mirror commit_batch order: retractions first, then triples.
            for r in &batch.retractions {
                let newly_hidden: Vec<IndexedTriple> = stored_triples
                    .iter()
                    .filter(|t| {
                        t.graph == r.graph
                            && t.key.record == r.target_record
                            && r.target_index.is_none_or(|ti| t.key.index == ti)
                            && !is_retracted(t.graph, t.key, &retractions_whole, &retractions_one)
                    })
                    .cloned()
                    .collect();
                let rkey = (r.graph, r.target_record, r.target_index, r.retraction_record);
                if retraction_keys.insert(rkey) {
                    match r.target_index {
                        Some(ti) => { retractions_one.insert((r.graph, AssertionKey { record: r.target_record, index: ti })); }
                        None => { retractions_whole.insert((r.graph, r.target_record)); }
                    }
                    for t in newly_hidden {
                        let gf = frontiers.entry(t.graph).or_default();
                        gf.count = gf.count.saturating_sub(1);
                        xor_into(&mut gf.digest, &ref_row_digest(&t));
                        gf.graph_epoch += 1;
                    }
                }
            }
            for t in &batch.triples {
                let sk = row_key(t, Order::Spo);
                if all_triples.insert(sk) {
                    stored_triples.push(t.clone());
                    if !is_retracted(t.graph, t.key, &retractions_whole, &retractions_one) {
                        let gf = frontiers.entry(t.graph).or_default();
                        gf.count += 1;
                        xor_into(&mut gf.digest, &ref_row_digest(t));
                        gf.graph_epoch += 1;
                    }
                }
            }
            idx.commit_batch(batch, IndexDurability::Eventual).unwrap();
        }

        idx.verify_all().unwrap();
        let session = idx.open_read_session().unwrap();
        for g in GRAPHS {
            prop_assert_eq!(session.per_graph_frontier(&g).unwrap(), frontiers.get(&g).copied());
            let page = session
                .scan_with_options(
                    &Pattern { graph: g, subject: None, predicate: None, object: None },
                    None,
                    ROW_CEILING,
                    ScanOptions::default(),
                )
                .unwrap();
            let mut got: BTreeSet<Vec<u8>> = page.rows.iter().map(|r| row_key(r, Order::Spo)).collect();
            let want: BTreeSet<Vec<u8>> = stored_triples
                .iter()
                .filter(|t| t.graph == g && !is_retracted(t.graph, t.key, &retractions_whole, &retractions_one))
                .map(|t| row_key(t, Order::Spo))
                .collect();
            prop_assert_eq!(&got, &want);
            // prefix_exists matches !want.is_empty().
            let g_pfx = TupleEncoder::new().bytes(&g).build();
            let (exists, _) = session.prefix_exists(Order::Spo, &g_pfx).unwrap();
            prop_assert_eq!(exists, !want.is_empty());
            // seek_after agrees with scan.
            let (pairs, more, _) = session.seek_after(Order::Spo, &g_pfx, Bound::Included(g_pfx.as_slice()), ROW_CEILING).unwrap();
            prop_assert!(!more);
            got = pairs.iter().map(|(_, r)| row_key(r, Order::Spo)).collect();
            prop_assert_eq!(got, want);
        }
    }

    /// Oracle: **reference** (independent brute-force nested-loop evaluator
    /// verifying `GraphJoinIR`/`dfs_join` backtracking with shared vars,
    /// repeated vars in one pattern, collisions, retractions, and pagination).
    #[test]
    fn prop_dfs_join_backtracking_matches_brute_force_oracle(
        triples_spec in proptest::collection::vec((0..2usize, 1..5u64, 0..2u32, 0..4u8, 0..3u8, 0..4u8), 0..22),
        retract_rec in 1..5u64,
        page_limit in prop_oneof![Just(1u32), Just(2), Just(5), Just(100)],
        repeat_var in any::<bool>(),
    ) {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("prop-join.redb");
        let idx = GraphIndex::open(&path).unwrap();

        let mut triples = Vec::new();
        let mut active_set: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut active: Vec<IndexedTriple> = Vec::new();
        let mut rr = [0u8; 32];
        rr[..8].copy_from_slice(&999u64.to_be_bytes());
        let mut tr = [0u8; 32];
        tr[..8].copy_from_slice(&retract_rec.to_be_bytes());
        let retr = vec![RetractionEntry::whole_record(G_HOT, tr, rr)];

        for (gi, rec, i, s, p, o) in triples_spec {
            let g = GRAPHS[gi];
            let t = make_triple(g, rec, i, &format!("n{s}"), &format!("p{p}"), &format!("n{o}"));
            let k = row_key(&t, Order::Spo);
            if active_set.insert(k) && !(g == G_HOT && t.key.record == tr) {
                active.push(t.clone());
            }
            triples.push(t);
        }
        idx.rebuild_all(IndexBatch { triples, retractions: retr, ..IndexBatch::default() }).unwrap();

        let vx = Variable::new("x").unwrap();
        let vy = Variable::new("y").unwrap();
        let vz = Variable::new("z").unwrap();
        let query = CoreQuery {
            patterns: if repeat_var {
                // Pattern with repeated variable ?x in both subject and object.
                vec![
                    TriplePattern {
                        graph: None,
                        subject: Some(TermPattern::Var(vx.clone())),
                        predicate: Some(TermPattern::Var(vy.clone())),
                        object: Some(TermPattern::Var(vx.clone())),
                    },
                    TriplePattern {
                        graph: None,
                        subject: Some(TermPattern::Var(vx.clone())),
                        predicate: None,
                        object: Some(TermPattern::Var(vz.clone())),
                    },
                ]
            } else {
                vec![
                    TriplePattern {
                        graph: None,
                        subject: Some(TermPattern::Var(vx.clone())),
                        predicate: Some(TermPattern::Exact(Term::typed(1, b"p0".to_vec()))),
                        object: Some(TermPattern::Var(vy.clone())),
                    },
                    TriplePattern {
                        graph: None,
                        subject: Some(TermPattern::Var(vy.clone())),
                        predicate: Some(TermPattern::Exact(Term::typed(1, b"p1".to_vec()))),
                        object: Some(TermPattern::Var(vz.clone())),
                    },
                ]
            },
            projection: vec![vx, vy, vz],
            limit: Some(page_limit),
            cursor: None,
        };
        let policy = AllowSet(BTreeSet::from([G_HOT, G_TOMB]));

        // Walk all pages via keyset cursor.
        let mut got_rows: Vec<Vec<Vec<u8>>> = Vec::new();
        let mut cursor = None;
        loop {
            let mut qq = query.clone();
            qq.cursor = cursor;
            let page = run_core_query(&qq, &idx, &policy, &Profile::INITIAL).unwrap();
            for row in page.rows {
                got_rows.push(row.values.iter().map(|t| t.to_bytes().unwrap()).collect());
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }

        // Brute-force reference oracle over active triples.
        let mut want_rows: Vec<Vec<Vec<u8>>> = Vec::new();
        let p0 = term_bytes("p0");
        let p1 = term_bytes("p1");
        for a in &active {
            if repeat_var {
                if a.subject != a.object { continue; }
                for b in &active {
                    if b.subject == a.subject {
                        want_rows.push(vec![a.subject.clone(), a.predicate.clone(), b.object.clone()]);
                    }
                }
            } else {
                if a.predicate != p0 { continue; }
                for b in &active {
                    if b.predicate == p1 && b.subject == a.object {
                        want_rows.push(vec![a.subject.clone(), a.object.clone(), b.object.clone()]);
                    }
                }
            }
        }
        got_rows.sort();
        want_rows.sort();
        prop_assert_eq!(got_rows, want_rows);
    }
}

/// Oracle: **reference** (exact `IndexError::Unavailable("meta")` and
/// `IndexError::UnsupportedSchema(99)` variants after removing `precheck_available`).
#[test]
fn test_unavailable_and_corrupt_diagnostics_preserved_without_precheck() {
    let scratch = tempfile::tempdir().unwrap();
    let empty_path = scratch.path().join("empty.redb");
    let empty = GraphIndex::open(&empty_path).unwrap();

    let t = make_triple(G_HOT, 1, 0, "a", "p", "b");
    let tt = TypeTimeEntry {
        graph: G_HOT,
        type_tag: b"t".to_vec(),
        created_or_seq: 1,
        subject_id: b"a".to_vec(),
        key: t.key,
        summary_bytes: Vec::new(),
    };
    let aseq = AuthorSeqEntry {
        graph: G_HOT,
        author_pk: [1; 32],
        seq: 1,
        key: t.key,
    };
    let willow = WillowEntry {
        namespace_id: G_HOT,
        subspace_id: [1; 32],
        path: b"p".to_vec(),
        timestamp: 1,
        record: [1; 32],
        payload_digest: [2; 32],
        payload_len: 3,
        auth_ref: [0; 32],
    };
    let retr = RetractionEntry::whole_record(G_HOT, [1; 32], [2; 32]);

    assert!(matches!(
        empty.append([t.clone()]),
        Err(IndexError::Unavailable("meta"))
    ));
    assert!(matches!(
        empty.commit_batch(IndexBatch::default(), IndexDurability::Immediate),
        Err(IndexError::Unavailable("meta"))
    ));
    assert!(matches!(
        empty.append_type_time([tt]),
        Err(IndexError::Unavailable("meta"))
    ));
    assert!(matches!(
        empty.append_author_seq([aseq]),
        Err(IndexError::Unavailable("meta"))
    ));
    assert!(matches!(
        empty.append_willow_3d([willow]),
        Err(IndexError::Unavailable("meta"))
    ));
    assert!(matches!(
        empty.retract_batch([retr]),
        Err(IndexError::Unavailable("meta"))
    ));
    // Also exercise secondary scan sanity on a valid DB.
    empty.rebuild_all(IndexBatch::default()).unwrap();
    let tt_q = TypeTimeQuery {
        graph: G_HOT,
        type_tag: b"t".to_vec(),
        time_start: None,
        time_end: None,
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    let as_q = AuthorSeqQuery {
        graph: G_HOT,
        author_pk: [1; 32],
        seq_start: None,
        seq_end: None,
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    assert!(
        empty
            .scan_type_time(&tt_q, None, 10)
            .unwrap()
            .rows
            .is_empty()
    );
    assert!(
        empty
            .scan_author_seq(&as_q, None, 10)
            .unwrap()
            .rows
            .is_empty()
    );
    drop(empty);

    let bad_path = scratch.path().join("bad-schema.redb");
    let db = Database::create(&bad_path).unwrap();
    let w = db.begin_write().unwrap();
    w.open_table(META_TABLE)
        .unwrap()
        .insert("schema", 99_u64.to_be_bytes().as_slice())
        .unwrap();
    w.commit().unwrap();
    drop(db);
    let bad = GraphIndex::open(&bad_path).unwrap();
    assert!(matches!(
        bad.append([t]),
        Err(IndexError::UnsupportedSchema(99))
    ));
    assert!(matches!(
        bad.commit_batch(IndexBatch::default(), IndexDurability::Immediate),
        Err(IndexError::UnsupportedSchema(99))
    ));
}

/// Oracle: **reference** (exact in-memory `BTreeSet` and `GraphFrontier` model
/// covering `0x00`/`0xFF`/alternating/both-direction shared-31-byte-prefix
/// graph IDs, empty and truncated tuple prefixes in `seek_after`/`prefix_exists`,
/// and cross-graph whole-record and per-assertion tombstones).
#[test]
fn leading_graph_escape_and_prefix_boundary_cases() {
    let g_zero = [0x00_u8; 32];
    let g_ff = [0xFF_u8; 32];
    let mut g_alt = [0x00_u8; 32];
    for (i, byte) in g_alt.iter_mut().enumerate() {
        *byte = if i % 2 == 0 { 0x00 } else { 0xFF };
    }
    let mut g_pfx0 = [0x42_u8; 32];
    g_pfx0[31] = 0x00;
    let mut g_pfx1 = [0x42_u8; 32];
    g_pfx1[31] = 0x01;
    let mut g_pfx2 = [0x43_u8; 32];
    g_pfx2[31] = 0x00;
    let mut g_pfx3 = [0x43_u8; 32];
    g_pfx3[31] = 0x01;
    let g_noise = [0x77_u8; 32];
    let edge_graphs = [g_zero, g_ff, g_alt, g_pfx0, g_pfx1, g_pfx2, g_pfx3, g_noise];

    let mut triples = Vec::new();
    for (gi, &g) in edge_graphs.iter().enumerate() {
        triples.push(make_triple(g, 1, 0, "s0", "p0", "o0"));
        triples.push(make_triple(g, 2, 0, "s1", "p1", "o1"));
        if gi % 2 == 0 {
            triples.push(make_triple(g, 2, 1, "s2", "p2", "o2"));
        }
    }

    let mut rrec = [0xAA_u8; 32];
    let mut target_whole = [0x00_u8; 32];
    target_whole[..8].copy_from_slice(&1_u64.to_be_bytes());
    let mut target_one = [0x00_u8; 32];
    target_one[..8].copy_from_slice(&2_u64.to_be_bytes());
    // Retract whole record 1 in g_zero and assertion (2, 0) in g_pfx0 and g_pfx3.
    // Keep g_alt clean (so raw unescaped g_zero_pfx[1..33] == g_alt is absent
    // from RETRACTIONS) and keep g_pfx2 clean (symmetric to g_pfx1) while
    // placing the non-matching tombstone on unrelated g_noise.
    let retractions = vec![
        RetractionEntry::whole_record(g_zero, target_whole, rrec),
        RetractionEntry::assertion(
            g_pfx0,
            AssertionKey {
                record: target_one,
                index: 0,
            },
            {
                rrec[31] = 0xAB;
                rrec
            },
        ),
        RetractionEntry::assertion(
            g_pfx3,
            AssertionKey {
                record: target_one,
                index: 0,
            },
            {
                rrec[31] = 0xAC;
                rrec
            },
        ),
        RetractionEntry::whole_record(g_noise, [0x99_u8; 32], {
            rrec[31] = 0xAD;
            rrec
        }),
    ];

    let is_hidden = |t: &IndexedTriple| {
        (t.graph == g_zero && t.key.record == target_whole)
            || ((t.graph == g_pfx0 || t.graph == g_pfx3)
                && t.key.record == target_one
                && t.key.index == 0)
    };

    let scratch = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(scratch.path().join("escape-boundaries.redb")).unwrap();
    idx.rebuild_all(IndexBatch {
        triples: triples.clone(),
        retractions,
        ..IndexBatch::default()
    })
    .unwrap();
    idx.verify_all().unwrap();

    // Check full (count, digest, graph_epoch) frontier for every edge-case graph.
    for g in edge_graphs {
        let mut want_frontier = GraphFrontier::default();
        for t in triples.iter().filter(|t| t.graph == g) {
            want_frontier.count += 1;
            xor_into(&mut want_frontier.digest, &ref_row_digest(t));
            want_frontier.graph_epoch += 1;
        }
        for t in triples.iter().filter(|t| t.graph == g && is_hidden(t)) {
            want_frontier.count -= 1;
            xor_into(&mut want_frontier.digest, &ref_row_digest(t));
            want_frontier.graph_epoch += 1;
        }
        assert_eq!(idx.per_graph_frontier(&g).unwrap(), Some(want_frontier));
    }

    let active_keys: BTreeSet<Vec<u8>> = triples
        .iter()
        .filter(|t| !is_hidden(t))
        .map(|t| row_key(t, Order::Spo))
        .collect();

    let session = idx.open_read_session().unwrap();
    let g_zero_pfx = TupleEncoder::new().bytes(&g_zero).build();
    let g_alt_pfx = TupleEncoder::new().bytes(&g_alt).build();
    let g_pfx0_pfx = TupleEncoder::new().bytes(&g_pfx0).build();
    let g_pfx1_pfx = TupleEncoder::new().bytes(&g_pfx1).build();
    let g_pfx2_pfx = TupleEncoder::new().bytes(&g_pfx2).build();
    let g_pfx3_pfx = TupleEncoder::new().bytes(&g_pfx3).build();
    let g_noise_pfx = TupleEncoder::new().bytes(&g_noise).build();
    let g_ff_pfx = TupleEncoder::new().bytes(&g_ff).build();
    let shared_31_raw = TupleEncoder::new().bytes_prefix(&g_pfx0[..31]).build();
    let shared_31_rev = TupleEncoder::new().bytes_prefix(&g_pfx2[..31]).build();
    let probes: Vec<&[u8]> = vec![
        b"",
        &[0x01],
        &g_zero_pfx[..10],
        &g_zero_pfx[..g_zero_pfx.len() - 1],
        &g_alt_pfx[..g_alt_pfx.len() - 2],
        &g_pfx2_pfx[..10],
        &shared_31_raw,
        &shared_31_rev,
        &g_zero_pfx,
        &g_ff_pfx,
        &g_alt_pfx,
        &g_pfx0_pfx,
        &g_pfx1_pfx,
        &g_pfx2_pfx,
        &g_pfx3_pfx,
        &g_noise_pfx,
    ];
    for (pi, pfx) in probes.into_iter().enumerate() {
        let want: BTreeSet<Vec<u8>> = active_keys
            .iter()
            .filter(|k| k.starts_with(pfx))
            .cloned()
            .collect();
        let (exists, _) = session.prefix_exists(Order::Spo, pfx).unwrap();
        assert_eq!(
            exists,
            !want.is_empty(),
            "prefix_exists mismatch for probe {pi} (len={})",
            pfx.len()
        );
        let (pairs, more, _) = session
            .seek_after(Order::Spo, pfx, Bound::Included(pfx), ROW_CEILING)
            .unwrap();
        assert!(!more);
        let got: BTreeSet<Vec<u8>> = pairs.iter().map(|(_, r)| row_key(r, Order::Spo)).collect();
        assert_eq!(
            got,
            want,
            "seek_after mismatch for probe {pi} (len={})",
            pfx.len()
        );
    }
}
