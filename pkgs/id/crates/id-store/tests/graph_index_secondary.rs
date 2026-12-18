//! Comprehensive integration and property tests for `GraphIndex` schema v2
//! secondary covering indexes (`graph_type_time`, `graph_author_seq`,
//! `graph_willow_3d`), incremental retractions (`graph_retractions`),
//! O(log N) Willow 3D zig-zag seeks, pruning, conflict protection, cursor
//! security, cold reopen persistence, concurrency, and 8-table `verify_all()`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, FullIndexState, GraphIndex,
    INDEX_SCHEMA, IndexBatch, IndexError, IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Pattern, ROW_CEILING, RetractionEntry, RetractionFilter,
    RetractionQuery, ScanDirection, ScanOptions, TypeTimeEntry, TypeTimeQuery, WILLOW_VALUE_BYTES,
    Willow3dQuery, WillowEntry, author_seq_key, decode_author_seq, decode_retraction,
    decode_type_time, decode_willow_3d, retraction_key, type_time_key, willow_3d_key,
    willow_3d_value,
};
use proptest::prelude::*;
use redb::{Database, TableDefinition};

const TYPE_TIME: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_type_time");
const AUTHOR_SEQ: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_author_seq");
const WILLOW_3D: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_willow_3d");
const RETRACTIONS: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_retractions");
const META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("graph_index_meta");

const GRAPHS: [[u8; 32]; 2] = [[0x11; 32], [0x22; 32]];
const AUTHORS: [[u8; 32]; 3] = [[0xA1; 32], [0xB2; 32], [0xC3; 32]];
const EDGE_U64S: [u64; 8] = [
    0,
    1,
    255,
    256,
    i64::MAX as u64,
    (i64::MAX as u64) + 1,
    u64::MAX - 1,
    u64::MAX,
];

const fn rec(id: u8) -> [u8; 32] {
    let mut b = [0_u8; 32];
    b[0] = id;
    b[31] = id.wrapping_mul(37).wrapping_add(1);
    b
}

fn tamper(path: &Path, edit: impl FnOnce(&redb::WriteTransaction)) {
    let db = Database::create(path).unwrap();
    let txn = db.begin_write().unwrap();
    edit(&txn);
    txn.commit().unwrap();
}

// ---------------------------------------------------------------------------
// Independent in-memory oracle.
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MemoryOracle {
    triples: BTreeMap<Vec<u8>, IndexedTriple>,
    type_time: BTreeMap<Vec<u8>, TypeTimeEntry>,
    author_seq: BTreeMap<Vec<u8>, AuthorSeqEntry>,
    willow_3d: BTreeMap<Vec<u8>, WillowEntry>,
    retractions: BTreeMap<Vec<u8>, RetractionEntry>,
}

impl MemoryOracle {
    fn apply(&mut self, batch: &IndexBatch) {
        for t in &batch.triples {
            let k = id_store::graph_index::row_key(t, id_store::graph_index::Order::Spo);
            self.triples.entry(k).or_insert_with(|| t.clone());
        }
        for e in &batch.type_time {
            let k = type_time_key(e);
            self.type_time.entry(k).or_insert_with(|| e.clone());
        }
        for e in &batch.author_seq {
            let k = author_seq_key(e);
            self.author_seq.entry(k).or_insert(*e);
        }
        for e in &batch.willow_3d {
            let k = willow_3d_key(e);
            self.willow_3d.entry(k).or_insert_with(|| e.clone());
        }
        for r in &batch.retractions {
            let k = retraction_key(r);
            self.retractions.entry(k).or_insert(*r);
        }
    }

    fn is_record_retracted(&self, graph: [u8; 32], record: [u8; 32]) -> bool {
        self.retractions
            .values()
            .any(|r| r.graph == graph && r.target_record == record && r.target_index.is_none())
    }

    fn is_assertion_retracted(&self, graph: [u8; 32], key: AssertionKey) -> bool {
        self.is_record_retracted(graph, key.record)
            || self.retractions.values().any(|r| {
                r.graph == graph
                    && r.target_record == key.record
                    && r.target_index == Some(key.index)
            })
    }

    fn query_primary(&self, pattern: &Pattern, include_retracted: bool) -> Vec<IndexedTriple> {
        let (order, _) = id_store::graph_index::plan(pattern);
        let mut out: Vec<(Vec<u8>, IndexedTriple)> = self
            .triples
            .values()
            .filter(|t| {
                t.graph == pattern.graph
                    && pattern
                        .subject
                        .as_deref()
                        .is_none_or(|s| t.subject.as_slice() == s)
                    && pattern
                        .predicate
                        .as_deref()
                        .is_none_or(|p| t.predicate.as_slice() == p)
                    && pattern
                        .object
                        .as_deref()
                        .is_none_or(|o| t.object.as_slice() == o)
                    && (include_retracted || !self.is_assertion_retracted(t.graph, t.key))
            })
            .map(|t| (id_store::graph_index::row_key(t, order), t.clone()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.into_iter().map(|(_, t)| t).collect()
    }

    fn query_type_time(&self, q: &TypeTimeQuery) -> Vec<TypeTimeEntry> {
        let mut out: Vec<TypeTimeEntry> = self
            .type_time
            .values()
            .filter(|e| {
                e.graph == q.graph
                    && e.type_tag == q.type_tag
                    && q.time_start.is_none_or(|s| e.created_or_seq >= s)
                    && q.time_end.is_none_or(|end| e.created_or_seq < end)
                    && (q.include_retracted || !self.is_assertion_retracted(e.graph, e.key))
            })
            .cloned()
            .collect();
        if q.direction == ScanDirection::Desc {
            out.reverse();
        }
        out
    }

    fn query_author_seq(&self, q: &AuthorSeqQuery) -> Vec<AuthorSeqEntry> {
        let mut out: Vec<AuthorSeqEntry> = self
            .author_seq
            .values()
            .filter(|e| {
                e.graph == q.graph
                    && e.author_pk == q.author_pk
                    && q.seq_start.is_none_or(|s| e.seq >= s)
                    && q.seq_end.is_none_or(|end| e.seq < end)
                    && (q.include_retracted || !self.is_assertion_retracted(e.graph, e.key))
            })
            .copied()
            .collect();
        if q.direction == ScanDirection::Desc {
            out.reverse();
        }
        out
    }

    fn query_willow_3d(&self, q: &Willow3dQuery) -> Vec<WillowEntry> {
        self.willow_3d
            .values()
            .filter(|e| {
                e.namespace_id == q.namespace_id
                    && q.subspace_id.is_none_or(|s| e.subspace_id == s)
                    && if q.exact_path {
                        e.path == q.path_prefix
                    } else {
                        e.path.starts_with(&q.path_prefix)
                    }
                    && q.time_start.is_none_or(|s| e.timestamp >= s)
                    && q.time_end.is_none_or(|end| e.timestamp < end)
                    && (q.include_retracted || !self.is_record_retracted(e.namespace_id, e.record))
            })
            .cloned()
            .collect()
    }

    fn query_retractions(&self, q: &RetractionQuery) -> Vec<RetractionEntry> {
        self.retractions
            .values()
            .filter(|r| {
                r.graph == q.graph
                    && match q.filter {
                        RetractionFilter::All => true,
                        RetractionFilter::Record(rec_id) => r.target_record == rec_id,
                        RetractionFilter::WholeRecord(rec_id) => {
                            r.target_record == rec_id && r.target_index.is_none()
                        }
                        RetractionFilter::Assertion(k) => {
                            r.target_record == k.record && r.target_index == Some(k.index)
                        }
                    }
            })
            .copied()
            .collect()
    }
}

fn drain_primary(
    idx: &GraphIndex,
    pattern: &Pattern,
    options: ScanOptions,
    limit: usize,
) -> Vec<IndexedTriple> {
    let mut all = Vec::new();
    let mut cursor: Option<Continuation> = None;
    loop {
        let page = idx
            .scan_with_options(pattern, cursor.as_ref(), limit, options)
            .unwrap();
        assert!(page.rows.len() <= limit);
        if !page.complete() {
            assert_eq!(page.rows.len(), limit);
        } else if cursor.is_some() {
            assert!(!page.rows.is_empty(), "phantom empty trailing page");
        }
        all.extend(page.rows);
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    all
}

fn drain_type_time(idx: &GraphIndex, q: &TypeTimeQuery, limit: usize) -> Vec<TypeTimeEntry> {
    let mut all = Vec::new();
    let mut cursor: Option<Continuation> = None;
    loop {
        let page = idx.scan_type_time(q, cursor.as_ref(), limit).unwrap();
        assert!(page.rows.len() <= limit);
        if !page.complete() {
            assert_eq!(page.rows.len(), limit);
        } else if cursor.is_some() {
            assert!(!page.rows.is_empty(), "phantom empty trailing page");
        }
        all.extend(page.rows);
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    all
}

fn drain_author_seq(idx: &GraphIndex, q: &AuthorSeqQuery, limit: usize) -> Vec<AuthorSeqEntry> {
    let mut all = Vec::new();
    let mut cursor: Option<Continuation> = None;
    loop {
        let page = idx.scan_author_seq(q, cursor.as_ref(), limit).unwrap();
        assert!(page.rows.len() <= limit);
        if !page.complete() {
            assert_eq!(page.rows.len(), limit);
        } else if cursor.is_some() {
            assert!(!page.rows.is_empty(), "phantom empty trailing page");
        }
        all.extend(page.rows);
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    all
}

fn drain_willow_3d(idx: &GraphIndex, q: &Willow3dQuery, limit: usize) -> Vec<WillowEntry> {
    let mut all = Vec::new();
    let mut cursor: Option<Continuation> = None;
    loop {
        let page = idx.scan_willow_3d(q, cursor.as_ref(), limit).unwrap();
        assert!(page.rows.len() <= limit);
        if !page.complete() {
            assert_eq!(page.rows.len(), limit);
        } else if cursor.is_some() {
            assert!(!page.rows.is_empty(), "phantom empty trailing page");
        }
        all.extend(page.rows);
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    all
}

fn drain_retractions(idx: &GraphIndex, q: &RetractionQuery, limit: usize) -> Vec<RetractionEntry> {
    let mut all = Vec::new();
    let mut cursor: Option<Continuation> = None;
    loop {
        let page = idx.scan_retractions(q, cursor.as_ref(), limit).unwrap();
        assert!(page.rows.len() <= limit);
        if !page.complete() {
            assert_eq!(page.rows.len(), limit);
        } else if cursor.is_some() {
            assert!(!page.rows.is_empty(), "phantom empty trailing page");
        }
        all.extend(page.rows);
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    all
}

// ---------------------------------------------------------------------------
// 1. Property test: shuffled incremental append_batch + retract == rebuild_all
//    and 100% parity with independent MemoryOracle across all 8 tables.
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    const fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

fn generate_batch(seed: u64) -> IndexBatch {
    let mut rng = Rng(seed);
    let type_tags: [&[u8]; 6] = [
        b"post",
        b"post2",
        b"post\0",
        b"",
        b"\0",
        &[0xFF, 0xFF, 0x00, 0xFF],
    ];
    let subject_ids: [&[u8]; 5] = [b"s0", b"s\0", b"", b"s1", &[0xFF, 0x00]];
    let paths: [&[u8]; 7] = [
        b"/chat",
        b"/chat2",
        b"/chat/",
        b"/chat/a",
        b"/chat/\0",
        b"",
        &[0xFF, 0x00, 0xFF],
    ];

    let mut batch = IndexBatch::default();

    // Generate deterministic key-unique values for value-carrying tables so duplicates
    // carry identical values (testing idempotency cleanly alongside conflict tests below).
    let mut tt_vals: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
    let mut w_vals: BTreeMap<Vec<u8>, ([u8; 32], u64, [u8; 32])> = BTreeMap::new();

    let count = 12 + rng.below(18);
    for item_idx in 0..count {
        let graph = GRAPHS[rng.below(GRAPHS.len())];
        let record = rec(1 + u8::try_from(rng.below(10)).unwrap());
        let triple_idx = u32::try_from(rng.below(4)).unwrap();
        let key = AssertionKey {
            record,
            index: triple_idx,
        };
        let ts = EDGE_U64S[rng.below(EDGE_U64S.len())];
        let subject = subject_ids[rng.below(subject_ids.len())].to_vec();
        let predicate = type_tags[rng.below(type_tags.len())].to_vec();
        let object = paths[rng.below(paths.len())].to_vec();

        batch.triples.push(IndexedTriple {
            key,
            graph,
            subject: subject.clone(),
            predicate: predicate.clone(),
            object: object.clone(),
        });

        let mut tt = TypeTimeEntry {
            graph,
            type_tag: predicate,
            created_or_seq: ts,
            subject_id: subject,
            key,
            summary_bytes: if item_idx % 4 == 0 {
                Vec::new()
            } else {
                format!("sum-{item_idx}").into_bytes()
            },
        };
        let tk = type_time_key(&tt);
        let canonical_summary = tt_vals
            .entry(tk)
            .or_insert_with(|| tt.summary_bytes.clone());
        tt.summary_bytes.clone_from(canonical_summary);
        batch.type_time.push(tt);

        batch.author_seq.push(AuthorSeqEntry {
            graph,
            author_pk: AUTHORS[rng.below(AUTHORS.len())],
            seq: ts,
            key,
        });

        let mut willow = WillowEntry {
            namespace_id: graph,
            subspace_id: AUTHORS[rng.below(AUTHORS.len())],
            path: object,
            timestamp: ts,
            record,
            payload_digest: rec(50 + u8::try_from(item_idx % 20).unwrap()),
            payload_len: ts,
            auth_ref: rec(100 + u8::try_from(item_idx % 20).unwrap()),
        };
        let wk = willow_3d_key(&willow);
        let (pd, pl, ar) = *w_vals.entry(wk).or_insert((
            willow.payload_digest,
            willow.payload_len,
            willow.auth_ref,
        ));
        willow.payload_digest = pd;
        willow.payload_len = pl;
        willow.auth_ref = ar;
        batch.willow_3d.push(willow);
    }

    // Add duplicate rows to stress idempotency
    if let Some(first) = batch.triples.first().cloned() {
        batch.triples.push(first);
    }
    if let Some(first) = batch.type_time.first().cloned() {
        batch.type_time.push(first);
    }
    if let Some(first) = batch.author_seq.first().copied() {
        batch.author_seq.push(first);
    }
    if let Some(first) = batch.willow_3d.first().cloned() {
        batch.willow_3d.push(first);
    }

    // Add retractions: per-assertion, whole-record, orphan (non-existent target), and multiple retractors
    let retr_count = 4 + rng.below(8);
    for j in 0..retr_count {
        let g = GRAPHS[rng.below(GRAPHS.len())];
        let target_r = rec(1 + u8::try_from(rng.below(12)).unwrap());
        let retractor = rec(200 + u8::try_from(j).unwrap());
        let entry = if j % 3 == 0 {
            RetractionEntry::whole_record(g, target_r, retractor)
        } else {
            RetractionEntry::assertion(
                g,
                AssertionKey {
                    record: target_r,
                    index: u32::try_from(rng.below(4)).unwrap(),
                },
                retractor,
            )
        };
        batch.retractions.push(entry);
        // Add a second distinct retraction record for the same target
        if j == 0 {
            let mut second = entry;
            second.retraction_record = rec(250);
            batch.retractions.push(second);
        }
    }

    batch
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn incremental_append_and_retract_matches_rebuild_and_oracle(seed in any::<u64>()) {
        let batch = generate_batch(seed);
        let mut oracle = MemoryOracle::default();
        oracle.apply(&batch);

        let dir = tempfile::tempdir().unwrap();
        let rebuilt = GraphIndex::open(dir.path().join("rebuilt.redb")).unwrap();
        let rebuilt_state = rebuilt.rebuild_all(batch.clone()).unwrap();
        prop_assert_eq!(rebuilt.verify_all().unwrap(), rebuilt_state);

        // Incremental index: apply retractions FIRST (out-of-order!) and shuffled chunks.
        let inc = GraphIndex::open(dir.path().join("inc.redb")).unwrap();
        inc.rebuild_all(IndexBatch::default()).unwrap();

        let mut rng = Rng(seed ^ 0xDEAD_BEEF);
        let mut retr = batch.retractions.clone();
        rng.shuffle(&mut retr);
        let split = retr.len() / 2;
        inc.retract_batch(retr[..split].iter().copied()).unwrap();

        let mut triples = batch.triples.clone();
        let mut type_time = batch.type_time.clone();
        let mut author_seq = batch.author_seq.clone();
        let mut willow_3d = batch.willow_3d.clone();
        rng.shuffle(&mut triples);
        rng.shuffle(&mut type_time);
        rng.shuffle(&mut author_seq);
        rng.shuffle(&mut willow_3d);

        // Interleave single-table writers, append_batch, and remaining retractions.
        let t_mid = triples.len() / 2;
        let tt_mid = type_time.len() / 2;
        let a_mid = author_seq.len() / 2;
        let w_mid = willow_3d.len() / 2;

        inc.append_batch(IndexBatch {
            triples: triples[..t_mid].to_vec(),
            type_time: type_time[..tt_mid].to_vec(),
            author_seq: author_seq[..a_mid].to_vec(),
            willow_3d: willow_3d[..w_mid].to_vec(),
            retractions: Vec::new(),
        }).unwrap();
        for r in &retr[split..] {
            inc.retract(*r).unwrap();
        }
        inc.append(triples[t_mid..].iter().cloned()).unwrap();
        inc.append_type_time(type_time[tt_mid..].iter().cloned()).unwrap();
        inc.append_author_seq(author_seq[a_mid..].iter().copied()).unwrap();
        inc.append_willow_3d(willow_3d[w_mid..].iter().cloned()).unwrap();

        let inc_state = inc.verify_all().unwrap();
        prop_assert_eq!(inc_state, rebuilt_state);
        prop_assert_eq!(inc.verify().unwrap(), rebuilt_state.triples);

        // Verify all scans across both indexes match MemoryOracle across page sizes [1, 3, ROW_CEILING].
        for &g in &GRAPHS {
            for include_retracted in [false, true] {
                let pat = Pattern { graph: g, subject: None, predicate: None, object: None };
                let expected = oracle.query_primary(&pat, include_retracted);
                for limit in [1, 3, ROW_CEILING] {
                    let opts = ScanOptions { include_retracted };
                    prop_assert_eq!(drain_primary(&inc, &pat, opts, limit), expected.clone());
                    prop_assert_eq!(drain_primary(&rebuilt, &pat, opts, limit), expected.clone());
                }
            }

            for tag in [b"post".as_slice(), b"post2", b"post\0", b""] {
                for dir_mode in [ScanDirection::Asc, ScanDirection::Desc] {
                    for include_retracted in [false, true] {
                        for (lo, hi) in [
                            (None, None),
                            (Some(1), Some(256)),
                            (Some(1), Some(u64::MAX)),
                            (Some(i64::MAX as u64), None),
                        ] {
                            let q = TypeTimeQuery {
                                graph: g,
                                type_tag: tag.to_vec(),
                                time_start: lo,
                                time_end: hi,
                                direction: dir_mode,
                                include_retracted,
                            };
                            let expected = oracle.query_type_time(&q);
                            for limit in [1, 2, ROW_CEILING] {
                                prop_assert_eq!(drain_type_time(&inc, &q, limit), expected.clone());
                                prop_assert_eq!(drain_type_time(&rebuilt, &q, limit), expected.clone());
                            }
                        }
                    }
                }
            }

            for &author in &AUTHORS {
                for dir_mode in [ScanDirection::Asc, ScanDirection::Desc] {
                    for include_retracted in [false, true] {
                        for (lo, hi) in [(Some(1), Some(256)), (Some(1), Some(u64::MAX))] {
                            let q = AuthorSeqQuery {
                                graph: g,
                                author_pk: author,
                                seq_start: lo,
                                seq_end: hi,
                                direction: dir_mode,
                                include_retracted,
                            };
                            let expected = oracle.query_author_seq(&q);
                            for limit in [1, 2, ROW_CEILING] {
                                prop_assert_eq!(drain_author_seq(&inc, &q, limit), expected.clone());
                                prop_assert_eq!(drain_author_seq(&rebuilt, &q, limit), expected.clone());
                            }
                        }
                    }
                }
            }

            for sub in [None, Some(AUTHORS[0])] {
                for (prefix, exact) in [(b"/chat".as_slice(), false), (b"/chat".as_slice(), true), (b"".as_slice(), false)] {
                    for include_retracted in [false, true] {
                        for (lo, hi) in [
                            (None, None),
                            (Some(1), Some(256)),
                            (Some(255), Some(u64::MAX)),
                            (Some(i64::MAX as u64 + 1), None),
                        ] {
                            let q = Willow3dQuery {
                                namespace_id: g,
                                subspace_id: sub,
                                path_prefix: prefix.to_vec(),
                                exact_path: exact,
                                time_start: lo,
                                time_end: hi,
                                include_retracted,
                            };
                            let expected = oracle.query_willow_3d(&q);
                            for limit in [1, 2, ROW_CEILING] {
                                prop_assert_eq!(drain_willow_3d(&inc, &q, limit), expected.clone());
                                prop_assert_eq!(drain_willow_3d(&rebuilt, &q, limit), expected.clone());
                            }
                        }
                    }
                }
            }

            for filter in [
                RetractionFilter::All,
                RetractionFilter::Record(rec(1)),
                RetractionFilter::WholeRecord(rec(1)),
                RetractionFilter::Assertion(AssertionKey { record: rec(1), index: 0 }),
            ] {
                let q = RetractionQuery { graph: g, filter };
                let expected = oracle.query_retractions(&q);
                for limit in [1, 2, ROW_CEILING] {
                    prop_assert_eq!(drain_retractions(&inc, &q, limit), expected.clone());
                    prop_assert_eq!(drain_retractions(&rebuilt, &q, limit), expected.clone());
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Codec round-trips, u64 ordering, prefix isolation, range edges, lookahead
// ---------------------------------------------------------------------------

#[test]
fn codecs_round_trip_and_preserve_full_u64_order() {
    let g = GRAPHS[0];
    let mut tt_keys = Vec::new();
    let mut as_keys = Vec::new();
    let mut w_keys = Vec::new();

    for (i, &v) in EDGE_U64S.iter().enumerate() {
        let key = AssertionKey {
            record: rec(u8::try_from(i + 1).unwrap()),
            index: u32::try_from(i).unwrap(),
        };
        let tt = TypeTimeEntry {
            graph: g,
            type_tag: b"t\0tag".to_vec(),
            created_or_seq: v,
            subject_id: b"s\0id".to_vec(),
            key,
            summary_bytes: vec![0, 1, 255],
        };
        let k = type_time_key(&tt);
        assert_eq!(decode_type_time(&k, &tt.summary_bytes).unwrap(), tt);
        tt_keys.push(k);

        let ase = AuthorSeqEntry {
            graph: g,
            author_pk: AUTHORS[0],
            seq: v,
            key,
        };
        let ak = author_seq_key(&ase);
        assert_eq!(decode_author_seq(&ak).unwrap(), ase);
        as_keys.push(ak);

        let w = WillowEntry {
            namespace_id: g,
            subspace_id: AUTHORS[0],
            path: b"/a\0/b".to_vec(),
            timestamp: v,
            record: key.record,
            payload_digest: rec(80),
            payload_len: v,
            auth_ref: rec(90),
        };
        let wk = willow_3d_key(&w);
        let wv = willow_3d_value(&w);
        assert_eq!(wv.len(), WILLOW_VALUE_BYTES);
        assert_eq!(decode_willow_3d(&wk, &wv).unwrap(), w);
        w_keys.push(wk);
    }

    for pair in tt_keys.windows(2) {
        assert!(pair[0] < pair[1], "type_time u64 key order violated");
    }
    for pair in as_keys.windows(2) {
        assert!(pair[0] < pair[1], "author_seq u64 key order violated");
    }
    for pair in w_keys.windows(2) {
        assert!(pair[0] < pair[1], "willow_3d u64 key order violated");
    }

    // Whole-record vs assertion retraction with u32::MAX (zero sentinel collision!)
    let whole = RetractionEntry::whole_record(g, rec(1), rec(99));
    let max_idx = RetractionEntry::assertion(
        g,
        AssertionKey {
            record: rec(1),
            index: u32::MAX,
        },
        rec(99),
    );
    let wk = retraction_key(&whole);
    let mk = retraction_key(&max_idx);
    assert_ne!(wk, mk);
    assert_eq!(decode_retraction(&wk).unwrap(), whole);
    assert_eq!(decode_retraction(&mk).unwrap(), max_idx);
}

#[test]
fn prefix_separation_range_bounds_and_zero_phantom_trailing_pages() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("edges.redb")).unwrap();
    let g = GRAPHS[0];

    let mut batch = IndexBatch::default();
    // TypeTime prefix isolation: b"post" vs b"post2" vs b"post\0" vs b""
    for (i, tag) in [
        b"post".as_slice(),
        b"post2",
        b"post\0",
        b"",
        b"\0",
        &[0xFF; 4],
    ]
    .iter()
    .enumerate()
    {
        for (j, &ts) in EDGE_U64S.iter().enumerate() {
            batch.type_time.push(TypeTimeEntry {
                graph: g,
                type_tag: tag.to_vec(),
                created_or_seq: ts,
                subject_id: format!("sub-{i}-{j}").into_bytes(),
                key: AssertionKey {
                    record: rec(u8::try_from(i * 10 + j + 1).unwrap()),
                    index: 0,
                },
                summary_bytes: vec![u8::try_from(j).unwrap()],
            });
        }
    }
    // Willow paths: /chat, /chat2, /chat/, /chat/\0
    for (i, path) in [b"/chat".as_slice(), b"/chat2", b"/chat/", b"/chat/\0"]
        .iter()
        .enumerate()
    {
        batch.willow_3d.push(WillowEntry {
            namespace_id: g,
            subspace_id: AUTHORS[0],
            path: path.to_vec(),
            timestamp: 100 + i as u64,
            record: rec(100 + u8::try_from(i).unwrap()),
            payload_digest: [0x55; 32],
            payload_len: 42,
            auth_ref: [0x66; 32],
        });
    }
    idx.rebuild_all(batch).unwrap();

    // Exact type_tag separation: querying b"post" must ONLY return b"post"
    let q_post = TypeTimeQuery {
        graph: g,
        type_tag: b"post".to_vec(),
        time_start: None,
        time_end: None,
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    let post_rows = drain_type_time(&idx, &q_post, 3);
    assert_eq!(post_rows.len(), EDGE_U64S.len());
    assert!(post_rows.iter().all(|r| r.type_tag == b"post"));
    let got_ts: Vec<u64> = post_rows.iter().map(|r| r.created_or_seq).collect();
    assert_eq!(got_ts, EDGE_U64S.to_vec());

    // Desc order returns exact reverse
    let mut q_desc = q_post.clone();
    q_desc.direction = ScanDirection::Desc;
    let desc_ts: Vec<u64> = drain_type_time(&idx, &q_desc, 2)
        .iter()
        .map(|r| r.created_or_seq)
        .collect();
    let mut expected_desc = EDGE_U64S.to_vec();
    expected_desc.reverse();
    assert_eq!(desc_ts, expected_desc);

    // [u64::MAX, None) returns only u64::MAX
    let q_max = TypeTimeQuery {
        time_start: Some(u64::MAX),
        time_end: None,
        ..q_post.clone()
    };
    let max_rows = drain_type_time(&idx, &q_max, 5);
    assert_eq!(max_rows.len(), 1);
    assert_eq!(max_rows[0].created_or_seq, u64::MAX);

    // [0, u64::MAX) excludes u64::MAX
    let q_excl_max = TypeTimeQuery {
        time_start: Some(0),
        time_end: Some(u64::MAX),
        ..q_post.clone()
    };
    assert_eq!(
        drain_type_time(&idx, &q_excl_max, 5).len(),
        EDGE_U64S.len() - 1
    );

    // Inverted range [10, 5) -> InvalidRange on all 3 ranged scans
    let inv_tt = TypeTimeQuery {
        time_start: Some(10),
        time_end: Some(5),
        ..q_post.clone()
    };
    assert_eq!(
        idx.scan_type_time(&inv_tt, None, 5),
        Err(IndexError::InvalidRange)
    );
    assert_eq!(IndexError::InvalidRange.class(), "invalid_range");

    let inv_as = AuthorSeqQuery {
        graph: g,
        author_pk: AUTHORS[0],
        seq_start: Some(10),
        seq_end: Some(5),
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    assert_eq!(
        idx.scan_author_seq(&inv_as, None, 5),
        Err(IndexError::InvalidRange)
    );

    let inv_w = Willow3dQuery {
        namespace_id: g,
        subspace_id: Some(AUTHORS[0]),
        path_prefix: b"/chat".to_vec(),
        exact_path: false,
        time_start: Some(10),
        time_end: Some(5),
        include_retracted: false,
    };
    assert_eq!(
        idx.scan_willow_3d(&inv_w, None, 5),
        Err(IndexError::InvalidRange)
    );

    // Empty half-open [10, 10) -> empty page with None cursor, CursorMismatch with Some cursor
    let page1 = idx.scan_type_time(&q_post, None, 1).unwrap();
    let some_cursor = page1.next.unwrap();
    let empty_tt = TypeTimeQuery {
        time_start: Some(10),
        time_end: Some(10),
        ..q_post.clone()
    };
    let empty_page = idx.scan_type_time(&empty_tt, None, 5).unwrap();
    assert!(empty_page.rows.is_empty() && empty_page.complete());
    assert_eq!(
        idx.scan_type_time(&empty_tt, Some(&some_cursor), 5),
        Err(IndexError::CursorMismatch)
    );

    // Limit 0 and ROW_CEILING + 1 rejected across all 5 scans
    for bad_limit in [0, ROW_CEILING + 1] {
        assert_eq!(
            idx.scan_type_time(&q_post, None, bad_limit),
            Err(IndexError::LimitOutOfRange(bad_limit))
        );
        assert_eq!(
            idx.scan_author_seq(
                &AuthorSeqQuery {
                    seq_start: None,
                    seq_end: None,
                    ..inv_as
                },
                None,
                bad_limit
            ),
            Err(IndexError::LimitOutOfRange(bad_limit))
        );
        assert_eq!(
            idx.scan_willow_3d(
                &Willow3dQuery {
                    time_start: None,
                    time_end: None,
                    ..inv_w.clone()
                },
                None,
                bad_limit
            ),
            Err(IndexError::LimitOutOfRange(bad_limit))
        );
        assert_eq!(
            idx.scan_retractions(
                &RetractionQuery {
                    graph: g,
                    filter: RetractionFilter::All,
                },
                None,
                bad_limit
            ),
            Err(IndexError::LimitOutOfRange(bad_limit))
        );
    }

    // Willow exact_path vs prefix separation (/chat vs /chat2 vs /chat/ vs /chat/\0)
    let w_exact = Willow3dQuery {
        namespace_id: g,
        subspace_id: Some(AUTHORS[0]),
        path_prefix: b"/chat".to_vec(),
        exact_path: true,
        time_start: None,
        time_end: None,
        include_retracted: false,
    };
    let exact_paths: Vec<Vec<u8>> = drain_willow_3d(&idx, &w_exact, 5)
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(exact_paths, vec![b"/chat".to_vec()]);

    let w_slash = Willow3dQuery {
        path_prefix: b"/chat/".to_vec(),
        exact_path: false,
        ..w_exact
    };
    let slash_paths: Vec<Vec<u8>> = drain_willow_3d(&idx, &w_slash, 5)
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(slash_paths, vec![b"/chat/".to_vec(), b"/chat/\0".to_vec()]);

    // Lookahead-after-filter: retract last 5 of 8 rows in b"post"; scanning with limit = 3
    // MUST return 3 rows AND next == None (zero phantom empty trailing page!).
    for row in &post_rows[3..] {
        idx.retract(RetractionEntry::assertion(g, row.key, rec(250)))
            .unwrap();
    }
    let exact_page = idx.scan_type_time(&q_post, None, 3).unwrap();
    assert_eq!(exact_page.rows.len(), 3);
    assert!(
        exact_page.complete(),
        "trailing retracted rows must not emit an empty trailing page"
    );

    // Cursor pointing to a row retracted BETWEEN page 1 and page 2 still resumes cleanly
    let p1 = idx.scan_type_time(&q_post, None, 1).unwrap();
    assert_eq!(p1.rows.len(), 1);
    let c1 = p1.next.unwrap();
    idx.retract(RetractionEntry::assertion(g, p1.rows[0].key, rec(251)))
        .unwrap();
    let p2 = idx.scan_type_time(&q_post, Some(&c1), 10).unwrap();
    assert_eq!(p2.rows.len(), 2);
    assert_eq!(p2.rows[0].key, post_rows[1].key);
    assert_eq!(p2.rows[1].key, post_rows[2].key);
    assert!(p2.complete());
}

fn encode_opt_u64_for_fp(enc: &mut TupleEncoder, val: Option<u64>) {
    match val {
        Some(v) => {
            enc.bytes(&v.to_be_bytes());
        }
        None => {
            enc.null();
        }
    }
}

fn forge_type_time_cursor(query: &TypeTimeQuery, last_key: &[u8]) -> Continuation {
    let dir_tag = match query.direction {
        ScanDirection::Asc => 0_i64,
        ScanDirection::Desc => 1_i64,
    };
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph).bytes(&query.type_tag);
    encode_opt_u64_for_fp(&mut enc, query.time_start);
    encode_opt_u64_for_fp(&mut enc, query.time_end);
    enc.int(dir_tag).bool(query.include_retracted);
    let fp = blake3::derive_key("id graph index type_time query v2", &enc.build());
    Continuation::from_bytes(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap())
            .int(32)
            .bytes(&fp)
            .bytes(last_key)
            .build(),
    )
}

fn forge_author_seq_cursor(query: &AuthorSeqQuery, last_key: &[u8]) -> Continuation {
    let dir_tag = match query.direction {
        ScanDirection::Asc => 0_i64,
        ScanDirection::Desc => 1_i64,
    };
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph).bytes(&query.author_pk);
    encode_opt_u64_for_fp(&mut enc, query.seq_start);
    encode_opt_u64_for_fp(&mut enc, query.seq_end);
    enc.int(dir_tag).bool(query.include_retracted);
    let fp = blake3::derive_key("id graph index author_seq query v2", &enc.build());
    Continuation::from_bytes(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap())
            .int(33)
            .bytes(&fp)
            .bytes(last_key)
            .build(),
    )
}

fn forge_willow_3d_cursor(query: &Willow3dQuery, last_key: &[u8]) -> Continuation {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.namespace_id);
    match query.subspace_id {
        Some(sub) => {
            enc.bytes(&sub);
        }
        None => {
            enc.null();
        }
    }
    enc.bytes(&query.path_prefix).bool(query.exact_path);
    encode_opt_u64_for_fp(&mut enc, query.time_start);
    encode_opt_u64_for_fp(&mut enc, query.time_end);
    enc.bool(query.include_retracted);
    let fp = blake3::derive_key("id graph index willow_3d query v2", &enc.build());
    Continuation::from_bytes(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap())
            .int(34)
            .bytes(&fp)
            .bytes(last_key)
            .build(),
    )
}

struct WillowBoundCase {
    label: &'static str,
    subspace_id: Option<[u8; 32]>,
    path_prefix: &'static [u8],
    exact_path: bool,
    expected: &'static [([u8; 32], &'static [u8], u64)],
}

#[test]
fn finite_interior_half_open_and_empty_range_exclusion_across_all_ranged_scans() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("interior_bounds.redb")).unwrap();
    let g = GRAPHS[0];

    let mut batch = IndexBatch::default();
    let mut tt_by_ts: BTreeMap<u64, TypeTimeEntry> = BTreeMap::new();
    let mut as_by_seq: BTreeMap<u64, AuthorSeqEntry> = BTreeMap::new();
    let mut w_exact_by_ts: BTreeMap<u64, WillowEntry> = BTreeMap::new();
    let mut w_prefix_by_ts: BTreeMap<u64, WillowEntry> = BTreeMap::new();

    for (j, &ts) in EDGE_U64S.iter().enumerate() {
        let key = AssertionKey {
            record: rec(u8::try_from(j + 1).unwrap()),
            index: 0,
        };
        let tt = TypeTimeEntry {
            graph: g,
            type_tag: b"post".to_vec(),
            created_or_seq: ts,
            subject_id: format!("sub-{j}").into_bytes(),
            key,
            summary_bytes: vec![u8::try_from(j).unwrap()],
        };
        tt_by_ts.insert(ts, tt.clone());
        batch.type_time.push(tt);

        let ase = AuthorSeqEntry {
            graph: g,
            author_pk: AUTHORS[0],
            seq: ts,
            key,
        };
        as_by_seq.insert(ts, ase);
        batch.author_seq.push(ase);

        for (s_i, &sub) in AUTHORS[..2].iter().enumerate() {
            for (p_i, path) in [b"/chat".as_slice(), b"/chat/sub", b"/chat2", b"/other"]
                .iter()
                .enumerate()
            {
                let we = WillowEntry {
                    namespace_id: g,
                    subspace_id: sub,
                    path: path.to_vec(),
                    timestamp: ts,
                    record: rec(u8::try_from(s_i * 40 + p_i * 10 + j + 1).unwrap()),
                    payload_digest: [0x33; 32],
                    payload_len: ts,
                    auth_ref: [0x44; 32],
                };
                if s_i == 0 && p_i == 0 {
                    w_exact_by_ts.insert(ts, we.clone());
                }
                if s_i == 0 && p_i == 1 {
                    w_prefix_by_ts.insert(ts, we.clone());
                }
                batch.willow_3d.push(we);
            }
        }
    }
    idx.rebuild_all(batch).unwrap();

    // 1. Finite interior half-open [Some(0), Some(255)) where row at 255 EXISTS:
    //    255 MUST be strictly excluded across type_time (Asc & Desc), author_seq (Asc & Desc),
    //    and willow_3d (exact_path true & false, subspace_id Some & None).
    for (dir_mode, expected_ts) in [
        (ScanDirection::Asc, vec![0_u64, 1]),
        (ScanDirection::Desc, vec![1_u64, 0]),
    ] {
        let q_tt = TypeTimeQuery {
            graph: g,
            type_tag: b"post".to_vec(),
            time_start: Some(0),
            time_end: Some(255),
            direction: dir_mode,
            include_retracted: false,
        };
        for limit in [1, 10] {
            let got: Vec<u64> = drain_type_time(&idx, &q_tt, limit)
                .into_iter()
                .map(|r| r.created_or_seq)
                .collect();
            assert_eq!(
                got, expected_ts,
                "scan_type_time [0, 255) {dir_mode:?} limit={limit} must exclude existing ts=255"
            );
        }

        let q_as = AuthorSeqQuery {
            graph: g,
            author_pk: AUTHORS[0],
            seq_start: Some(0),
            seq_end: Some(255),
            direction: dir_mode,
            include_retracted: false,
        };
        for limit in [1, 10] {
            let got: Vec<u64> = drain_author_seq(&idx, &q_as, limit)
                .into_iter()
                .map(|r| r.seq)
                .collect();
            assert_eq!(
                got, expected_ts,
                "scan_author_seq [0, 255) {dir_mode:?} limit={limit} must exclude existing seq=255"
            );
        }
    }

    // Sanity check that our forged-cursor helpers match production fingerprints exactly:
    // resuming [0, 255) Asc from the existing ts/seq=0 row MUST succeed and return ONLY [1].
    let q_tt_0_255 = TypeTimeQuery {
        graph: g,
        type_tag: b"post".to_vec(),
        time_start: Some(0),
        time_end: Some(255),
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    let tt_cur_0 = forge_type_time_cursor(&q_tt_0_255, &type_time_key(&tt_by_ts[&0]));
    let tt_after_0 = idx
        .scan_type_time(&q_tt_0_255, Some(&tt_cur_0), 10)
        .unwrap();
    assert_eq!(
        tt_after_0
            .rows
            .iter()
            .map(|r| r.created_or_seq)
            .collect::<Vec<_>>(),
        vec![1]
    );
    assert!(tt_after_0.complete());

    let q_as_0_255 = AuthorSeqQuery {
        graph: g,
        author_pk: AUTHORS[0],
        seq_start: Some(0),
        seq_end: Some(255),
        direction: ScanDirection::Asc,
        include_retracted: false,
    };
    let as_cur_0 = forge_author_seq_cursor(&q_as_0_255, &author_seq_key(&as_by_seq[&0]));
    let as_after_0 = idx
        .scan_author_seq(&q_as_0_255, Some(&as_cur_0), 10)
        .unwrap();
    assert_eq!(
        as_after_0.rows.iter().map(|r| r.seq).collect::<Vec<_>>(),
        vec![1]
    );
    assert!(as_after_0.complete());

    let willow_cases = [
        WillowBoundCase {
            label: "some-subspace exact",
            subspace_id: Some(AUTHORS[0]),
            path_prefix: b"/chat",
            exact_path: true,
            expected: &[(AUTHORS[0], b"/chat", 0), (AUTHORS[0], b"/chat", 1)],
        },
        WillowBoundCase {
            label: "some-subspace prefix",
            subspace_id: Some(AUTHORS[0]),
            path_prefix: b"/chat/",
            exact_path: false,
            expected: &[(AUTHORS[0], b"/chat/sub", 0), (AUTHORS[0], b"/chat/sub", 1)],
        },
        WillowBoundCase {
            label: "wildcard-subspace exact",
            subspace_id: None,
            path_prefix: b"/chat",
            exact_path: true,
            expected: &[
                (AUTHORS[0], b"/chat", 0),
                (AUTHORS[0], b"/chat", 1),
                (AUTHORS[1], b"/chat", 0),
                (AUTHORS[1], b"/chat", 1),
            ],
        },
        WillowBoundCase {
            label: "wildcard-subspace prefix",
            subspace_id: None,
            path_prefix: b"/chat/",
            exact_path: false,
            expected: &[
                (AUTHORS[0], b"/chat/sub", 0),
                (AUTHORS[0], b"/chat/sub", 1),
                (AUTHORS[1], b"/chat/sub", 0),
                (AUTHORS[1], b"/chat/sub", 1),
            ],
        },
    ];
    for case in &willow_cases {
        let q_w = Willow3dQuery {
            namespace_id: g,
            subspace_id: case.subspace_id,
            path_prefix: case.path_prefix.to_vec(),
            exact_path: case.exact_path,
            time_start: Some(0),
            time_end: Some(255),
            include_retracted: false,
        };
        for limit in [1, 10] {
            let got: Vec<([u8; 32], Vec<u8>, u64)> = drain_willow_3d(&idx, &q_w, limit)
                .into_iter()
                .map(|r| (r.subspace_id, r.path, r.timestamp))
                .collect();
            let want: Vec<([u8; 32], Vec<u8>, u64)> = case
                .expected
                .iter()
                .map(|(s, p, ts)| (*s, p.to_vec(), *ts))
                .collect();
            assert_eq!(
                got, want,
                "scan_willow_3d ({}) [0, 255) limit={limit} must exclude existing ts=255",
                case.label
            );
        }
    }

    // Verify forged willow_3d cursor helper matches real fingerprint on [0, 255)
    let q_w_exact_0_255 = Willow3dQuery {
        namespace_id: g,
        subspace_id: Some(AUTHORS[0]),
        path_prefix: b"/chat".to_vec(),
        exact_path: true,
        time_start: Some(0),
        time_end: Some(255),
        include_retracted: false,
    };
    let w_cur_0 = forge_willow_3d_cursor(&q_w_exact_0_255, &willow_3d_key(&w_exact_by_ts[&0]));
    let w_after_0 = idx
        .scan_willow_3d(&q_w_exact_0_255, Some(&w_cur_0), 10)
        .unwrap();
    assert_eq!(
        w_after_0
            .rows
            .iter()
            .map(|r| r.timestamp)
            .collect::<Vec<_>>(),
        vec![1]
    );
    assert!(w_after_0.complete());

    // 2. Empty half-open range [Some(255), Some(255)) where row at ts/seq == 255 EXISTS:
    //    MUST return empty + complete() with None cursor AND fail closed with CursorMismatch
    //    when given a forged cursor carrying the EXACT matching query fingerprint!
    let tt_key_255 = type_time_key(&tt_by_ts[&255]);
    let as_key_255 = author_seq_key(&as_by_seq[&255]);
    for dir_mode in [ScanDirection::Asc, ScanDirection::Desc] {
        let q_tt_empty = TypeTimeQuery {
            graph: g,
            type_tag: b"post".to_vec(),
            time_start: Some(255),
            time_end: Some(255),
            direction: dir_mode,
            include_retracted: false,
        };
        let empty_tt_page = idx.scan_type_time(&q_tt_empty, None, 10).unwrap();
        assert!(empty_tt_page.rows.is_empty() && empty_tt_page.complete());
        assert_eq!(empty_tt_page.cost.scanned_rows, 0);
        let forged_tt = forge_type_time_cursor(&q_tt_empty, &tt_key_255);
        assert_eq!(
            idx.scan_type_time(&q_tt_empty, Some(&forged_tt), 10),
            Err(IndexError::CursorMismatch),
            "empty [255, 255) type_time {dir_mode:?} must reject matching-fingerprint forged cursor"
        );

        let q_as_empty = AuthorSeqQuery {
            graph: g,
            author_pk: AUTHORS[0],
            seq_start: Some(255),
            seq_end: Some(255),
            direction: dir_mode,
            include_retracted: false,
        };
        let empty_as_page = idx.scan_author_seq(&q_as_empty, None, 10).unwrap();
        assert!(empty_as_page.rows.is_empty() && empty_as_page.complete());
        assert_eq!(empty_as_page.cost.scanned_rows, 0);
        let forged_as = forge_author_seq_cursor(&q_as_empty, &as_key_255);
        assert_eq!(
            idx.scan_author_seq(&q_as_empty, Some(&forged_as), 10),
            Err(IndexError::CursorMismatch),
            "empty [255, 255) author_seq {dir_mode:?} must reject matching-fingerprint forged cursor"
        );
    }

    let w_exact_key_255 = willow_3d_key(&w_exact_by_ts[&255]);
    let w_prefix_key_255 = willow_3d_key(&w_prefix_by_ts[&255]);
    for (label, subspace_id, path_prefix, exact_path, key_255) in [
        (
            "some-subspace exact",
            Some(AUTHORS[0]),
            b"/chat".as_slice(),
            true,
            w_exact_key_255.as_slice(),
        ),
        (
            "some-subspace prefix",
            Some(AUTHORS[0]),
            b"/chat/".as_slice(),
            false,
            w_prefix_key_255.as_slice(),
        ),
        (
            "wildcard-subspace exact",
            None,
            b"/chat".as_slice(),
            true,
            w_exact_key_255.as_slice(),
        ),
        (
            "wildcard-subspace prefix",
            None,
            b"/chat/".as_slice(),
            false,
            w_prefix_key_255.as_slice(),
        ),
    ] {
        let q_w_empty = Willow3dQuery {
            namespace_id: g,
            subspace_id,
            path_prefix: path_prefix.to_vec(),
            exact_path,
            time_start: Some(255),
            time_end: Some(255),
            include_retracted: false,
        };
        let empty_w_page = idx.scan_willow_3d(&q_w_empty, None, 10).unwrap();
        assert!(empty_w_page.rows.is_empty() && empty_w_page.complete());
        assert_eq!(empty_w_page.cost.scanned_rows, 0);
        let forged_w = forge_willow_3d_cursor(&q_w_empty, key_255);
        assert_eq!(
            idx.scan_willow_3d(&q_w_empty, Some(&forged_w), 10),
            Err(IndexError::CursorMismatch),
            "empty [255, 255) willow_3d ({label}) must reject matching-fingerprint forged cursor"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. O(log N) Willow 3D zig-zag seek efficiency test
// ---------------------------------------------------------------------------

#[test]
fn willow_3d_zig_zag_seek_skips_out_of_range_timestamps_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("zigzag.redb")).unwrap();
    let ns = GRAPHS[0];

    let mut entries = Vec::new();
    // 3 subspaces, each with decoy paths before & after /target/, plus 100 early and 100 late timestamps on /target/a
    for (s_i, &sub) in AUTHORS.iter().enumerate() {
        for k in 0_u64..80 {
            entries.push(WillowEntry {
                namespace_id: ns,
                subspace_id: sub,
                path: format!("/aaa/decoy-{k:03}").into_bytes(),
                timestamp: 500 + k,
                record: rec(u8::try_from((k % 200) + 1).unwrap()),
                payload_digest: [1; 32],
                payload_len: k,
                auth_ref: [2; 32],
            });
            entries.push(WillowEntry {
                namespace_id: ns,
                subspace_id: sub,
                path: format!("/zzz/decoy-{k:03}").into_bytes(),
                timestamp: 500 + k,
                record: rec(u8::try_from((k % 200) + 1).unwrap()),
                payload_digest: [1; 32],
                payload_len: k,
                auth_ref: [2; 32],
            });
            entries.push(WillowEntry {
                namespace_id: ns,
                subspace_id: sub,
                path: b"/target/a".to_vec(),
                timestamp: k, // early: 0..80
                record: rec(u8::try_from(s_i * 10 + 1).unwrap()),
                payload_digest: [1; 32],
                payload_len: k,
                auth_ref: [2; 32],
            });
            entries.push(WillowEntry {
                namespace_id: ns,
                subspace_id: sub,
                path: b"/target/a".to_vec(),
                timestamp: 1000 + k, // late: 1000..1080
                record: rec(u8::try_from(s_i * 10 + 2).unwrap()),
                payload_digest: [1; 32],
                payload_len: k,
                auth_ref: [2; 32],
            });
        }
        // Only ONE matching row per subspace in [500, 600) under /target/
        entries.push(WillowEntry {
            namespace_id: ns,
            subspace_id: sub,
            path: b"/target/a".to_vec(),
            timestamp: 550,
            record: rec(240 + u8::try_from(s_i).unwrap()),
            payload_digest: [9; 32],
            payload_len: 99,
            auth_ref: [8; 32],
        });
    }
    let total = entries.len() as u64;
    assert!(total > 900);
    idx.rebuild_all(IndexBatch {
        willow_3d: entries,
        ..IndexBatch::default()
    })
    .unwrap();

    // Wildcard subspace + path prefix + narrow time window: zig-zag seek MUST scan << total rows!
    let q = Willow3dQuery {
        namespace_id: ns,
        subspace_id: None,
        path_prefix: b"/target/".to_vec(),
        exact_path: false,
        time_start: Some(500),
        time_end: Some(600),
        include_retracted: false,
    };
    let page = idx.scan_willow_3d(&q, None, 10).unwrap();
    assert_eq!(page.rows.len(), 3);
    assert!(page.complete());
    assert!(
        page.cost.scanned_rows <= 20,
        "zig-zag seek should scan O(subspaces + matches), scanned {} of {total}",
        page.cost.scanned_rows
    );
}

// ---------------------------------------------------------------------------
// 4. Cursor tamper / fail-closed security matrix
// ---------------------------------------------------------------------------

#[test]
fn cursor_tampering_and_cross_query_replay_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("cursor.redb")).unwrap();
    let g = GRAPHS[0];

    let mut batch = IndexBatch::default();
    for i in 1_u8..=5 {
        let k = AssertionKey {
            record: rec(i),
            index: 0,
        };
        batch.triples.push(IndexedTriple {
            key: k,
            graph: g,
            subject: vec![i],
            predicate: b"p".to_vec(),
            object: b"o".to_vec(),
        });
        batch.type_time.push(TypeTimeEntry {
            graph: g,
            type_tag: b"post".to_vec(),
            created_or_seq: u64::from(i) * 10,
            subject_id: vec![i],
            key: k,
            summary_bytes: vec![i],
        });
        batch.author_seq.push(AuthorSeqEntry {
            graph: g,
            author_pk: AUTHORS[0],
            seq: u64::from(i) * 10,
            key: k,
        });
        batch.willow_3d.push(WillowEntry {
            namespace_id: g,
            subspace_id: AUTHORS[0],
            path: format!("/p/{i}").into_bytes(),
            timestamp: u64::from(i) * 10,
            record: rec(i),
            payload_digest: [i; 32],
            payload_len: u64::from(i),
            auth_ref: [0; 32],
        });
        batch
            .retractions
            .push(RetractionEntry::assertion(g, k, rec(200 + i)));
    }
    idx.rebuild_all(batch).unwrap();

    let pat = Pattern {
        graph: g,
        subject: None,
        predicate: None,
        object: None,
    };
    let q_tt = TypeTimeQuery {
        graph: g,
        type_tag: b"post".to_vec(),
        time_start: Some(10),
        time_end: Some(50),
        direction: ScanDirection::Asc,
        include_retracted: true,
    };
    let q_as = AuthorSeqQuery {
        graph: g,
        author_pk: AUTHORS[0],
        seq_start: Some(10),
        seq_end: Some(50),
        direction: ScanDirection::Asc,
        include_retracted: true,
    };
    let q_w = Willow3dQuery {
        namespace_id: g,
        subspace_id: Some(AUTHORS[0]),
        path_prefix: b"/p/".to_vec(),
        exact_path: false,
        time_start: Some(10),
        time_end: Some(50),
        include_retracted: true,
    };
    let q_r = RetractionQuery {
        graph: g,
        filter: RetractionFilter::All,
    };

    let c_prim_raw = idx
        .scan_with_options(
            &pat,
            None,
            1,
            ScanOptions {
                include_retracted: true,
            },
        )
        .unwrap()
        .next
        .unwrap();
    let c_tt = idx.scan_type_time(&q_tt, None, 1).unwrap().next.unwrap();
    let c_as = idx.scan_author_seq(&q_as, None, 1).unwrap().next.unwrap();
    let c_w = idx.scan_willow_3d(&q_w, None, 1).unwrap().next.unwrap();
    let c_r = idx.scan_retractions(&q_r, None, 1).unwrap().next.unwrap();

    // Cross-table replays
    assert_eq!(
        idx.scan_type_time(&q_tt, Some(&c_as), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_author_seq(&q_as, Some(&c_tt), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_willow_3d(&q_w, Some(&c_tt), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_retractions(&q_r, Some(&c_w), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_with_options(
            &pat,
            Some(&c_tt),
            1,
            ScanOptions {
                include_retracted: true
            }
        ),
        Err(IndexError::CursorMismatch)
    );

    // Cross-include_retracted replays
    assert_eq!(
        idx.scan(&pat, Some(&c_prim_raw), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_type_time(
            &TypeTimeQuery {
                include_retracted: false,
                ..q_tt.clone()
            },
            Some(&c_tt),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_author_seq(
            &AuthorSeqQuery {
                include_retracted: false,
                ..q_as
            },
            Some(&c_as),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_willow_3d(
            &Willow3dQuery {
                include_retracted: false,
                ..q_w.clone()
            },
            Some(&c_w),
            1
        ),
        Err(IndexError::CursorMismatch)
    );

    // Cross-direction replays
    assert_eq!(
        idx.scan_type_time(
            &TypeTimeQuery {
                direction: ScanDirection::Desc,
                ..q_tt.clone()
            },
            Some(&c_tt),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_author_seq(
            &AuthorSeqQuery {
                direction: ScanDirection::Desc,
                ..q_as
            },
            Some(&c_as),
            1
        ),
        Err(IndexError::CursorMismatch)
    );

    // Cross-range / cross-exact_path / cross-subspace / cross-filter replays
    assert_eq!(
        idx.scan_type_time(
            &TypeTimeQuery {
                time_start: None,
                ..q_tt.clone()
            },
            Some(&c_tt),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_willow_3d(
            &Willow3dQuery {
                exact_path: true,
                ..q_w.clone()
            },
            Some(&c_w),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_willow_3d(
            &Willow3dQuery {
                subspace_id: None,
                ..q_w
            },
            Some(&c_w),
            1
        ),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_retractions(
            &RetractionQuery {
                graph: g,
                filter: RetractionFilter::Record(rec(1))
            },
            Some(&c_r),
            1
        ),
        Err(IndexError::CursorMismatch)
    );

    // Forged schema=1 cursor, garbage cursor, and forged out-of-range valid key with real fingerprint!
    let fields = decode_tuple(c_tt.as_bytes()).unwrap();
    let [
        TupleValue::Int(_schema),
        TupleValue::Int(tag),
        TupleValue::Bytes(fp),
        TupleValue::Bytes(last),
    ] = <[TupleValue; 4]>::try_from(fields).unwrap()
    else {
        panic!("unexpected cursor layout");
    };
    let v1_cursor = Continuation::from_bytes(
        TupleEncoder::new()
            .int(1)
            .int(tag)
            .bytes(&fp)
            .bytes(&last)
            .build(),
    );
    assert_eq!(
        idx.scan_type_time(&q_tt, Some(&v1_cursor), 1),
        Err(IndexError::CursorMismatch)
    );

    // Forge a key with valid prefix and valid query fingerprint, but timestamp 999 >= time_end(50)!
    let out_of_range_key = type_time_key(&TypeTimeEntry {
        graph: g,
        type_tag: b"post".to_vec(),
        created_or_seq: 999,
        subject_id: vec![1],
        key: AssertionKey {
            record: rec(1),
            index: 0,
        },
        summary_bytes: Vec::new(),
    });
    let forged_oor = Continuation::from_bytes(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap())
            .int(tag)
            .bytes(&fp)
            .bytes(&out_of_range_key)
            .build(),
    );
    assert_eq!(
        idx.scan_type_time(&q_tt, Some(&forged_oor), 1),
        Err(IndexError::CursorMismatch)
    );

    // Forge a key with valid prefix and valid query fingerprint, but undecodable suffix!
    let mut bad_key = TupleEncoder::new().bytes(&g).bytes(b"post").build();
    bad_key.extend_from_slice(&[0xFF, 0x00, 0x13]);
    let forged_garbage_key = Continuation::from_bytes(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap())
            .int(tag)
            .bytes(&fp)
            .bytes(&bad_key)
            .build(),
    );
    assert_eq!(
        idx.scan_type_time(&q_tt, Some(&forged_garbage_key), 1),
        Err(IndexError::CursorMismatch)
    );
    assert_eq!(
        idx.scan_type_time(&q_tt, Some(&Continuation::from_bytes(vec![])), 1),
        Err(IndexError::CursorMismatch)
    );
}

// ---------------------------------------------------------------------------
// 5. Conflict protection & byte-cap enforcement
// ---------------------------------------------------------------------------

#[test]
fn value_conflict_rolls_back_atomically_and_caps_reject_oversized_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("conflict.redb")).unwrap();
    let g = GRAPHS[0];

    let tt1 = TypeTimeEntry {
        graph: g,
        type_tag: b"note".to_vec(),
        created_or_seq: 10,
        subject_id: b"sub".to_vec(),
        key: AssertionKey {
            record: rec(1),
            index: 0,
        },
        summary_bytes: b"v1".to_vec(),
    };
    let w1 = WillowEntry {
        namespace_id: g,
        subspace_id: AUTHORS[0],
        path: b"/doc".to_vec(),
        timestamp: 10,
        record: rec(1),
        payload_digest: [1; 32],
        payload_len: 10,
        auth_ref: [2; 32],
    };
    let base_state = idx
        .rebuild_all(IndexBatch {
            type_time: vec![tt1.clone()],
            willow_3d: vec![w1.clone()],
            ..IndexBatch::default()
        })
        .unwrap();

    // Identical re-insert is an idempotent no-op
    assert_eq!(
        idx.append_type_time(vec![tt1.clone()]).unwrap(),
        base_state.type_time
    );
    assert_eq!(
        idx.append_willow_3d(vec![w1.clone()]).unwrap(),
        base_state.willow_3d
    );

    // Conflicting summary in append_batch (alongside a valid new author_seq row) MUST roll back ALL changes!
    let mut tt_conflict = tt1.clone();
    tt_conflict.summary_bytes = b"v2-different".to_vec();
    let err = idx
        .append_batch(IndexBatch {
            author_seq: vec![AuthorSeqEntry {
                graph: g,
                author_pk: AUTHORS[0],
                seq: 1,
                key: AssertionKey {
                    record: rec(9),
                    index: 0,
                },
            }],
            type_time: vec![tt_conflict.clone()],
            ..IndexBatch::default()
        })
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "type_time",
            ..
        }
    ));
    assert_eq!(err.class(), "index_conflict");
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Conflicting willow metadata also fails closed and rolls back
    let mut w_conflict = w1.clone();
    w_conflict.payload_len = 999;
    let err = idx.append_willow_3d(vec![w_conflict]).unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "willow_3d",
            ..
        }
    ));
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Conflict within the same rebuild_all batch fails closed
    let err = idx
        .rebuild_all(IndexBatch {
            type_time: vec![tt1, tt_conflict],
            ..IndexBatch::default()
        })
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "type_time",
            ..
        }
    ));
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Input caps: exact max succeeds, max + 1 fails with ValueTooLarge
    let exact_tt = TypeTimeEntry {
        graph: g,
        type_tag: vec![b't'; MAX_TYPE_TAG_BYTES],
        created_or_seq: 20,
        subject_id: vec![b's'; MAX_SUMMARY_BYTES],
        key: AssertionKey {
            record: rec(2),
            index: 0,
        },
        summary_bytes: vec![b'v'; MAX_SUMMARY_BYTES],
    };
    idx.append_type_time(vec![exact_tt.clone()]).unwrap();
    let exact_w = WillowEntry {
        path: vec![b'p'; MAX_WILLOW_PATH_BYTES],
        record: rec(2),
        ..w1
    };
    idx.append_willow_3d(vec![exact_w.clone()]).unwrap();
    idx.verify_all().unwrap();

    for (field, bad_tt) in [
        (
            "type_tag",
            TypeTimeEntry {
                type_tag: vec![b't'; MAX_TYPE_TAG_BYTES + 1],
                ..exact_tt.clone()
            },
        ),
        (
            "subject_id",
            TypeTimeEntry {
                subject_id: vec![b's'; MAX_SUMMARY_BYTES + 1],
                ..exact_tt.clone()
            },
        ),
        (
            "summary_bytes",
            TypeTimeEntry {
                summary_bytes: vec![b'v'; MAX_SUMMARY_BYTES + 1],
                ..exact_tt
            },
        ),
    ] {
        let err = idx.append_type_time(vec![bad_tt]).unwrap_err();
        assert!(matches!(err, IndexError::ValueTooLarge { field: f, .. } if f == field));
        assert_eq!(err.class(), "value_too_large");
    }

    let err = idx
        .append_willow_3d(vec![WillowEntry {
            path: vec![b'p'; MAX_WILLOW_PATH_BYTES + 1],
            ..exact_w
        }])
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::ValueTooLarge {
            field: "willow_path",
            ..
        }
    ));
}

// ---------------------------------------------------------------------------
// 6. Willow prefix pruning, cold reopen persistence, and concurrency (#12011)
// ---------------------------------------------------------------------------

#[test]
fn willow_prefix_pruning_and_cold_reopen_preserve_integrity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prune.redb");
    let idx = GraphIndex::open(&path).unwrap();

    // Unbuilt DB rejects prune_willow_prefix with Unavailable("meta")
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat", false, 100),
        Err(IndexError::Unavailable("meta"))
    );

    let mut entries = Vec::new();
    for (n_i, &ns) in GRAPHS.iter().enumerate() {
        for (s_i, &sub) in AUTHORS[..2].iter().enumerate() {
            for (p_i, p) in [b"/chat".as_slice(), b"/chat/1", b"/chat2"]
                .iter()
                .enumerate()
            {
                for &ts in &[10_u64, 50, 100] {
                    entries.push(WillowEntry {
                        namespace_id: ns,
                        subspace_id: sub,
                        path: p.to_vec(),
                        timestamp: ts,
                        record: rec(u8::try_from(n_i * 30 + s_i * 10 + p_i + 1).unwrap()),
                        payload_digest: [u8::try_from(ts).unwrap(); 32],
                        payload_len: ts,
                        auth_ref: [0xAB; 32],
                    });
                }
            }
        }
    }
    idx.rebuild_all(IndexBatch {
        willow_3d: entries,
        ..IndexBatch::default()
    })
    .unwrap();

    // before_timestamp == 0 prunes 0
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat", false, 0)
            .unwrap(),
        0
    );

    // Prune exact "/chat" in (GRAPHS[0], AUTHORS[0]) before 50 -> only ts=10 removed (ts=50 kept!)
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], Some(AUTHORS[0]), b"/chat", true, 50)
            .unwrap(),
        1
    );
    idx.verify_all().unwrap();

    // Prune prefix "/chat/" across ALL subspaces of GRAPHS[0] before 100 -> ts=10 and ts=50 for 2 subspaces = 4 rows
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat/", false, 100)
            .unwrap(),
        4
    );
    let state_before_close = idx.verify_all().unwrap();
    // "/chat2" and GRAPHS[1] completely untouched
    let chat2 = drain_willow_3d(
        &idx,
        &Willow3dQuery {
            namespace_id: GRAPHS[0],
            subspace_id: None,
            path_prefix: b"/chat2".to_vec(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        10,
    );
    assert_eq!(chat2.len(), 6);
    let ns1_all = drain_willow_3d(
        &idx,
        &Willow3dQuery {
            namespace_id: GRAPHS[1],
            subspace_id: None,
            path_prefix: Vec::new(),
            exact_path: false,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        100,
    );
    assert_eq!(ns1_all.len(), 18);

    // Cold reopen from disk
    drop(idx);
    let reopened = GraphIndex::open(&path).unwrap();
    assert_eq!(reopened.verify_all().unwrap(), state_before_close);
    let chat2_reopened = drain_willow_3d(
        &reopened,
        &Willow3dQuery {
            namespace_id: GRAPHS[0],
            subspace_id: None,
            path_prefix: b"/chat2".to_vec(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        10,
    );
    assert_eq!(chat2_reopened, chat2);
}

#[test]
fn concurrent_append_batch_and_retract_match_serial_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let batch = generate_batch(0xC0DE_12011);
    let serial = GraphIndex::open(dir.path().join("serial.redb")).unwrap();
    let expected = serial.rebuild_all(batch.clone()).unwrap();

    let concurrent = GraphIndex::open(dir.path().join("conc.redb")).unwrap();
    concurrent.rebuild_all(IndexBatch::default()).unwrap();

    let threads = 8;
    let gate = std::sync::Barrier::new(threads);
    std::thread::scope(|scope| {
        for tid in 0..threads {
            let sub_batch = IndexBatch {
                triples: batch
                    .triples
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                type_time: batch
                    .type_time
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                author_seq: batch
                    .author_seq
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .copied()
                    .collect(),
                willow_3d: batch
                    .willow_3d
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                retractions: batch
                    .retractions
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .copied()
                    .collect(),
            };
            let (idx, gate) = (&concurrent, &gate);
            scope.spawn(move || {
                gate.wait();
                idx.append_batch(sub_batch).unwrap();
            });
        }
    });

    assert_eq!(concurrent.verify_all().unwrap(), expected);
}

// ---------------------------------------------------------------------------
// 7. Full corruption, missing-table, value-bitflip, and schema-version traps
// ---------------------------------------------------------------------------

#[test]
fn corruption_and_missing_secondary_tables_and_meta_are_caught_and_recovered() {
    type Edit = Box<dyn Fn(&redb::WriteTransaction)>;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("traps.redb");
    let graph = GRAPHS[0];

    let tt_entry = TypeTimeEntry {
        graph,
        type_tag: b"post".to_vec(),
        created_or_seq: 42,
        subject_id: b"s1".to_vec(),
        key: AssertionKey {
            record: rec(1),
            index: 0,
        },
        summary_bytes: b"hello-cbor".to_vec(),
    };
    let author_entry = AuthorSeqEntry {
        graph,
        author_pk: AUTHORS[0],
        seq: 42,
        key: AssertionKey {
            record: rec(1),
            index: 0,
        },
    };
    let willow_entry = WillowEntry {
        namespace_id: graph,
        subspace_id: AUTHORS[0],
        path: b"/room/1".to_vec(),
        timestamp: 42,
        record: rec(1),
        payload_digest: [0xAA; 32],
        payload_len: 123,
        auth_ref: [0xBB; 32],
    };
    let retr_entry = RetractionEntry::assertion(
        graph,
        AssertionKey {
            record: rec(2),
            index: 0,
        },
        rec(99),
    );

    let base_batch = IndexBatch {
        triples: vec![IndexedTriple {
            key: AssertionKey {
                record: rec(1),
                index: 0,
            },
            graph,
            subject: b"s".to_vec(),
            predicate: b"p".to_vec(),
            object: b"o".to_vec(),
        }],
        type_time: vec![tt_entry.clone()],
        author_seq: vec![author_entry],
        willow_3d: vec![willow_entry.clone()],
        retractions: vec![retr_entry],
    };

    let restore = |db_path: &Path| -> FullIndexState {
        let index = GraphIndex::open(db_path).unwrap();
        let state = index.rebuild_all(base_batch.clone()).unwrap();
        drop(index);
        state
    };

    // 7a. Missing each of the 4 new tables and 8 new meta keys -> Unavailable
    let missing_cases: Vec<(&str, Edit, IndexError)> = vec![
        (
            "delete type_time",
            Box::new(|t| {
                t.delete_table(TYPE_TIME).unwrap();
            }),
            IndexError::Unavailable("type_time"),
        ),
        (
            "delete author_seq",
            Box::new(|t| {
                t.delete_table(AUTHOR_SEQ).unwrap();
            }),
            IndexError::Unavailable("author_seq"),
        ),
        (
            "delete willow_3d",
            Box::new(|t| {
                t.delete_table(WILLOW_3D).unwrap();
            }),
            IndexError::Unavailable("willow_3d"),
        ),
        (
            "delete retractions",
            Box::new(|t| {
                t.delete_table(RETRACTIONS).unwrap();
            }),
            IndexError::Unavailable("retractions"),
        ),
        (
            "delete type_time_count",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("type_time_count")
                    .unwrap();
            }),
            IndexError::Unavailable("type_time_count"),
        ),
        (
            "delete type_time_digest",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("type_time_digest")
                    .unwrap();
            }),
            IndexError::Unavailable("type_time_digest"),
        ),
        (
            "delete author_seq_count",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("author_seq_count")
                    .unwrap();
            }),
            IndexError::Unavailable("author_seq_count"),
        ),
        (
            "delete author_seq_digest",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("author_seq_digest")
                    .unwrap();
            }),
            IndexError::Unavailable("author_seq_digest"),
        ),
        (
            "delete willow_3d_count",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("willow_3d_count")
                    .unwrap();
            }),
            IndexError::Unavailable("willow_3d_count"),
        ),
        (
            "delete willow_3d_digest",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("willow_3d_digest")
                    .unwrap();
            }),
            IndexError::Unavailable("willow_3d_digest"),
        ),
        (
            "delete retractions_count",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("retractions_count")
                    .unwrap();
            }),
            IndexError::Unavailable("retractions_count"),
        ),
        (
            "delete retractions_digest",
            Box::new(|t| {
                t.open_table(META)
                    .unwrap()
                    .remove("retractions_digest")
                    .unwrap();
            }),
            IndexError::Unavailable("retractions_digest"),
        ),
    ];

    for (label, edit, expected) in missing_cases {
        let orig = restore(&path);
        tamper(&path, &*edit);
        let idx = GraphIndex::open(&path).unwrap();
        assert_eq!(idx.verify_all(), Err(expected.clone()), "{label}");
        assert_eq!(idx.verify(), Err(expected), "{label}");
        assert_eq!(idx.rebuild_all(base_batch.clone()).unwrap(), orig);
        assert_eq!(idx.verify_all().unwrap(), orig);
    }

    // 7b. Corruption traps: extra/missing/undecodable rows + single-bit value flips + bad value lengths
    let tt_key = type_time_key(&tt_entry);
    let author_key = author_seq_key(&author_entry);
    let willow_key = willow_3d_key(&willow_entry);
    let retr_key = retraction_key(&retr_entry);

    let extra_tt_key = type_time_key(&TypeTimeEntry {
        created_or_seq: 99,
        ..tt_entry
    });
    let extra_author_key = author_seq_key(&AuthorSeqEntry {
        seq: 99,
        ..author_entry
    });
    let extra_willow = WillowEntry {
        timestamp: 99,
        ..willow_entry.clone()
    };
    let extra_willow_key = willow_3d_key(&extra_willow);
    let extra_willow_val = willow_3d_value(&extra_willow);
    let extra_retr_key = retraction_key(&RetractionEntry::whole_record(graph, rec(88), rec(99)));
    let bad_tuple = vec![0x01_u8, 0x00, 0x77];

    let corrupt_cases: Vec<(&str, Edit)> = vec![
        (
            "extra type_time",
            Box::new({
                let k = extra_tt_key;
                move |t| {
                    t.open_table(TYPE_TIME)
                        .unwrap()
                        .insert(k.as_slice(), b"x".as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "missing type_time",
            Box::new({
                let k = tt_key.clone();
                move |t| {
                    t.open_table(TYPE_TIME)
                        .unwrap()
                        .remove(k.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "undecodable type_time",
            Box::new({
                let k = bad_tuple.clone();
                move |t| {
                    t.open_table(TYPE_TIME)
                        .unwrap()
                        .insert(k.as_slice(), b"".as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "value bitflip type_time",
            Box::new({
                let k = tt_key.clone();
                move |t| {
                    t.open_table(TYPE_TIME)
                        .unwrap()
                        .insert(k.as_slice(), b"hello-cbos".as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "oversized value type_time",
            Box::new({
                let k = tt_key;
                move |t| {
                    let big = vec![0_u8; MAX_SUMMARY_BYTES + 1];
                    t.open_table(TYPE_TIME)
                        .unwrap()
                        .insert(k.as_slice(), big.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "extra author_seq",
            Box::new({
                let k = extra_author_key;
                move |t| {
                    t.open_table(AUTHOR_SEQ)
                        .unwrap()
                        .insert(k.as_slice(), ())
                        .unwrap();
                }
            }),
        ),
        (
            "missing author_seq",
            Box::new({
                let k = author_key;
                move |t| {
                    t.open_table(AUTHOR_SEQ)
                        .unwrap()
                        .remove(k.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "undecodable author_seq",
            Box::new({
                let k = bad_tuple.clone();
                move |t| {
                    t.open_table(AUTHOR_SEQ)
                        .unwrap()
                        .insert(k.as_slice(), ())
                        .unwrap();
                }
            }),
        ),
        (
            "extra willow_3d",
            Box::new({
                let k = extra_willow_key;
                move |t| {
                    t.open_table(WILLOW_3D)
                        .unwrap()
                        .insert(k.as_slice(), extra_willow_val.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "missing willow_3d",
            Box::new({
                let k = willow_key.clone();
                move |t| {
                    t.open_table(WILLOW_3D)
                        .unwrap()
                        .remove(k.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "undecodable willow_3d",
            Box::new({
                let k = bad_tuple.clone();
                move |t| {
                    t.open_table(WILLOW_3D)
                        .unwrap()
                        .insert(k.as_slice(), extra_willow_val.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "value bitflip willow_3d",
            Box::new({
                let k = willow_key.clone();
                let mut v = willow_3d_value(&willow_entry);
                v[71] ^= 0x01;
                move |t| {
                    t.open_table(WILLOW_3D)
                        .unwrap()
                        .insert(k.as_slice(), v.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "short value willow_3d",
            Box::new({
                let k = willow_key;
                move |t| {
                    t.open_table(WILLOW_3D)
                        .unwrap()
                        .insert(k.as_slice(), [0_u8; 71].as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "extra retractions",
            Box::new({
                let k = extra_retr_key;
                move |t| {
                    t.open_table(RETRACTIONS)
                        .unwrap()
                        .insert(k.as_slice(), ())
                        .unwrap();
                }
            }),
        ),
        (
            "missing retractions",
            Box::new({
                let k = retr_key;
                move |t| {
                    t.open_table(RETRACTIONS)
                        .unwrap()
                        .remove(k.as_slice())
                        .unwrap();
                }
            }),
        ),
        (
            "undecodable retractions",
            Box::new({
                let k = bad_tuple;
                move |t| {
                    t.open_table(RETRACTIONS)
                        .unwrap()
                        .insert(k.as_slice(), ())
                        .unwrap();
                }
            }),
        ),
    ];

    for (label, edit) in corrupt_cases {
        let orig = restore(&path);
        tamper(&path, &*edit);
        let idx = GraphIndex::open(&path).unwrap();
        let err_all = idx.verify_all().unwrap_err();
        assert_eq!(err_all.class(), "index_corrupt", "{label}: {err_all}");
        let err_v = idx.verify().unwrap_err();
        assert_eq!(err_v.class(), "index_corrupt", "{label}: {err_v}");
        assert_eq!(idx.rebuild_all(base_batch.clone()).unwrap(), orig);
        assert_eq!(idx.verify_all().unwrap(), orig);
    }

    // 7c. Legacy v1 schema and future schema + 1 both fail closed with UnsupportedSchema
    for bad_schema in [1_u64, INDEX_SCHEMA + 1] {
        let orig = restore(&path);
        tamper(&path, |t| {
            t.open_table(META)
                .unwrap()
                .insert("schema", bad_schema.to_be_bytes().as_slice())
                .unwrap();
        });
        let idx = GraphIndex::open(&path).unwrap();
        assert_eq!(
            idx.verify_all(),
            Err(IndexError::UnsupportedSchema(bad_schema))
        );
        assert_eq!(idx.verify(), Err(IndexError::UnsupportedSchema(bad_schema)));
        assert_eq!(
            idx.is_retracted(
                graph,
                AssertionKey {
                    record: rec(1),
                    index: 0
                }
            ),
            Err(IndexError::UnsupportedSchema(bad_schema))
        );
        assert_eq!(
            idx.is_record_retracted(graph, rec(1)),
            Err(IndexError::UnsupportedSchema(bad_schema))
        );
        assert_eq!(idx.rebuild_all(base_batch.clone()).unwrap(), orig);
    }
}

#[test]
fn retraction_helpers_distinguish_per_assertion_and_whole_record() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("retr.redb")).unwrap();
    let g = GRAPHS[0];
    idx.rebuild_all(IndexBatch::default()).unwrap();

    let a0 = AssertionKey {
        record: rec(1),
        index: 0,
    };
    let a1 = AssertionKey {
        record: rec(1),
        index: 1,
    };
    let b0 = AssertionKey {
        record: rec(2),
        index: 0,
    };

    assert!(!idx.is_retracted(g, a0).unwrap());
    assert!(!idx.is_record_retracted(g, rec(1)).unwrap());

    // Per-assertion retraction of a0 does NOT mark a1 or whole record 1 as retracted
    idx.retract(RetractionEntry::assertion(g, a0, rec(100)))
        .unwrap();
    assert!(idx.is_retracted(g, a0).unwrap());
    assert!(!idx.is_retracted(g, a1).unwrap());
    assert!(!idx.is_record_retracted(g, rec(1)).unwrap());

    // Whole-record retraction of record 2 marks both record 2 and b0 retracted (and leaves graph 1 untouched)
    idx.retract(RetractionEntry::whole_record(g, rec(2), rec(101)))
        .unwrap();
    assert!(idx.is_record_retracted(g, rec(2)).unwrap());
    assert!(idx.is_retracted(g, b0).unwrap());
    assert!(!idx.is_record_retracted(GRAPHS[1], rec(2)).unwrap());

    // Multiple distinct retraction records for the same target coexist cleanly
    idx.retract(RetractionEntry::assertion(g, a0, rec(102)))
        .unwrap();
    let for_a0 = drain_retractions(
        &idx,
        &RetractionQuery {
            graph: g,
            filter: RetractionFilter::Assertion(a0),
        },
        10,
    );
    let retractors: BTreeSet<[u8; 32]> = for_a0.iter().map(|r| r.retraction_record).collect();
    assert_eq!(retractors, BTreeSet::from([rec(100), rec(102)]));

    // Zero sentinel collision between target_index = Some(u32::MAX) and whole-record None
    let max_idx_key = AssertionKey {
        record: rec(3),
        index: u32::MAX,
    };
    let other_idx_key = AssertionKey {
        record: rec(3),
        index: 0,
    };
    let ret_rec = rec(103);
    let max_idx_entry = RetractionEntry::assertion(g, max_idx_key, ret_rec);
    let whole_rec_entry = RetractionEntry::whole_record(g, rec(3), ret_rec);
    assert_ne!(
        retraction_key(&max_idx_entry),
        retraction_key(&whole_rec_entry)
    );

    idx.retract(max_idx_entry).unwrap();
    assert!(idx.is_retracted(g, max_idx_key).unwrap());
    assert!(!idx.is_retracted(g, other_idx_key).unwrap());
    assert!(
        !idx.is_record_retracted(g, rec(3)).unwrap(),
        "retracting index u32::MAX must not mark the whole record retracted"
    );
    assert_eq!(
        drain_retractions(
            &idx,
            &RetractionQuery {
                graph: g,
                filter: RetractionFilter::WholeRecord(rec(3)),
            },
            10,
        ),
        Vec::new()
    );
    assert_eq!(
        drain_retractions(
            &idx,
            &RetractionQuery {
                graph: g,
                filter: RetractionFilter::Assertion(max_idx_key),
            },
            10,
        ),
        vec![max_idx_entry]
    );

    // Now retract the whole record with the exact same retraction_record: both entries coexist
    idx.retract(whole_rec_entry).unwrap();
    assert!(idx.is_record_retracted(g, rec(3)).unwrap());
    assert!(idx.is_retracted(g, other_idx_key).unwrap());
    assert!(idx.is_retracted(g, max_idx_key).unwrap());
    let both = drain_retractions(
        &idx,
        &RetractionQuery {
            graph: g,
            filter: RetractionFilter::Record(rec(3)),
        },
        10,
    );
    assert_eq!(both, vec![whole_rec_entry, max_idx_entry]);
    idx.verify_all().unwrap();
}
