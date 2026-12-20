//! Cold-history compaction planning (#21512, IDEA-0563, first slice).
//!
//! Hot stores (redb/SQLite/JetStream) hold recent signed graph events;
//! history that has gone cold should be sealed into large, immutable
//! columnar files — 64–256 MiB each — so object storage never drowns
//! in small-file PUT costs and cold analytics can range-read a handful
//! of big objects instead of millions of small ones. Writing those
//! files is a later slice (Parquet/Iceberg encoding and the S3/R2
//! adapters); this module is the **planner** every writer will share,
//! because the plan is where the format's promises are made:
//!
//! - **Sort order.** Events enter a segment sorted by
//!   `(tenant, graph, predicate, subject, seq)` — the order the issue
//!   names for the Parquet layout — so a segment's rows are one
//!   contiguous run of that key space and its first/last keys bound
//!   every lookup.
//! - **Segment discipline.** A segment never crosses a tenant or graph
//!   boundary (a tenant's cold history is never interleaved with
//!   another's in one object), seals once it reaches the target size,
//!   and never exceeds the maximum — except a single event larger than
//!   the maximum, which forms its own segment flagged
//!   [`SegmentPlan::oversize`] rather than being split mid-event.
//! - **Conflicts are refused, not merged.** Two events with the same
//!   sort key but different content hashes are a fork in the signed
//!   history; the planner reports them as [`PlanConflict`]s and plans
//!   neither, instead of silently picking a winner. Byte-identical
//!   duplicates are deduplicated and counted.
//! - **A verifiable manifest.** Each segment carries a digest chained
//!   over its events' content hashes in sort order, and the plan
//!   chains the segment digests into one manifest digest, so a signed
//!   snapshot manifest (the landed #18490 pattern) can commit to the
//!   whole compaction with a single hash.
//! - **Subject Bloom filter.** Each segment carries a small Bloom
//!   filter over its subjects, so a cold lookup can skip a segment
//!   without opening it. Bloom filters never give false negatives:
//!   a subject the filter rejects is certainly not in the segment.
//!
//! The planner is pure: it takes event descriptors (sort keys, encoded
//! sizes, content hashes) and returns a plan. Reading hot stores,
//! encoding Parquet, and uploading objects remain on #21512.

/// The smallest segment the planner will seal on size grounds
/// (64 MiB), from the issue's 64–256 MiB band.
pub const MIN_SEGMENT_BYTES: u64 = 64 * 1024 * 1024;

/// The largest segment the planner will ever produce from more than
/// one event (256 MiB), from the issue's 64–256 MiB band.
pub const MAX_SEGMENT_BYTES: u64 = 256 * 1024 * 1024;

/// One cold event's descriptor: everything the planner needs, and
/// nothing it does not (no payloads cross this boundary).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ColdEvent {
    /// Owning tenant.
    pub tenant: String,
    /// Graph the event belongs to.
    pub graph: String,
    /// Predicate (triple/edge kind) of the event.
    pub predicate: String,
    /// Subject the event is about.
    pub subject: String,
    /// Sequence number within `(tenant, graph, predicate, subject)`.
    pub seq: u64,
    /// Encoded size of the event in bytes, as it will occupy the file.
    pub encoded_bytes: u64,
    /// Content hash of the signed event.
    pub hash: [u8; 32],
}

impl ColdEvent {
    /// The sort key the segment layout orders by.
    fn sort_key(&self) -> (&str, &str, &str, &str, u64) {
        (
            &self.tenant,
            &self.graph,
            &self.predicate,
            &self.subject,
            self.seq,
        )
    }
}

/// Planner sizing: seal a segment when it reaches `target_bytes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactionConfig {
    /// Do not seal a segment below this size on size grounds alone
    /// (tenant/graph boundaries and end-of-input still seal).
    pub min_bytes: u64,
    /// Seal as soon as a segment reaches this size.
    pub target_bytes: u64,
    /// Never add an event that would push a segment past this size.
    pub max_bytes: u64,
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self {
            min_bytes: MIN_SEGMENT_BYTES,
            target_bytes: 128 * 1024 * 1024,
            max_bytes: MAX_SEGMENT_BYTES,
        }
    }
}

impl CompactionConfig {
    /// Whether this configuration is coherent: positive and ordered
    /// `min <= target <= max`. An incoherent configuration plans
    /// nothing rather than planning badly.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.min_bytes > 0
            && self.min_bytes <= self.target_bytes
            && self.target_bytes <= self.max_bytes
    }
}

/// A Bloom filter over one segment's subjects: 1024 bits, three
/// probes per subject, derived from the subject's BLAKE3 hash. Sized
/// for segment-scale subject counts; the guarantee that matters is
/// one-directional — no false negatives, ever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectBloom {
    bits: [u64; 16],
}

impl SubjectBloom {
    fn new() -> Self {
        Self { bits: [0u64; 16] }
    }

    fn probes(subject: &str) -> [usize; 3] {
        let digest = blake3::hash(subject.as_bytes());
        let bytes = digest.as_bytes();
        let mut probes = [0usize; 3];
        for (index, probe) in probes.iter_mut().enumerate() {
            let word = u16::from_le_bytes([bytes[index * 2], bytes[index * 2 + 1]]) as usize;
            *probe = word % (16 * 64);
        }
        probes
    }

    fn insert(&mut self, subject: &str) {
        for probe in Self::probes(subject) {
            self.bits[probe / 64] |= 1u64 << (probe % 64);
        }
    }

    /// Whether `subject` may be in the segment. `false` is certain
    /// (the subject is not there); `true` is a maybe.
    #[must_use]
    pub fn may_contain(&self, subject: &str) -> bool {
        Self::probes(subject)
            .iter()
            .all(|probe| self.bits[probe / 64] & (1u64 << (probe % 64)) != 0)
    }

    /// Whether no subjects have been inserted into this Bloom filter.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        let mut idx = 0;
        while idx < self.bits.len() {
            if self.bits[idx] != 0 {
                return false;
            }
            idx += 1;
        }
        true
    }
}

/// One planned segment: a contiguous, sorted run of events for one
/// tenant and one graph, ready for a writer to encode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentPlan {
    /// Position of this segment in the plan (0-based, in sort order).
    pub index: usize,
    /// The tenant every event in this segment belongs to.
    pub tenant: String,
    /// The graph every event in this segment belongs to.
    pub graph: String,
    /// Sort key of the first event, as `(predicate, subject, seq)`.
    pub first_key: (String, String, u64),
    /// Sort key of the last event, as `(predicate, subject, seq)`.
    pub last_key: (String, String, u64),
    /// Events in the segment.
    pub event_count: u64,
    /// Total encoded bytes of the segment's events.
    pub total_bytes: u64,
    /// True only for a segment holding one event larger than the
    /// configured maximum: kept whole, and flagged so operators can
    /// see the exception instead of discovering it in object storage.
    pub oversize: bool,
    /// Bloom filter over the segment's subjects.
    pub subjects: SubjectBloom,
    /// Digest chained over the events' content hashes in sort order.
    pub digest: [u8; 32],
}

/// Two events share a sort key but not a content hash: a fork in the
/// signed history that a human (or a fork-resolution slice) must
/// settle. Neither event is planned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanConflict {
    /// The shared sort key, as `(tenant, graph, predicate, subject, seq)`.
    pub key: (String, String, String, String, u64),
    /// The competing content hashes, sorted.
    pub hashes: Vec<[u8; 32]>,
}

/// A finished compaction plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionPlan {
    /// The segments to write, in sort order.
    pub segments: Vec<SegmentPlan>,
    /// Sort-key conflicts refused by the planner (see [`PlanConflict`]).
    pub conflicts: Vec<PlanConflict>,
    /// Byte-identical duplicate events dropped before planning.
    pub duplicates_dropped: u64,
}

impl CompactionPlan {
    /// One digest committing to the whole plan: the segment digests
    /// chained in plan order. Empty plans digest the empty chain.
    #[must_use]
    pub fn manifest_digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id/cold-compaction/manifest/v1\0");
        for segment in &self.segments {
            hasher.update(&segment.digest);
        }
        *hasher.finalize().as_bytes()
    }

    /// Total planned events across all segments.
    #[must_use]
    pub fn total_events(&self) -> u64 {
        self.segments
            .iter()
            .fold(0u64, |acc, seg| acc.saturating_add(seg.event_count))
    }

    /// Total encoded bytes across all planned segments.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.segments
            .iter()
            .fold(0u64, |acc, seg| acc.saturating_add(seg.total_bytes))
    }

    /// Number of single-event oversize segments in this plan.
    #[must_use]
    pub fn oversize_count(&self) -> usize {
        self.segments.iter().filter(|seg| seg.oversize).count()
    }

    /// Whether any sort-key conflicts were detected and refused.
    #[must_use]
    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// Plan a compaction over `events` under `config`. The input order
/// does not matter: planning sorts, deduplicates, and detects
/// conflicts first, so the same event set always yields the same plan
/// (and the same manifest digest) however it was enumerated.
///
/// An invalid configuration yields an empty plan with no conflicts —
/// planning nothing is the only safe answer to incoherent sizing.
#[must_use]
pub fn plan(events: &[ColdEvent], config: &CompactionConfig) -> CompactionPlan {
    let mut outcome = CompactionPlan {
        segments: Vec::new(),
        conflicts: Vec::new(),
        duplicates_dropped: 0,
    };
    if !config.is_valid() || events.is_empty() {
        return outcome;
    }

    // Sort references once in a single contiguous buffer instead of allocating
    // per-key BTreeMap nodes and Vecs for every event.
    let mut sorted: Vec<&ColdEvent> = events.iter().collect();
    sorted.sort_unstable_by_key(|event| event.sort_key());

    let mut clean: Vec<&ColdEvent> = Vec::with_capacity(sorted.len());
    let mut idx = 0usize;
    while idx < sorted.len() {
        let first = sorted[idx];
        let key = first.sort_key();
        let mut end = idx + 1;
        let mut conflict = false;
        while end < sorted.len() && sorted[end].sort_key() == key {
            if sorted[end].hash != first.hash {
                conflict = true;
            }
            end += 1;
        }
        if conflict {
            let mut hashes: Vec<[u8; 32]> = sorted[idx..end]
                .iter()
                .map(|event| event.hash)
                .collect();
            hashes.sort_unstable();
            hashes.dedup();
            outcome.conflicts.push(PlanConflict {
                key: (
                    key.0.to_string(),
                    key.1.to_string(),
                    key.2.to_string(),
                    key.3.to_string(),
                    key.4,
                ),
                hashes,
            });
        } else {
            let dups = u64::try_from(end - idx - 1).unwrap_or(u64::MAX);
            outcome.duplicates_dropped = outcome.duplicates_dropped.saturating_add(dups);
            clean.push(first);
        }
        idx = end;
    }
    debug_assert!(
        clean
            .windows(2)
            .all(|pair| pair[0].sort_key() <= pair[1].sort_key())
    );

    let mut current: Option<SegmentBuilder<'_>> = None;
    for event in clean {
        let boundary = current.as_ref().is_some_and(|segment| {
            segment.first_event.tenant != event.tenant || segment.first_event.graph != event.graph
        });
        if boundary {
            if let Some(segment) = current.take() {
                outcome
                    .segments
                    .push(segment.finish(outcome.segments.len()));
            }
        }
        let mut segment = current
            .take()
            .unwrap_or_else(|| SegmentBuilder::new(event, config));
        if !segment.fits(event, config) {
            outcome
                .segments
                .push(segment.finish(outcome.segments.len()));
            segment = SegmentBuilder::new(event, config);
        }
        segment.add(event);
        if segment.total_bytes >= config.target_bytes {
            outcome
                .segments
                .push(segment.finish(outcome.segments.len()));
        } else {
            current = Some(segment);
        }
    }
    if let Some(segment) = current.take() {
        outcome
            .segments
            .push(segment.finish(outcome.segments.len()));
    }
    outcome
}

/// Accumulates one segment during planning without per-event key clones.
struct SegmentBuilder<'a> {
    first_event: &'a ColdEvent,
    last_event: &'a ColdEvent,
    event_count: u64,
    total_bytes: u64,
    oversize: bool,
    max_bytes: u64,
    subjects: SubjectBloom,
    hasher: blake3::Hasher,
}

impl<'a> SegmentBuilder<'a> {
    fn new(first: &'a ColdEvent, config: &CompactionConfig) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id/cold-compaction/segment/v1\0");
        Self {
            first_event: first,
            last_event: first,
            event_count: 0,
            total_bytes: 0,
            oversize: false,
            max_bytes: config.max_bytes,
            subjects: SubjectBloom::new(),
            hasher,
        }
    }

    /// Whether `event` may join this segment without breaking the
    /// maximum. An empty segment always accepts its first event (the
    /// oversize-single case); a non-empty one refuses what would push
    /// it past the maximum.
    fn fits(&self, event: &ColdEvent, config: &CompactionConfig) -> bool {
        self.event_count == 0
            || self.total_bytes.saturating_add(event.encoded_bytes) <= config.max_bytes
    }

    fn add(&mut self, event: &'a ColdEvent) {
        if self.event_count == 0 && event.encoded_bytes > 0 {
            self.oversize = event.encoded_bytes > self.max_bytes;
        }
        self.last_event = event;
        self.event_count += 1;
        self.total_bytes = self.total_bytes.saturating_add(event.encoded_bytes);
        self.subjects.insert(&event.subject);
        self.hasher.update(&event.hash);
    }

    fn finish(self, index: usize) -> SegmentPlan {
        SegmentPlan {
            index,
            tenant: self.first_event.tenant.clone(),
            graph: self.first_event.graph.clone(),
            first_key: (
                self.first_event.predicate.clone(),
                self.first_event.subject.clone(),
                self.first_event.seq,
            ),
            last_key: (
                self.last_event.predicate.clone(),
                self.last_event.subject.clone(),
                self.last_event.seq,
            ),
            event_count: self.event_count,
            total_bytes: self.total_bytes,
            oversize: self.oversize,
            subjects: self.subjects,
            digest: *self.hasher.finalize().as_bytes(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn config() -> CompactionConfig {
        CompactionConfig {
            min_bytes: 64 * MIB,
            target_bytes: 128 * MIB,
            max_bytes: 256 * MIB,
        }
    }

    fn event(tenant: &str, graph: &str, subject: &str, seq: u64, mib: u64, tag: u8) -> ColdEvent {
        let mut hash = [0u8; 32];
        hash[0] = tag;
        hash[1] = u8::try_from(seq % 251).unwrap_or(0);
        ColdEvent {
            tenant: tenant.to_string(),
            graph: graph.to_string(),
            predicate: "edge".to_string(),
            subject: subject.to_string(),
            seq,
            encoded_bytes: mib * MIB,
            hash,
        }
    }

    // The oracle is the issue's layout contract: sorted by
    // (tenant, graph, predicate, subject, seq), sealed into the
    // 64-256 MiB band, never across tenant/graph boundaries.
    #[test]
    fn segments_seal_at_target_and_stay_sorted() {
        let events = vec![
            event("t1", "g1", "s-b", 1, 40, 1),
            event("t1", "g1", "s-a", 2, 40, 2),
            event("t1", "g1", "s-a", 1, 40, 3),
            event("t1", "g1", "s-c", 1, 40, 4),
            event("t1", "g1", "s-d", 1, 40, 5),
        ];
        let planned = plan(&events, &config());
        assert!(planned.conflicts.is_empty());
        assert_eq!(planned.segments.len(), 2);
        let first = &planned.segments[0];
        assert_eq!(first.event_count, 4);
        assert_eq!(first.total_bytes, 160 * MIB);
        assert_eq!(first.first_key, ("edge".into(), "s-a".into(), 1));
        assert_eq!(first.last_key, ("edge".into(), "s-c".into(), 1));
        assert_eq!(planned.segments[1].event_count, 1);
    }

    #[test]
    fn tenant_and_graph_boundaries_always_seal() {
        let events = vec![
            event("t1", "g1", "s", 1, 10, 1),
            event("t1", "g2", "s", 1, 10, 2),
            event("t2", "g2", "s", 1, 10, 3),
        ];
        let planned = plan(&events, &config());
        assert_eq!(planned.segments.len(), 3);
        assert_eq!(planned.segments[0].graph, "g1");
        assert_eq!(planned.segments[1].tenant, "t1");
        assert_eq!(planned.segments[2].tenant, "t2");
    }

    #[test]
    fn maximum_is_never_exceeded_by_grouping() {
        // 100 MiB events: two fit (200 <= 256), a third would not.
        let events: Vec<ColdEvent> = (0..5)
            .map(|i| event("t", "g", "s", i, 100, u8::try_from(i).unwrap()))
            .collect();
        let planned = plan(&events, &config());
        for segment in &planned.segments {
            assert!(
                segment.total_bytes <= 256 * MIB,
                "segment {} is {} bytes",
                segment.index,
                segment.total_bytes
            );
            assert!(!segment.oversize);
        }
        assert_eq!(
            planned.segments.iter().map(|s| s.event_count).sum::<u64>(),
            5
        );
    }

    #[test]
    fn a_single_oversize_event_forms_its_own_flagged_segment() {
        let events = vec![
            event("t", "g", "s", 1, 10, 1),
            event("t", "g", "s", 2, 300, 2),
            event("t", "g", "s", 3, 10, 3),
        ];
        let planned = plan(&events, &config());
        let oversize: Vec<&SegmentPlan> = planned.segments.iter().filter(|s| s.oversize).collect();
        assert_eq!(oversize.len(), 1);
        assert_eq!(oversize[0].event_count, 1);
        assert_eq!(oversize[0].total_bytes, 300 * MIB);
    }

    #[test]
    fn conflicts_are_refused_and_duplicates_dropped() {
        let original = event("t", "g", "s", 1, 10, 1);
        let mut fork = original.clone();
        fork.hash = [9u8; 32];
        let planned = plan(&[original.clone(), original, fork], &config());
        assert_eq!(planned.conflicts.len(), 1);
        assert_eq!(planned.conflicts[0].hashes.len(), 2);
        assert!(
            planned.segments.is_empty(),
            "a forked key must not be planned"
        );
        assert_eq!(planned.duplicates_dropped, 0);

        let dup = event("t", "g", "s", 1, 10, 1);
        let planned = plan(&[dup.clone(), dup], &config());
        assert_eq!(planned.duplicates_dropped, 1);
        assert_eq!(planned.segments[0].event_count, 1);
    }

    #[test]
    fn bloom_filter_has_no_false_negatives() {
        let events: Vec<ColdEvent> = (0..40)
            .map(|i| {
                event(
                    "t",
                    "g",
                    &format!("subject-{i}"),
                    1,
                    2,
                    u8::try_from(i).unwrap(),
                )
            })
            .collect();
        let planned = plan(&events, &config());
        assert_eq!(planned.segments.len(), 1);
        let bloom = &planned.segments[0].subjects;
        for i in 0..40 {
            assert!(
                bloom.may_contain(&format!("subject-{i}")),
                "subject-{i} must not be a false negative"
            );
        }
    }

    #[test]
    fn planning_is_deterministic_under_shuffle() {
        let events: Vec<ColdEvent> = (0..20)
            .map(|i| {
                event(
                    "t",
                    "g",
                    &format!("s-{i:02}"),
                    1,
                    10,
                    u8::try_from(i).unwrap(),
                )
            })
            .collect();
        let mut shuffled = events.clone();
        shuffled.reverse();
        let a = plan(&events, &config());
        let b = plan(&shuffled, &config());
        assert_eq!(a, b);
        assert_ne!(a.manifest_digest(), [0u8; 32]);
    }

    #[test]
    fn invalid_config_plans_nothing() {
        let bad = CompactionConfig {
            min_bytes: 10,
            target_bytes: 5,
            max_bytes: 1,
        };
        let planned = plan(&[event("t", "g", "s", 1, 10, 1)], &bad);
        assert!(planned.segments.is_empty());
        assert!(CompactionConfig::default().is_valid());
    }

    #[test]
    fn plan_summary_helpers_and_bloom_empty_check() {
        let empty = plan(&[], &config());
        assert_eq!(empty.total_events(), 0);
        assert_eq!(empty.total_bytes(), 0);
        assert_eq!(empty.oversize_count(), 0);
        assert!(!empty.has_conflicts());
        assert!(SubjectBloom::new().is_empty());

        let events = vec![
            event("t", "g", "s-1", 1, 10, 1),
            event("t", "g", "s-2", 2, 300, 2),
        ];
        let planned = plan(&events, &config());
        assert_eq!(planned.total_events(), 2);
        assert_eq!(planned.total_bytes(), 310 * MIB);
        assert_eq!(planned.oversize_count(), 1);
        assert!(!planned.has_conflicts());
        assert!(!planned.segments[0].subjects.is_empty());
    }
}
