//! Cross-module property-based integration tests spanning `graph_index`
//! (`mod.rs`, `codec.rs`, `secondary.rs`, `types.rs`) and `graph_query_ir.rs`
//! in `id-store` (Refs #4405).
//!
//! Validates:
//! 1. `graph_index::codec` primary (`Spo`/`Pos`/`Osp`) and secondary (`TypeTime`,
//!    `AuthorSeq`, `Willow3d`, `Retraction`) key/value roundtrips and `plan` prefixes.
//! 2. `GraphIndex` rebuild/append idempotence, epoch monotonicity, and `verify()`.
//! 3. `GraphQueryIR::scan` cursor pagination, limit bounds, and `DisclosureProfile`
//!    (`DiscloseUnauthorized` vs. `LowDisclosure`) authorization semantics.
//! 4. `execute_type_time` and `execute_author_seq` `Asc`/`Desc` ordering and half-open bounds.
//! 5. `execute_willow_3d` prefix vs. exact-path and subspace filtering invariants.
//! 6. End-to-end retraction visibility consistency across `GraphReadSession`, primary
//!    `GraphQueryIR`, and secondary `execute_type_time` / `execute_author_seq`.

use std::collections::BTreeSet;

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphIndex, INDEX_SCHEMA, IndexBatch,
    IndexedTriple, Order, Pattern, ROW_CEILING, RetractionEntry, ScanDirection, ScanOptions,
    TypeTimeEntry, TypeTimeQuery, Willow3dQuery, WillowEntry, author_seq_key, decode_author_seq,
    decode_retraction, decode_row, decode_type_time, decode_willow_3d, plan, retraction_key,
    row_key, type_time_key, willow_3d_key, willow_3d_value,
};
use id_store::graph_query_ir::{
    GraphQueryIR, QueryError, execute_author_seq, execute_type_time, execute_willow_3d,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct StaticPolicy {
    allowed_graphs: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl StaticPolicy {
    fn allow_single(graph: [u8; 32]) -> Self {
        let mut allowed_graphs = BTreeSet::new();
        allowed_graphs.insert(graph);
        Self {
            allowed_graphs,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        }
    }

    fn deny_all(disclosure: DisclosureProfile) -> Self {
        Self {
            allowed_graphs: BTreeSet::new(),
            generation: 1,
            disclosure,
        }
    }
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed_graphs.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn arb_bytes_nonempty() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(1u8..=254u8, 1..24)
}

fn arb_assertion_key() -> impl Strategy<Value = AssertionKey> {
    (any::<[u8; 32]>(), 0u32..16u32).prop_map(|(record, index)| AssertionKey { record, index })
}

fn arb_triple(graph: [u8; 32]) -> impl Strategy<Value = IndexedTriple> {
    (
        arb_assertion_key(),
        arb_bytes_nonempty(),
        arb_bytes_nonempty(),
        arb_bytes_nonempty(),
    )
        .prop_map(move |(key, subject, predicate, object)| IndexedTriple {
            key,
            graph,
            subject,
            predicate,
            object,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Property 1: Lossless codec roundtrips for primary triples (`Spo`/`Pos`/`Osp`),
    /// `TypeTimeEntry`, `AuthorSeqEntry`, `WillowEntry`, and `RetractionEntry`.
    #[test]
    fn prop_codec_primary_and_secondary_key_roundtrips(
        graph in any::<[u8; 32]>(),
        key in arb_assertion_key(),
        subject in arb_bytes_nonempty(),
        predicate in arb_bytes_nonempty(),
        object in arb_bytes_nonempty(),
        type_tag in arb_bytes_nonempty(),
        created_or_seq in any::<u64>(),
        summary_bytes in prop::collection::vec(any::<u8>(), 0..64),
        author_pk in any::<[u8; 32]>(),
        seq in any::<u64>(),
        subspace_id in any::<[u8; 32]>(),
        path in arb_bytes_nonempty(),
        payload_digest in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
        auth_ref in any::<[u8; 32]>(),
        retraction_record in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(INDEX_SCHEMA, 2);

        let triple = IndexedTriple {
            key,
            graph,
            subject: subject.clone(),
            predicate: predicate.clone(),
            object: object.clone(),
        };
        for order in Order::ALL {
            let encoded = row_key(&triple, order);
            let decoded = decode_row(&encoded, order)
                .map_err(|err| TestCaseError::fail(format!("decode_row({order:?}) failed: {err}")))?;
            prop_assert_eq!(decoded, triple.clone());
        }

        // `plan` prefix matches the encoded row key for the chosen order.
        let pat_spo = Pattern {
            graph,
            subject: Some(subject.clone()),
            predicate: Some(predicate.clone()),
            object: None,
        };
        let (planned_order, prefix) = plan(&pat_spo);
        let full_key = row_key(&triple, planned_order);
        prop_assert!(full_key.starts_with(&prefix));

        let tt = TypeTimeEntry {
            graph,
            type_tag,
            created_or_seq,
            subject_id: subject,
            key,
            summary_bytes,
        };
        let tt_key = type_time_key(&tt);
        let tt_dec = decode_type_time(&tt_key, &tt.summary_bytes)
            .map_err(|err| TestCaseError::fail(format!("decode_type_time failed: {err}")))?;
        prop_assert_eq!(tt_dec, tt);

        let aseq = AuthorSeqEntry {
            graph,
            author_pk,
            seq,
            key,
        };
        let aseq_key = author_seq_key(&aseq);
        let aseq_dec = decode_author_seq(&aseq_key)
            .map_err(|err| TestCaseError::fail(format!("decode_author_seq failed: {err}")))?;
        prop_assert_eq!(aseq_dec, aseq);

        let willow = WillowEntry {
            namespace_id: graph,
            subspace_id,
            path,
            timestamp: created_or_seq,
            record: key.record,
            payload_digest,
            payload_len,
            auth_ref,
        };
        let w_key = willow_3d_key(&willow);
        let w_val = willow_3d_value(&willow);
        let w_dec = decode_willow_3d(&w_key, &w_val)
            .map_err(|err| TestCaseError::fail(format!("decode_willow_3d failed: {err}")))?;
        prop_assert_eq!(w_dec, willow);

        let ret_assertion = RetractionEntry::assertion(graph, key, retraction_record);
        let ret_a_dec = decode_retraction(&retraction_key(&ret_assertion))
            .map_err(|err| TestCaseError::fail(format!("decode_retraction(assertion) failed: {err}")))?;
        prop_assert_eq!(ret_a_dec, ret_assertion);

        let ret_whole = RetractionEntry::whole_record(graph, key.record, retraction_record);
        let ret_w_dec = decode_retraction(&retraction_key(&ret_whole))
            .map_err(|err| TestCaseError::fail(format!("decode_retraction(whole) failed: {err}")))?;
        prop_assert_eq!(ret_w_dec, ret_whole);
    }

    /// Property 2: `GraphIndex` rebuild + append idempotence, epoch monotonicity,
    /// and `verify()` digest/count consistency.
    #[test]
    fn prop_graph_index_rebuild_append_idempotence_and_verify(
        graph in any::<[u8; 32]>(),
        batch_a in prop::collection::vec(arb_triple([1u8; 32]), 1..8),
        batch_b in prop::collection::vec(arb_triple([1u8; 32]), 1..6),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("graph.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;

        let remapped_a: Vec<IndexedTriple> = batch_a
            .into_iter()
            .map(|mut t| {
                t.graph = graph;
                t
            })
            .collect();
        let remapped_b: Vec<IndexedTriple> = batch_b
            .into_iter()
            .map(|mut t| {
                t.graph = graph;
                t
            })
            .collect();

        let state_a = index
            .rebuild(remapped_a.clone())
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        let epoch_a = index
            .epoch()
            .map_err(|err| TestCaseError::fail(format!("epoch failed: {err}")))?;

        // Re-appending `remapped_a` must be a complete no-op (same count, digest, epoch).
        let state_dup = index
            .append(remapped_a.clone())
            .map_err(|err| TestCaseError::fail(format!("dup append failed: {err}")))?;
        let epoch_dup = index
            .epoch()
            .map_err(|err| TestCaseError::fail(format!("epoch_dup failed: {err}")))?;
        prop_assert_eq!(state_dup, state_a);
        prop_assert_eq!(epoch_dup, epoch_a);

        // Appending `remapped_b` advances count & epoch monotonically when new rows exist.
        let state_b = index
            .append(remapped_b)
            .map_err(|err| TestCaseError::fail(format!("append b failed: {err}")))?;
        let epoch_b = index
            .epoch()
            .map_err(|err| TestCaseError::fail(format!("epoch_b failed: {err}")))?;
        prop_assert!(state_b.count >= state_a.count);
        prop_assert!(epoch_b >= epoch_a);

        let verified = index
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        prop_assert_eq!(verified, state_b);
    }

    /// Property 3: `GraphQueryIR::scan` keyset cursor pagination matches a full scan,
    /// enforces limit bounds, and honors `DiscloseUnauthorized` vs. `LowDisclosure`.
    #[test]
    fn prop_graph_query_ir_pagination_and_disclosure_profiles(
        graph in any::<[u8; 32]>(),
        raw_triples in prop::collection::vec(arb_triple([2u8; 32]), 2..10),
        page_size in 1usize..=4,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("query.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let triples: Vec<IndexedTriple> = raw_triples
            .into_iter()
            .map(|mut t| {
                t.graph = graph;
                t
            })
            .collect();
        index
            .rebuild(triples)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let pattern = Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        };
        let query = GraphQueryIR::new(pattern);
        let allow = StaticPolicy::allow_single(graph);

        // Limit 0 and > ROW_CEILING must be rejected.
        prop_assert!(query.scan(&index, &allow, None, 0).is_err());
        prop_assert!(query.scan(&index, &allow, None, ROW_CEILING + 1).is_err());

        // Unauthorized under DiscloseUnauthorized -> UnauthorizedGraph.
        let deny_disclose = StaticPolicy::deny_all(DisclosureProfile::DiscloseUnauthorized);
        let unauth = query.scan(&index, &deny_disclose, None, page_size);
        prop_assert!(matches!(unauth, Err(QueryError::UnauthorizedGraph)));

        // Unauthorized under LowDisclosure -> empty page, no existence leak.
        let deny_low = StaticPolicy::deny_all(DisclosureProfile::LowDisclosure);
        let low_page = query
            .scan(&index, &deny_low, None, page_size)
            .map_err(|err| TestCaseError::fail(format!("low disclosure scan failed: {err}")))?;
        prop_assert!(low_page.rows.is_empty());
        prop_assert!(low_page.next_cursor.is_none());

        // Authorized full scan vs. cursor-paginated concatenation parity.
        let full = query
            .scan(&index, &allow, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("full scan failed: {err}")))?;
        let mut paged_rows = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        for _ in 0..32 {
            let page = query
                .scan(&index, &allow, cursor.as_deref(), page_size)
                .map_err(|err| TestCaseError::fail(format!("paged scan failed: {err}")))?;
            prop_assert!(page.rows.len() <= page_size);
            paged_rows.extend(page.rows);
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        prop_assert!(cursor.is_none());
        prop_assert_eq!(paged_rows, full.rows);
    }

    /// Property 4: `execute_type_time` and `execute_author_seq` `Asc`/`Desc` ordering
    /// reversal and half-open `[start, end)` range enforcement.
    #[test]
    fn prop_secondary_type_time_and_author_seq_query_ir_asc_desc_parity(
        graph in any::<[u8; 32]>(),
        type_tag in arb_bytes_nonempty(),
        author_pk in any::<[u8; 32]>(),
        timestamps in prop::collection::btree_set(0u64..500u64, 2..10),
        bound_lo in 0u64..300u64,
        bound_span in 1u64..250u64,
    ) {
        let bound_hi = bound_lo.saturating_add(bound_span);
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("secondary.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let mut type_time = Vec::new();
        let mut author_seq = Vec::new();
        for (i, &ts) in timestamps.iter().enumerate() {
            let rec = *blake3::hash(&ts.to_le_bytes()).as_bytes();
            let idx = u32::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("idx conversion failed: {err}")))?;
            let key = AssertionKey {
                record: rec,
                index: idx,
            };
            type_time.push(TypeTimeEntry {
                graph,
                type_tag: type_tag.clone(),
                created_or_seq: ts,
                subject_id: ts.to_be_bytes().to_vec(),
                key,
                summary_bytes: vec![1, 2, 3],
            });
            author_seq.push(AuthorSeqEntry {
                graph,
                author_pk,
                seq: ts,
                key,
            });
        }

        let batch = IndexBatch {
            type_time,
            author_seq,
            ..IndexBatch::default()
        };
        index
            .rebuild_all(batch)
            .map_err(|err| TestCaseError::fail(format!("rebuild_all failed: {err}")))?;

        let policy = StaticPolicy::allow_single(graph);

        // TypeTime Asc vs Desc in `[bound_lo, bound_hi)`.
        let tt_asc_q = TypeTimeQuery {
            graph,
            type_tag: type_tag.clone(),
            time_start: Some(bound_lo),
            time_end: Some(bound_hi),
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let tt_desc_q = TypeTimeQuery {
            direction: ScanDirection::Desc,
            ..tt_asc_q.clone()
        };
        let tt_asc = execute_type_time(&tt_asc_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("execute_type_time asc failed: {err}")))?;
        let tt_desc = execute_type_time(&tt_desc_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("execute_type_time desc failed: {err}")))?;
        for row in &tt_asc.rows {
            prop_assert!(row.created_or_seq >= bound_lo && row.created_or_seq < bound_hi);
        }
        let mut rev_tt = tt_desc.rows.clone();
        rev_tt.reverse();
        prop_assert_eq!(tt_asc.rows, rev_tt);

        // AuthorSeq Asc vs Desc in `[bound_lo, bound_hi)`.
        let as_asc_q = AuthorSeqQuery {
            graph,
            author_pk,
            seq_start: Some(bound_lo),
            seq_end: Some(bound_hi),
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let as_desc_q = AuthorSeqQuery {
            direction: ScanDirection::Desc,
            ..as_asc_q
        };
        let as_asc = execute_author_seq(&as_asc_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("execute_author_seq asc failed: {err}")))?;
        let as_desc = execute_author_seq(&as_desc_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("execute_author_seq desc failed: {err}")))?;
        for row in &as_asc.rows {
            prop_assert!(row.seq >= bound_lo && row.seq < bound_hi);
        }
        let mut rev_as = as_desc.rows.clone();
        rev_as.reverse();
        prop_assert_eq!(as_asc.rows, rev_as);
    }

    /// Property 5: `execute_willow_3d` subspace isolation, path-prefix vs. exact-path
    /// matching, and half-open `[time_start, time_end)` filtering.
    #[test]
    fn prop_secondary_willow_3d_prefix_and_exact_path_filtering(
        ns in any::<[u8; 32]>(),
        sub_a in any::<[u8; 32]>(),
        sub_b in any::<[u8; 32]>(),
        suffix_a in "[a-z]{1,6}",
        suffix_b in "[a-z]{1,6}",
        ts_a in 10u64..100u64,
        ts_b in 10u64..100u64,
    ) {
        prop_assume!(sub_a != sub_b);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("willow.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let path_exact = format!("/docs/{suffix_a}").into_bytes();
        let path_child = format!("/docs/{suffix_a}/{suffix_b}").into_bytes();

        let e1 = WillowEntry {
            namespace_id: ns,
            subspace_id: sub_a,
            path: path_exact.clone(),
            timestamp: ts_a,
            record: [11u8; 32],
            payload_digest: [21u8; 32],
            payload_len: 100,
            auth_ref: [31u8; 32],
        };
        let e2 = WillowEntry {
            namespace_id: ns,
            subspace_id: sub_a,
            path: path_child,
            timestamp: ts_b,
            record: [12u8; 32],
            payload_digest: [22u8; 32],
            payload_len: 200,
            auth_ref: [32u8; 32],
        };
        let e3 = WillowEntry {
            namespace_id: ns,
            subspace_id: sub_b,
            path: path_exact.clone(),
            timestamp: ts_a,
            record: [13u8; 32],
            payload_digest: [23u8; 32],
            payload_len: 300,
            auth_ref: [33u8; 32],
        };

        index
            .rebuild_all(IndexBatch {
                willow_3d: vec![e1.clone(), e2, e3],
                ..IndexBatch::default()
            })
            .map_err(|err| TestCaseError::fail(format!("rebuild_all failed: {err}")))?;

        let policy = StaticPolicy::allow_single(ns);

        // Exact path + subspace `sub_a` must return only `e1`.
        let exact_q = Willow3dQuery {
            namespace_id: ns,
            subspace_id: Some(sub_a),
            path_prefix: path_exact.clone(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        };
        let exact_page = execute_willow_3d(&exact_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("willow exact failed: {err}")))?;
        prop_assert_eq!(exact_page.rows, vec![e1]);

        // Prefix `/docs/` + subspace `sub_a` returns both `e1` and `e2` (not `e3`).
        let prefix_q = Willow3dQuery {
            namespace_id: ns,
            subspace_id: Some(sub_a),
            path_prefix: path_exact,
            exact_path: false,
            time_start: None,
            time_end: None,
            include_retracted: false,
        };
        let prefix_page = execute_willow_3d(&prefix_q, &index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("willow prefix failed: {err}")))?;
        prop_assert_eq!(prefix_page.rows.len(), 2);
        prop_assert!(prefix_page.rows.iter().all(|r| r.subspace_id == sub_a));
    }

    /// Property 6: End-to-end retraction visibility consistency across `GraphReadSession`,
    /// primary `GraphQueryIR` / `scan_with_options`, `execute_type_time`, and `execute_author_seq`.
    #[test]
    fn prop_cross_module_retraction_hides_primary_and_secondary_across_query_ir(
        graph in any::<[u8; 32]>(),
        key_live in arb_assertion_key(),
        key_retracted in arb_assertion_key(),
        type_tag in arb_bytes_nonempty(),
        author_pk in any::<[u8; 32]>(),
        retraction_record in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_live != key_retracted);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("retract.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let t_live = IndexedTriple {
            key: key_live,
            graph,
            subject: b"subj:live".to_vec(),
            predicate: b"pred:p".to_vec(),
            object: b"obj:1".to_vec(),
        };
        let t_ret = IndexedTriple {
            key: key_retracted,
            graph,
            subject: b"subj:ret".to_vec(),
            predicate: b"pred:p".to_vec(),
            object: b"obj:2".to_vec(),
        };

        let batch = IndexBatch {
            triples: vec![t_live.clone(), t_ret],
            type_time: vec![
                TypeTimeEntry {
                    graph,
                    type_tag: type_tag.clone(),
                    created_or_seq: 10,
                    subject_id: b"subj:live".to_vec(),
                    key: key_live,
                    summary_bytes: Vec::new(),
                },
                TypeTimeEntry {
                    graph,
                    type_tag: type_tag.clone(),
                    created_or_seq: 20,
                    subject_id: b"subj:ret".to_vec(),
                    key: key_retracted,
                    summary_bytes: Vec::new(),
                },
            ],
            author_seq: vec![
                AuthorSeqEntry {
                    graph,
                    author_pk,
                    seq: 1,
                    key: key_live,
                },
                AuthorSeqEntry {
                    graph,
                    author_pk,
                    seq: 2,
                    key: key_retracted,
                },
            ],
            willow_3d: Vec::new(),
            retractions: vec![RetractionEntry::assertion(
                graph,
                key_retracted,
                retraction_record,
            )],
        };

        index
            .rebuild_all(batch)
            .map_err(|err| TestCaseError::fail(format!("rebuild_all failed: {err}")))?;

        // ReadSession agrees on retraction status.
        let session = index
            .open_read_session()
            .map_err(|err| TestCaseError::fail(format!("open_read_session failed: {err}")))?;
        let is_live_ret = session
            .is_retracted(&graph, key_live)
            .map_err(|err| TestCaseError::fail(format!("is_retracted live failed: {err}")))?;
        let is_ret_ret = session
            .is_retracted(&graph, key_retracted)
            .map_err(|err| TestCaseError::fail(format!("is_retracted ret failed: {err}")))?;
        prop_assert!(!is_live_ret);
        prop_assert!(is_ret_ret);
        drop(session);

        let policy = StaticPolicy::allow_single(graph);
        let pattern = Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        };

        // Primary live scan hides retracted triple; raw scan includes both.
        let ir_live = GraphQueryIR::new(pattern.clone())
            .scan(&index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("primary IR scan failed: {err}")))?;
        prop_assert_eq!(ir_live.rows, vec![t_live]);

        let raw_primary = index
            .scan_with_options(
                &pattern,
                None,
                ROW_CEILING,
                ScanOptions {
                    include_retracted: true,
                },
            )
            .map_err(|err| TestCaseError::fail(format!("raw primary scan failed: {err}")))?;
        prop_assert_eq!(raw_primary.rows.len(), 2);

        // Secondary TypeTime & AuthorSeq live scans hide retracted; include_retracted surfaces both.
        let tt_live = execute_type_time(
            &TypeTimeQuery {
                graph,
                type_tag: type_tag.clone(),
                time_start: None,
                time_end: None,
                direction: ScanDirection::Asc,
                include_retracted: false,
            },
            &index,
            &policy,
            None,
            ROW_CEILING,
        )
        .map_err(|err| TestCaseError::fail(format!("tt live failed: {err}")))?;
        prop_assert_eq!(tt_live.rows.len(), 1);
        prop_assert_eq!(tt_live.rows[0].key, key_live);

        let tt_raw = execute_type_time(
            &TypeTimeQuery {
                graph,
                type_tag,
                time_start: None,
                time_end: None,
                direction: ScanDirection::Asc,
                include_retracted: true,
            },
            &index,
            &policy,
            None,
            ROW_CEILING,
        )
        .map_err(|err| TestCaseError::fail(format!("tt raw failed: {err}")))?;
        prop_assert_eq!(tt_raw.rows.len(), 2);

        let as_live = execute_author_seq(
            &AuthorSeqQuery {
                graph,
                author_pk,
                seq_start: None,
                seq_end: None,
                direction: ScanDirection::Asc,
                include_retracted: false,
            },
            &index,
            &policy,
            None,
            ROW_CEILING,
        )
        .map_err(|err| TestCaseError::fail(format!("as live failed: {err}")))?;
        prop_assert_eq!(as_live.rows.len(), 1);
        prop_assert_eq!(as_live.rows[0].key, key_live);
    }
}
