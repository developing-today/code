//! Live subscription store bridge connecting [`GraphIndex`] and [`GraphQueryIR`]
//! to [`LiveSubHost`].
//!
//! Materializes pattern-filtered views partitioned by [`VisKey`], translates matching
//! assertion/withdrawal batches into [`Change`]s with [`AssertionKey`] support attribution,
//! and enforces `GraphReadPolicy` before initial index seeding.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use id_core::graph::live_sub::{
    CausalWatermark, Change, EndReason, HostConfig, LiveSubHost, Row, SubError, SubEvent, SubId,
    Support, VisKey,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;

use crate::graph_index::{GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING};
use crate::graph_query_ir::{GraphQueryIR, QueryError};

/// Errors produced by [`GraphLiveSubBridge`].
#[derive(Debug)]
pub enum BridgeError {
    /// The caller tried to subscribe to an unreadable graph under [`DisclosureProfile::DiscloseUnauthorized`].
    UnauthorizedGraph,
    /// Two views registered under the same [`VisKey`] specified conflicting [`Pattern`]s.
    VisKeyPatternMismatch,
    /// Backing index query failure while seeding a view.
    Query(QueryError),
    /// Backing subscription state machine error.
    Sub(SubError),
    /// A materialized view row could not be decoded back to triple terms.
    CorruptRow,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnauthorizedGraph => f.write_str("live subscription names an unreadable graph"),
            Self::VisKeyPatternMismatch => {
                f.write_str("vis_key already bound to a different query pattern")
            }
            Self::Query(err) => err.fmt(f),
            Self::Sub(err) => err.fmt(f),
            Self::CorruptRow => f.write_str("materialized live_sub row failed triple decode"),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<QueryError> for BridgeError {
    fn from(err: QueryError) -> Self {
        Self::Query(err)
    }
}

impl From<IndexError> for BridgeError {
    fn from(err: IndexError) -> Self {
        Self::Query(QueryError::Index(err))
    }
}

impl From<SubError> for BridgeError {
    fn from(err: SubError) -> Self {
        Self::Sub(err)
    }
}

/// Decoded components of a materialized bridge row: `(graph, subject, predicate, object)`.
pub type TripleTerms = ([u8; 32], Vec<u8>, Vec<u8>, Vec<u8>);

fn encode_row_terms(triple: &IndexedTriple) -> Result<(Vec<u8>, Vec<u8>), BridgeError> {
    let terms = (
        triple.graph,
        &triple.subject,
        &triple.predicate,
        &triple.object,
    );
    let key = postcard::to_allocvec(&terms).map_err(|_| BridgeError::CorruptRow)?;
    Ok((key.clone(), key))
}

/// Decodes a [`Row`] materialized by [`GraphLiveSubBridge`] back into its canonical
/// `(graph, subject, predicate, object)` bytes.
///
/// # Errors
///
/// Returns [`BridgeError::CorruptRow`] if the row payload does not decode into triple terms.
pub fn decode_row_triple(row: &Row) -> Result<TripleTerms, BridgeError> {
    postcard::from_bytes(&row.key).map_err(|_| BridgeError::CorruptRow)
}

fn triple_matches_pattern(triple: &IndexedTriple, pattern: &Pattern) -> bool {
    if triple.graph != pattern.graph {
        return false;
    }
    if let Some(ref s) = pattern.subject
        && triple.subject != *s
    {
        return false;
    }
    if let Some(ref p) = pattern.predicate
        && triple.predicate != *p
    {
        return false;
    }
    if let Some(ref o) = pattern.object
        && triple.object != *o
    {
        return false;
    }
    true
}

/// Stateful host bridge uniting [`GraphIndex`] initial snapshots with [`LiveSubHost`] incremental deltas.
#[derive(Debug)]
pub struct GraphLiveSubBridge {
    host: LiveSubHost,
    patterns: HashMap<VisKey, Pattern>,
    seeded: BTreeSet<VisKey>,
}

impl GraphLiveSubBridge {
    /// Creates an empty subscription bridge with the given [`HostConfig`].
    #[must_use]
    pub fn new(config: HostConfig) -> Self {
        Self {
            host: LiveSubHost::new(config),
            patterns: HashMap::new(),
            seeded: BTreeSet::new(),
        }
    }

    /// Returns the head [`CausalWatermark`] for `vis_key`.
    #[must_use]
    pub fn head(&self, vis_key: &VisKey) -> CausalWatermark {
        self.host.head(vis_key)
    }

    /// Registers a live subscription over a single-pattern [`GraphQueryIR`].
    ///
    /// On first registration of an authorized `vis_key`, scans all matching rows from `index`
    /// so the subscriber receives a consistent snapshot baseline and watermark before subsequent
    /// mutations commit deltas.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::UnauthorizedGraph`] under [`DisclosureProfile::DiscloseUnauthorized`],
    /// [`BridgeError::VisKeyPatternMismatch`] if `vis_key` is already bound to a different pattern,
    /// [`BridgeError::Query`] on index/cursor failures while seeding, or [`BridgeError::Sub`] if
    /// `LiveSubHost::register` rejects the resume cursor or page size.
    #[allow(clippy::too_many_arguments)]
    pub fn subscribe_pattern(
        &mut self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        vis_key: VisKey,
        query: &GraphQueryIR,
        initial_credits: u64,
        resume: Option<CausalWatermark>,
        page_rows: usize,
    ) -> Result<SubId, BridgeError> {
        let pattern = query.pattern().clone();
        if let Some(existing) = self.patterns.get(&vis_key)
            && *existing != pattern
        {
            return Err(BridgeError::VisKeyPatternMismatch);
        }

        let graph = LogicalGraphId::new(pattern.graph);
        let readable = policy.may_read(&graph);
        if !readable && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
            return Err(BridgeError::UnauthorizedGraph);
        }

        self.patterns.entry(vis_key).or_insert(pattern);

        if readable && !self.seeded.contains(&vis_key) {
            let mut changes = Vec::new();
            let mut cursor: Option<Vec<u8>> = None;
            loop {
                let page = query.execute_seed_page(index, policy, cursor.as_deref())?;
                for triple in &page.rows {
                    let (key, value) = encode_row_terms(triple)?;
                    changes.push(Change::Assert {
                        key,
                        value,
                        support: Support {
                            envelope: triple.key.record,
                            index: triple.key.index,
                        },
                    });
                }
                match page.next_cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            if !changes.is_empty() {
                self.host.commit(vis_key, changes)?;
            }
            self.seeded.insert(vis_key);
        }

        let sub_id = self.host.register(id_core::graph::live_sub::Registration {
            vis_key,
            initial_credits,
            resume,
            page_rows,
        })?;
        Ok(sub_id)
    }

    /// Commits asserted and withdrawn triples scoped to `vis_key`, filtering by that view's pattern.
    ///
    /// Returns the new [`CausalWatermark`] if any visible row changed, or `None` if all changes
    /// were filtered out or already reflected.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::CorruptRow`] or [`BridgeError::Sub`] if encoding or batch hashing fails.
    pub fn apply_mutations(
        &mut self,
        vis_key: VisKey,
        asserted: &[IndexedTriple],
        withdrawn: &[IndexedTriple],
    ) -> Result<Option<CausalWatermark>, BridgeError> {
        let Some(pattern) = self.patterns.get(&vis_key) else {
            return Ok(None);
        };
        let mut changes = Vec::new();
        for triple in asserted {
            if !triple_matches_pattern(triple, pattern) {
                continue;
            }
            let (key, value) = encode_row_terms(triple)?;
            changes.push(Change::Assert {
                key,
                value,
                support: Support {
                    envelope: triple.key.record,
                    index: triple.key.index,
                },
            });
        }
        for triple in withdrawn {
            if !triple_matches_pattern(triple, pattern) {
                continue;
            }
            let (key, _) = encode_row_terms(triple)?;
            changes.push(Change::Withdraw {
                key,
                support: Support {
                    envelope: triple.key.record,
                    index: triple.key.index,
                },
            });
        }
        if changes.is_empty() {
            return Ok(None);
        }
        Ok(self.host.commit(vis_key, changes)?)
    }

    /// Polls the next event for subscription `id`.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::Sub`] if `id` is unknown.
    pub fn poll(&mut self, id: SubId) -> Result<SubEvent, BridgeError> {
        Ok(self.host.poll(id)?)
    }

    /// Grants additional delivery credits to subscription `id`.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::Sub`] if `id` is unknown.
    pub fn grant_credits(&mut self, id: SubId, credits: u64) -> Result<(), BridgeError> {
        Ok(self.host.grant_credits(id, credits)?)
    }

    /// Requests a fresh snapshot reset for a gapped subscription.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::Sub`] if `id` is unknown.
    pub fn resnapshot(&mut self, id: SubId) -> Result<(), BridgeError> {
        Ok(self.host.resnapshot(id)?)
    }

    /// Bumps the policy epoch of `vis_key`, forcing live subscribers on that view to re-snapshot.
    pub fn bump_policy_epoch(&mut self, vis_key: &VisKey) {
        self.host.bump_policy_epoch(vis_key);
    }

    /// Terminates subscription `id`.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::Sub`] if `id` is unknown.
    pub fn end(&mut self, id: SubId, reason: EndReason) -> Result<(), BridgeError> {
        Ok(self.host.end(id, reason)?)
    }

    /// Releases an already ended subscription, freeing host memory.
    pub fn release(&mut self, id: SubId) -> bool {
        self.host.release(id)
    }
}

trait SeedPageExt {
    fn execute_seed_page(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
    ) -> Result<crate::graph_query_ir::QueryPage, QueryError>;
}

impl SeedPageExt for GraphQueryIR {
    fn execute_seed_page(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
    ) -> Result<crate::graph_query_ir::QueryPage, QueryError> {
        self.scan(index, policy, after, ROW_CEILING)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig, SubEvent};
    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
    use id_core::signed_envelope::LogicalGraphId;
    use proptest::prelude::*;

    use crate::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
    use crate::graph_query_ir::GraphQueryIR;

    use super::{BridgeError, GraphLiveSubBridge, SeedPageExt, TripleTerms, decode_row_triple};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct TestPolicy {
        readable: bool,
        generation: u64,
        disclosure: DisclosureProfile,
    }

    impl GraphReadPolicy for TestPolicy {
        fn may_read(&self, _graph: &LogicalGraphId) -> bool {
            self.readable
        }

        fn authority_generation(&self) -> u64 {
            self.generation
        }

        fn disclosure_profile(&self) -> DisclosureProfile {
            self.disclosure
        }
    }

    fn temp_index() -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-live-sub-bridge-{}-{id}.redb",
            std::process::id()
        ))
    }

    fn triple(rec: u8, idx: u32, graph: [u8; 32], s: &[u8], p: &[u8], o: &[u8]) -> IndexedTriple {
        IndexedTriple {
            key: AssertionKey {
                record: [rec; 32],
                index: idx,
            },
            graph,
            subject: s.to_vec(),
            predicate: p.to_vec(),
            object: o.to_vec(),
        }
    }

    fn drain_live_view(
        bridge: &mut GraphLiveSubBridge,
        sub_id: u64,
        state: &mut BTreeSet<TripleTerms>,
    ) {
        loop {
            match bridge.poll(sub_id).unwrap() {
                SubEvent::SnapshotPage {
                    rows,
                    complete,
                    reset,
                    ..
                } => {
                    if reset {
                        state.clear();
                    }
                    for row in rows {
                        state.insert(decode_row_triple(&row).unwrap());
                    }
                    if complete {
                        break;
                    }
                }
                SubEvent::Delta { batch, .. } => {
                    for op in &batch.ops {
                        match op {
                            DeltaOp::Insert { key, .. } => {
                                let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                                state.insert(terms);
                            }
                            DeltaOp::Retract { key, .. } => {
                                let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                                state.remove(&terms);
                            }
                            DeltaOp::Update { .. } => {}
                        }
                    }
                }
                SubEvent::GapReset { .. } => {
                    state.clear();
                    bridge.resnapshot(sub_id).unwrap();
                }
                SubEvent::Stalled { .. } => {
                    bridge.grant_credits(sub_id, 8).unwrap();
                }
                SubEvent::Heartbeat { .. }
                | SubEvent::Resumed { .. }
                | SubEvent::Terminated { .. } => break,
            }
        }
    }

    #[test]
    fn seeds_snapshot_isolates_vis_keys_and_handles_support_withdrawals() {
        let g = [7u8; 32];
        let initial = vec![
            triple(1, 0, g, b"alice", b"role", b"admin"),
            triple(2, 0, g, b"alice", b"role", b"admin"), // second support for same triple
            triple(3, 0, g, b"bob", b"role", b"editor"),
        ];
        let path = temp_index();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild(initial).unwrap();

        let query = GraphQueryIR::new(Pattern {
            graph: g,
            subject: None,
            predicate: Some(b"role".to_vec()),
            object: None,
        });
        let policy = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let vis_a = [1u8; 32];
        let vis_b = [2u8; 32];

        let sub_a = bridge
            .subscribe_pattern(&index, &policy, vis_a, &query, 10, None, 10)
            .unwrap();
        let other_query = GraphQueryIR::new(Pattern {
            graph: g,
            subject: Some(b"nobody".to_vec()),
            predicate: None,
            object: None,
        });
        let sub_b = bridge
            .subscribe_pattern(&index, &policy, vis_b, &other_query, 10, None, 10)
            .unwrap();

        let mut mat_a = BTreeSet::new();
        let mut mat_b = BTreeSet::new();
        drain_live_view(&mut bridge, sub_a, &mut mat_a);
        drain_live_view(&mut bridge, sub_b, &mut mat_b);
        assert_eq!(mat_a.len(), 2);
        assert!(mat_b.is_empty());

        // Withdrawing 1 of 2 supports keeps alice/role/admin visible (Update, not Retract)
        bridge
            .apply_mutations(vis_a, &[], &[triple(1, 0, g, b"alice", b"role", b"admin")])
            .unwrap();
        drain_live_view(&mut bridge, sub_a, &mut mat_a);
        drain_live_view(&mut bridge, sub_b, &mut mat_b);
        assert_eq!(mat_a.len(), 2);
        assert!(mat_b.is_empty());

        // Withdrawing final support retracts alice/role/admin
        bridge
            .apply_mutations(vis_a, &[], &[triple(2, 0, g, b"alice", b"role", b"admin")])
            .unwrap();
        drain_live_view(&mut bridge, sub_a, &mut mat_a);
        assert_eq!(mat_a.len(), 1);
        assert!(mat_a.contains(&(g, b"bob".to_vec(), b"role".to_vec(), b"editor".to_vec())));

        // Bumping policy epoch forces GapReset -> resnapshot recovery
        bridge.bump_policy_epoch(&vis_a);
        assert!(matches!(
            bridge.poll(sub_a).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch
            }
        ));
        mat_a.clear();
        bridge.resnapshot(sub_a).unwrap();
        drain_live_view(&mut bridge, sub_a, &mut mat_a);
        assert_eq!(mat_a.len(), 1);

        // Unauthorized fails closed
        let denied = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        assert!(matches!(
            bridge.subscribe_pattern(&index, &denied, [9u8; 32], &query, 4, None, 4),
            Err(BridgeError::UnauthorizedGraph)
        ));

        bridge.end(sub_a, EndReason::Cancelled).unwrap();
        assert!(bridge.release(sub_a));

        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    proptest! {
        /// Oracle: replaying snapshot + delta batches (including GapReset resnapshots) through
        /// GraphLiveSubBridge always converges to the exact set returned by GraphQueryIR::scan.
        #[test]
        fn live_sub_bridge_matches_query_scan_oracle(
            seed_ops in prop::collection::vec((0u8..4, 0u8..3), 0..10),
            mut_ops in prop::collection::vec((prop::bool::ANY, 1u8..6, 0u8..4, 0u8..3), 1..16),
            filter_s in prop::option::of(0u8..4),
        ) {
            let g = [5u8; 32];
            let mut active: Vec<IndexedTriple> = Vec::new();
            for (idx, (s, o)) in seed_ops.into_iter().enumerate() {
                active.push(triple(
                    (idx as u8).saturating_add(1),
                    0,
                    g,
                    &[b's' + s],
                    b"edge",
                    &[b'o' + o],
                ));
            }
            let path = temp_index();
            let index = GraphIndex::open(&path).unwrap();
            index.rebuild(active.clone()).unwrap();

            let query = GraphQueryIR::new(Pattern {
                graph: g,
                subject: filter_s.map(|s| vec![b's' + s]),
                predicate: Some(b"edge".to_vec()),
                object: None,
            });
            let policy = TestPolicy {
                readable: true,
                generation: 1,
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };

            let mut bridge = GraphLiveSubBridge::new(HostConfig {
                store_epoch: 1,
                retention: 16,
                ring_cap: 3,
            });
            let vis = [3u8; 32];
            let sub_id = bridge
                .subscribe_pattern(&index, &policy, vis, &query, 4, None, 3)
                .unwrap();

            let mut materialized = BTreeSet::new();
            drain_live_view(&mut bridge, sub_id, &mut materialized);

            for (is_assert, rec, s, o) in mut_ops {
                let item = triple(rec, 0, g, &[b's' + s], b"edge", &[b'o' + o]);
                if is_assert {
                    if !active.contains(&item) {
                        active.push(item.clone());
                    }
                    bridge.apply_mutations(vis, &[item], &[]).unwrap();
                } else {
                    active.retain(|t| t != &item);
                    bridge.apply_mutations(vis, &[], &[item]).unwrap();
                }
                drain_live_view(&mut bridge, sub_id, &mut materialized);
            }

            index.rebuild(active).unwrap();
            let scan_page = query.execute_seed_page(&index, &policy, None).unwrap();
            let expected: BTreeSet<TripleTerms> = scan_page
                .rows
                .into_iter()
                .map(|t| (t.graph, t.subject, t.predicate, t.object))
                .collect();

            prop_assert_eq!(materialized, expected);
            drop(index);
            let _ = std::fs::remove_file(path);
        }
    }
}
