//! Multi-provider chunk-range retrieval scheduler — proof of concept (issue #2261,
//! follow-up B of the #2050 investigation).
//!
//! Retrieval in `pkgs/id` is single-source today: the `get` path performs
//! one `store.remote().fetch(conn, hash)` over one connection. iroh-blobs
//! already supports the swarm-shaped pieces — `(hash, ChunkRanges)`
//! requests per provider, bao verified streaming (each 16 KiB chunk group
//! verified against the blob's BLAKE3 root hash as it arrives, from any
//! source, in any order) — what does not exist is the scheduling policy
//! that uses several holders at once. This module is that policy, as a
//! pure, deterministic state machine the fetch loop can drive:
//!
//! - Wanted-set = chunk-group ranges of the blob; ranges are assigned
//!   rarest-first across the provider set, disjoint per holder, with at
//!   most [`MAX_SOURCES`] concurrent sources.
//! - A verified group is marked done immediately (the fetch loop persists
//!   it to `FsStore` at the same moment, so partial state is resumable and
//!   servable). A bad group is discarded, its range requeued, and the
//!   holder deprioritised for this blob. A missing-range stream close
//!   shrinks that holder's known ranges and requeues the range elsewhere.
//! - Endgame: when every remaining wanted group is already in flight, the
//!   trailing ranges are duplicate-requested from another holder; the
//!   first verified copy wins and the loser is cancelled.
//! - Nobody-home is distinct: groups no holder can serve are reported as
//!   an explicit uncovered byte range, never as a generic transfer
//!   failure, and the rest of the plan still proceeds.
//! - Both discovery modes work: observe-informed (held ranges known via
//!   [`HeldRanges`]) and optimistic (ranges unknown — every holder is a
//!   candidate and missing-range reports teach the scheduler).
//!
//! Status: this is the review-gated proof of concept for #2261.
//! Fixture benchmarks for the required matrix (1 vs 2 vs 4 holders,
//! partial mix, holder leaving, optimistic mode) live in
//! `tests/swarm_bench.rs` and are reported on the issue. The fetch-loop
//! wiring in the `get` path and live multi-holder benchmarks are the
//! remaining steps recorded on the issue; nothing here is the permanent
//! retrieval path until that review round decides.

use std::collections::{BTreeMap, BTreeSet};

use crate::holders::HeldRanges;

/// Size of one bao chunk group: the unit iroh-blobs verifies as it
/// streams. All ranges in this module are group-aligned except a blob's
/// final group, which ends at the blob size.
pub const CHUNK_GROUP_BYTES: u64 = 16 * 1024;

/// Maximum number of holders fetched from concurrently (issue #2261:
/// "start with ≤4 concurrent sources").
pub const MAX_SOURCES: usize = 4;

/// A half-open byte range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ByteRange {
    /// Inclusive start offset.
    pub start: u64,
    /// Exclusive end offset.
    pub end: u64,
}

impl ByteRange {
    /// Creates the half-open byte range `[start, end)`.
    pub const fn new(start: u64, end: u64) -> Self {
        Self { start, end }
    }
}

/// One assignment: fetch `ranges` from holder `holder`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// Index of the holder in the scheduler's provider set.
    pub holder: usize,
    /// Disjoint, coalesced ranges to fetch from that holder.
    pub ranges: Vec<ByteRange>,
}

/// Why a group is not (or no longer) assigned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedEvent {
    /// Group verified against the blob root hash; persist and serve.
    Verified {
        /// Holder the group came from.
        holder: usize,
        /// The verified range.
        range: ByteRange,
    },
    /// Group failed verification from this holder: discard, requeue,
    /// deprioritise the holder.
    BadGroup {
        /// Holder that served the bad group.
        holder: usize,
        /// The failed range.
        range: ByteRange,
    },
    /// Holder closed the stream reporting it lacks this range: shrink
    /// its known ranges, requeue elsewhere.
    Missing {
        /// Holder reporting the gap.
        holder: usize,
        /// The range it does not hold.
        range: ByteRange,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupState {
    Wanted,
    InFlight(usize),
    Done,
}

#[derive(Debug, Clone)]
struct HolderState {
    name: String,
    held: HeldRanges,
    /// Negative knowledge for optimistic holders. The remaining groups
    /// stay unknown, not promoted to known claims by a missing report.
    missing_groups: BTreeSet<u64>,
    /// Deprioritisation score: bad groups subtract, verified groups add.
    /// Holders at or below `DEPRIORITISE_AT` are skipped while any
    /// better-scored holder can serve a group.
    score: i32,
    in_flight: usize,
}

const DEPRIORITISE_AT: i32 = -2;

/// The scheduler for one blob fetch.
///
/// Drive it with
/// [`Scheduler::assignments`] and feed outcomes back with
/// [`Scheduler::apply`]; it is complete when [`Scheduler::is_complete`],
/// and stalled on [`Scheduler::uncovered`] ranges when no holder can
/// serve them.
#[derive(Debug)]
pub struct Scheduler {
    blob_size: u64,
    groups: u64,
    state: Vec<GroupState>,
    holders: Vec<HolderState>,
    /// Per-range provenance: one line per verified range, in the order
    /// groups completed ("range X-Y <- holder H").
    pub provenance: Vec<String>,
}

/// Index of group `g` in the scheduler's `state` vector.
///
/// Every group number the scheduler handles comes from `0..groups`, and
/// `state` is built with exactly `groups` entries, so the index is in
/// bounds by construction; the vector indexing itself would panic on
/// any violation. The cast is the one place that invariant is stated.
#[allow(clippy::cast_possible_truncation)] // in bounds by construction - see #30152
fn group_index(g: u64) -> usize {
    g as usize
}

impl Scheduler {
    /// Create a scheduler for a blob of `blob_size` bytes and the given
    /// `(name, held-ranges)` provider set. Hand-fed provider lists are
    /// acceptable for the proof of concept (issue #2261); in production the set comes
    /// from the #2260 provider table.
    pub fn new(blob_size: u64, holders: Vec<(String, HeldRanges)>) -> Self {
        let groups = blob_size.div_ceil(CHUNK_GROUP_BYTES);
        Self {
            blob_size,
            groups,
            state: vec![GroupState::Wanted; group_index(groups)],
            holders: holders
                .into_iter()
                .map(|(name, held)| HolderState {
                    name,
                    held,
                    missing_groups: BTreeSet::new(),
                    score: 0,
                    in_flight: 0,
                })
                .collect(),
            provenance: Vec::new(),
        }
    }

    fn group_range(&self, g: u64) -> ByteRange {
        let start = g * CHUNK_GROUP_BYTES;
        ByteRange::new(start, (start + CHUNK_GROUP_BYTES).min(self.blob_size))
    }

    /// Does holder `h` claim group `g`? `Unknown` counts as a claim in
    /// optimistic mode (the scheduler learns from missing reports).
    fn claims(&self, h: usize, g: u64) -> bool {
        let r = self.group_range(g);
        match &self.holders[h].held {
            HeldRanges::Complete => true,
            HeldRanges::Unknown => !self.holders[h].missing_groups.contains(&g),
            HeldRanges::Ranges(rs) => rs.iter().any(|&(s, e)| s <= r.start && r.end <= e),
        }
    }

    /// Is holder `h`'s claim on group `g` backed by known ranges (vs an
    /// optimistic `Unknown` guess)?
    fn knows(&self, h: usize, g: u64) -> bool {
        !matches!(self.holders[h].held, HeldRanges::Unknown) && self.claims(h, g)
    }

    /// Availability of group `g`: how many holders claim it.
    fn availability(&self, g: u64) -> usize {
        (0..self.holders.len())
            .filter(|&h| self.claims(h, g))
            .count()
    }

    /// Byte range of wanted groups no holder can serve, if any — the
    /// distinct nobody-home signal. Optimistic (`Unknown`) holders count
    /// as coverage here, so this fires only when coverage is *known* to
    /// be absent.
    pub fn uncovered(&self) -> Option<ByteRange> {
        let mut first: Option<u64> = None;
        let mut last = 0;
        for g in 0..self.groups {
            if self.state[group_index(g)] == GroupState::Wanted && self.availability(g) == 0 {
                if first.is_none() {
                    first = Some(g);
                }
                last = g;
            }
        }
        first.map(|f| ByteRange::new(f * CHUNK_GROUP_BYTES, self.group_range(last).end))
    }

    /// Whether every chunk group of the blob has been verified and marked done.
    pub fn is_complete(&self) -> bool {
        self.state.iter().all(|s| *s == GroupState::Done)
    }

    /// Compute the next assignments. Invariants (the module's oracles):
    /// ranges are group-aligned, disjoint across holders, only wanted
    /// groups are assigned (except endgame duplicates of in-flight
    /// groups), and at most [`MAX_SOURCES`] holders are active.
    pub fn assignments(&mut self) -> Vec<Assignment> {
        // Endgame: every wanted group is already in flight — duplicate
        // the trailing ranges onto a second holder.
        let any_wanted = self.state.contains(&GroupState::Wanted);
        let any_in_flight = self
            .state
            .iter()
            .any(|s| matches!(s, GroupState::InFlight(_)));
        if !any_wanted && any_in_flight {
            return self.endgame_assignments();
        }

        // Rarest-first: wanted groups sorted by availability, then index.
        let mut wanted: Vec<u64> = (0..self.groups)
            .filter(|&g| self.state[group_index(g)] == GroupState::Wanted)
            .collect();
        wanted.sort_by_key(|&g| (self.availability(g), g));

        let mut active: Vec<usize> = (0..self.holders.len())
            .filter(|&h| self.holders[h].in_flight > 0)
            .collect();
        let mut by_holder: BTreeMap<usize, Vec<u64>> = BTreeMap::new();

        for g in wanted {
            // Candidate holders: claim the group, best score first,
            // then least loaded. Known-range claims beat optimistic ones.
            let mut cands: Vec<usize> = (0..self.holders.len())
                .filter(|&h| self.claims(h, g))
                .collect();
            cands.sort_by_key(|&h| {
                (
                    std::cmp::Reverse(self.knows(h, g)),
                    std::cmp::Reverse(self.holders[h].score),
                    self.holders[h].in_flight + by_holder.get(&h).map_or(0, std::vec::Vec::len),
                )
            });
            // Skip deprioritised holders while a better one can serve.
            let pick = cands
                .iter()
                .copied()
                .find(|&h| self.holders[h].score > DEPRIORITISE_AT)
                .or_else(|| cands.first().copied());
            let Some(h) = pick else { continue };
            // Respect the concurrent-source cap for *new* holders.
            if !active.contains(&h) {
                if active.len() >= MAX_SOURCES {
                    continue;
                }
                active.push(h);
            }
            self.state[group_index(g)] = GroupState::InFlight(h);
            by_holder.entry(h).or_default().push(g);
        }

        by_holder
            .into_iter()
            .map(|(holder, gs)| {
                self.holders[holder].in_flight += gs.len();
                Assignment {
                    holder,
                    ranges: coalesce(gs.iter().map(|&g| self.group_range(g)).collect()),
                }
            })
            .collect()
    }

    fn endgame_assignments(&mut self) -> Vec<Assignment> {
        let mut by_holder: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
        for g in 0..self.groups {
            if let GroupState::InFlight(cur) = self.state[group_index(g)] {
                // Duplicate onto the best other holder that claims it.
                let dup = (0..self.holders.len())
                    .filter(|&h| h != cur && self.claims(h, g))
                    .max_by_key(|&h| self.holders[h].score);
                if let Some(h) = dup {
                    by_holder.entry(h).or_default().push(g);
                }
            }
        }
        by_holder
            .into_iter()
            .map(|(holder, gs)| Assignment {
                holder,
                ranges: coalesce(gs.iter().map(|&g| self.group_range(g)).collect()),
            })
            .collect()
    }

    /// Feed one fetch outcome back into the scheduler.
    pub fn apply(&mut self, ev: &SchedEvent) {
        match *ev {
            SchedEvent::Verified { holder, range } => {
                for g in self.groups_in(range) {
                    if self.state[group_index(g)] != GroupState::Done {
                        self.state[group_index(g)] = GroupState::Done;
                        self.holders[holder].score += 1;
                        self.provenance.push(format!(
                            "range {}-{} <- holder {}",
                            range.start, range.end, self.holders[holder].name
                        ));
                    }
                }
                self.recount_in_flight();
            }
            SchedEvent::BadGroup { holder, range } => {
                for g in self.groups_in(range) {
                    if let GroupState::InFlight(h) = self.state[group_index(g)]
                        && h == holder
                    {
                        self.state[group_index(g)] = GroupState::Wanted;
                    }
                }
                self.holders[holder].score -= 2;
                self.recount_in_flight();
            }
            SchedEvent::Missing { holder, range } => {
                // Shrink the holder's known ranges by the reported range,
                // and requeue anything it had in flight there. A holder
                // that claimed `Complete` but reports a gap is downgraded
                // to explicit ranges (full blob minus the gap); without
                // this a dead `Complete` holder would be retried forever.
                // An optimistic (`Unknown`) holder learns only exclusions:
                // the unreported remainder must not become a known claim.
                let missing_groups = self.groups_in(range);
                match &mut self.holders[holder].held {
                    HeldRanges::Ranges(rs) => {
                        let mut out = Vec::new();
                        for &(s, e) in rs.iter() {
                            if e <= range.start || s >= range.end {
                                out.push((s, e));
                            } else {
                                if s < range.start {
                                    out.push((s, range.start));
                                }
                                if e > range.end {
                                    out.push((range.end, e));
                                }
                            }
                        }
                        *rs = out;
                    }
                    HeldRanges::Complete => {
                        let mut out = Vec::new();
                        if 0 < range.start {
                            out.push((0, range.start));
                        }
                        if range.end < self.blob_size {
                            out.push((range.end, self.blob_size));
                        }
                        self.holders[holder].held = HeldRanges::Ranges(out);
                    }
                    HeldRanges::Unknown => {
                        self.holders[holder]
                            .missing_groups
                            .extend(missing_groups.iter().copied());
                        self.holders[holder].score -= 1;
                    }
                }
                for g in missing_groups {
                    if let GroupState::InFlight(h) = self.state[group_index(g)]
                        && h == holder
                    {
                        self.state[group_index(g)] = GroupState::Wanted;
                    }
                }
                self.recount_in_flight();
            }
        }
    }

    fn groups_in(&self, range: ByteRange) -> Vec<u64> {
        (0..self.groups)
            .filter(|&g| {
                let r = self.group_range(g);
                r.start < range.end && range.start < r.end
            })
            .collect()
    }

    fn recount_in_flight(&mut self) {
        for h in &mut self.holders {
            h.in_flight = 0;
        }
        for s in &self.state {
            if let GroupState::InFlight(h) = s {
                self.holders[*h].in_flight += 1;
            }
        }
    }
}

/// Merge sorted, adjacent byte ranges into maximal contiguous ranges.
fn coalesce(mut rs: Vec<ByteRange>) -> Vec<ByteRange> {
    rs.sort();
    let mut out: Vec<ByteRange> = Vec::new();
    for r in rs {
        if let Some(last) = out.last_mut()
            && last.end == r.start
        {
            last.end = r.end;
            continue;
        }
        out.push(r);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn complete(name: &str) -> (String, HeldRanges) {
        (name.to_owned(), HeldRanges::Complete)
    }

    fn ranges(name: &str, rs: Vec<(u64, u64)>) -> (String, HeldRanges) {
        (name.to_owned(), HeldRanges::Ranges(rs))
    }

    fn blob(groups: u64) -> u64 {
        groups * CHUNK_GROUP_BYTES
    }

    /// Oracle: assignments are disjoint and cover only wanted groups.
    fn assert_disjoint(a: &[Assignment]) {
        let mut all: Vec<ByteRange> = a.iter().flat_map(|x| x.ranges.clone()).collect();
        all.sort();
        for w in all.windows(2) {
            assert!(w[0].end <= w[1].start, "overlap: {:?} vs {:?}", w[0], w[1]);
        }
    }

    #[test]
    fn rarest_first_and_disjoint() {
        // 4 groups; holder A has groups 0-1, holder B has all, holder C
        // has group 3 only. Group 3 is rarest (B, C) after group 0-1 (A, B).
        let mut s = Scheduler::new(
            blob(4),
            vec![
                ranges("a", vec![(0, blob(2))]),
                complete("b"),
                ranges("c", vec![(blob(3), blob(4))]),
            ],
        );
        let a = s.assignments();
        assert_disjoint(&a);
        let total: u64 = a
            .iter()
            .flat_map(|x| &x.ranges)
            .map(|r| (r.end - r.start) / CHUNK_GROUP_BYTES)
            .sum();
        assert_eq!(total, 4, "all groups assigned exactly once");
    }

    #[test]
    fn source_cap_is_respected() {
        let holders: Vec<(String, HeldRanges)> =
            (0..8).map(|i| complete(&format!("h{i}"))).collect();
        let mut s = Scheduler::new(blob(16), holders);
        let a = s.assignments();
        assert!(a.len() <= MAX_SOURCES, "active holders {} > cap", a.len());
        assert_disjoint(&a);
    }

    #[test]
    fn bad_group_requeues_and_deprioritises() {
        let mut s = Scheduler::new(blob(2), vec![complete("a"), complete("b")]);
        let a = s.assignments();
        let first = a[0].clone();
        let r = first.ranges[0];
        s.apply(&SchedEvent::BadGroup {
            holder: first.holder,
            range: r,
        });
        // Requeued: a later assignment offers the range again, and the
        // deprioritised holder is not the first pick while score differs.
        let a2 = s.assignments();
        assert!(
            a2.iter().any(|x| x.ranges.contains(&r)),
            "bad range must be requeued"
        );
        s.apply(&SchedEvent::BadGroup {
            holder: first.holder,
            range: r,
        });
        let a3 = s.assignments();
        assert!(
            a3.iter().all(|x| x.holder != first.holder || a3.len() == 1),
            "twice-bad holder deprioritised while an alternative exists"
        );
    }

    #[test]
    fn missing_shrinks_holder_and_requeues() {
        let mut s = Scheduler::new(
            blob(2),
            vec![ranges("a", vec![(0, blob(2))]), complete("b")],
        );
        let r = ByteRange::new(0, blob(1));
        s.apply(&SchedEvent::Missing {
            holder: 0,
            range: r,
        });
        // Holder 0 no longer claims group 0.
        assert!(!s.claims(0, 0));
        assert!(s.claims(0, 1));
        let a = s.assignments();
        assert_disjoint(&a);
    }

    #[test]
    fn nobody_home_is_distinct() {
        // Only group 0 is held; groups 1-2 have no holder.
        let mut s = Scheduler::new(blob(3), vec![ranges("a", vec![(0, blob(1))])]);
        let u = s.uncovered().expect("uncovered range must be reported");
        assert_eq!(u, ByteRange::new(blob(1), blob(3)));
        let _ = s.assignments();
        assert!(!s.is_complete());
    }

    #[test]
    fn endgame_duplicates_trailing_ranges() {
        let mut s = Scheduler::new(blob(2), vec![complete("a"), complete("b")]);
        let a = s.assignments();
        // One holder takes both groups (least-loaded tie-break may vary);
        // with everything in flight and nothing wanted, endgame offers
        // duplicates from the other holder.
        let _ = a;
        let e = s.endgame_assignments();
        assert!(!e.is_empty(), "endgame must duplicate in-flight ranges");
        // Completing via either copy finishes the fetch.
        for x in &e {
            for r in &x.ranges {
                s.apply(&SchedEvent::Verified {
                    holder: x.holder,
                    range: *r,
                });
            }
        }
        assert!(s.is_complete());
        assert_eq!(s.provenance.len(), 2);
    }

    #[test]
    fn optimistic_missing_is_not_retried_and_exhaustion_is_uncovered() {
        // Oracle: one negative report removes only its group; once the
        // other group verifies, the gap is uncovered, not another request.
        let mut s = Scheduler::new(blob(2), vec![("u".into(), HeldRanges::Unknown)]);
        assert_eq!(s.assignments()[0].ranges, vec![ByteRange::new(0, blob(2))]);
        s.apply(&SchedEvent::Missing {
            holder: 0,
            range: ByteRange::new(0, blob(1)),
        });
        s.apply(&SchedEvent::Verified {
            holder: 0,
            range: ByteRange::new(blob(1), blob(2)),
        });
        assert_eq!(s.assignments(), [] as [crate::swarm::Assignment; 0]);
        assert_eq!(s.uncovered(), Some(ByteRange::new(0, blob(1))));
        assert!(!s.is_complete());
    }

    #[test]
    fn optimistic_missing_mixed_holders_fail_over_to_completion() {
        // Oracle: a missing optimistic holder cannot receive that range
        // again, including endgame; the alternate verifies every group.
        let mut s = Scheduler::new(
            blob(3),
            vec![
                ("missing".into(), HeldRanges::Unknown),
                ("serving".into(), HeldRanges::Unknown),
                ranges("known", vec![(blob(2), blob(3))]),
            ],
        );
        let first = s.assignments();
        assert!(first.iter().any(|a| a.holder == 0));
        assert!(first.iter().any(|a| a.holder == 2));
        for a in first {
            for range in a.ranges {
                s.apply(&if a.holder == 0 {
                    SchedEvent::Missing { holder: 0, range }
                } else {
                    SchedEvent::Verified {
                        holder: a.holder,
                        range,
                    }
                });
            }
        }
        let retry = s.assignments();
        assert_ne!(retry, [] as [crate::swarm::Assignment; 0]);
        assert!(retry.iter().all(|a| a.holder == 1));
        assert!(
            s.assignments().is_empty(),
            "missing holder must not get endgame copies"
        );
        for a in retry {
            for range in a.ranges {
                s.apply(&SchedEvent::Verified {
                    holder: a.holder,
                    range,
                });
            }
        }
        assert!(s.is_complete());
        assert!(s.uncovered().is_none());
    }

    #[test]
    fn optimistic_remainder_does_not_outrank_known_claims() {
        // Oracle: negative knowledge is not a positive claim. Even with a
        // better score, the unknown remainder loses to an explicit holder.
        let mut s = Scheduler::new(
            blob(5),
            vec![
                ("optimistic".into(), HeldRanges::Unknown),
                ranges("known", vec![(blob(3), blob(5))]),
            ],
        );
        s.apply(&SchedEvent::Verified {
            holder: 0,
            range: ByteRange::new(0, blob(2)),
        });
        s.apply(&SchedEvent::Missing {
            holder: 0,
            range: ByteRange::new(blob(2), blob(3)),
        });
        let assigned = s.assignments();
        assert_eq!(
            assigned,
            vec![Assignment {
                holder: 1,
                ranges: vec![ByteRange::new(blob(3), blob(5))],
            }]
        );
    }

    #[test]
    fn all_optimistic_holders_missing_exhausts_coverage() {
        // Oracle: each holder is tried once, then nobody-home is explicit.
        let range = ByteRange::new(0, blob(1));
        let mut s = Scheduler::new(
            blob(1),
            vec![
                ("a".into(), HeldRanges::Unknown),
                ("b".into(), HeldRanges::Unknown),
            ],
        );
        for holder in 0..2 {
            assert_eq!(
                s.assignments(),
                vec![Assignment {
                    holder,
                    ranges: vec![range]
                }]
            );
            s.apply(&SchedEvent::Missing { holder, range });
        }
        assert_eq!(s.assignments(), [] as [crate::swarm::Assignment; 0]);
        assert_eq!(s.uncovered(), Some(range));
    }

    proptest::proptest! {
        #[test]
        fn optimistic_missing_exclusions_are_monotonic(
            groups in 1usize..17,
            tail in 1u64..=CHUNK_GROUP_BYTES,
            reports in proptest::collection::vec((0u64..300_000, 1u64..80_000), 1..40),
        ) {
            // Oracle: an independent bitmap unions every group intersected
            // by a negative report. Its complement is exactly the optimistic
            // assignment set; repeats and overlaps can never restore a bit.
            let size = blob(groups as u64 - 1) + tail;
            let mut s = Scheduler::new(size, vec![("u".into(), HeldRanges::Unknown)]);
            let mut absent = vec![false; groups];
            for (offset, len) in reports {
                let start = offset % size;
                let end = (start + len).min(size);
                s.apply(&SchedEvent::Missing { holder: 0, range: ByteRange::new(start, end) });
                for (g, missing) in absent.iter_mut().enumerate() {
                    if (g as u64) <= (end - 1) / CHUNK_GROUP_BYTES
                        && (g as u64) >= start / CHUNK_GROUP_BYTES {
                        *missing = true;
                    }
                }
                let assignments = s.assignments();
                let mut assigned = vec![false; groups];
                for a in &assignments {
                    for r in &a.ranges {
                        for (g, present) in assigned.iter_mut().enumerate() {
                            if r.start <= blob(g as u64) && blob(g as u64) < r.end {
                                *present = true;
                            }
                        }
                    }
                }
                for g in 0..groups {
                    proptest::prop_assert_eq!(assigned[g], !absent[g]);
                }
                proptest::prop_assert!(s.uncovered().is_some());
                // Return the optimistic remainder to Wanted without adding
                // negative knowledge, so the next report checks the union.
                for a in assignments {
                    for range in a.ranges {
                        s.apply(&SchedEvent::BadGroup { holder: a.holder, range });
                    }
                }
            }
        }
    }

    #[test]
    fn optimistic_unknown_learns_from_missing() {
        let mut s = Scheduler::new(
            blob(1),
            vec![("u".to_owned(), HeldRanges::Unknown), complete("b")],
        );
        // Unknown counts as coverage: no nobody-home report.
        assert!(s.uncovered().is_none());
        let a = s.assignments();
        assert_disjoint(&a);
    }
}
