//! First, isolated slice of ID network simulation (#22018).
//! Logic-only integer ticks with directed loss windows, per-link latency and
//! seeded jitter and explicit duplicate delivery. Clock offsets project local
//! receiver readings; the journal model simulates atomic append recovery.
//! Neither model opens sockets, touches disk nor runs a real ID peer.
//!
//! Pure native Rust network-simulation library; invokes no Wasm guest ABI
//! exports (see `../roc-world/ABI.md` for Plaza Wasm32 guest ABI v1).

pub mod clock;
pub mod journal;

#[cfg(test)]
mod placement_trial;
#[cfg(test)]
mod ticket_compaction;

const MAX_EVENTS: usize = 4096;
const MAX_PARTITIONS: usize = 128;
const MAX_LINK_TIMINGS: usize = 128;
const MAX_JITTER: u64 = 65_535;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Direction {
    pub from: u16,
    pub to: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Delivered,
    Partitioned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    pub arrival: u64,
    pub sequence: usize,
    pub direction: Direction,
    pub message_id: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Eq, PartialEq)]
pub enum PlanError {
    InvalidPartition,
    TooManyPartitions,
    TooManyEvents,
    JitterTooLarge,
    InvalidLink,
    TooManyLinkTimings,
    DeadlineOverflow,
    InvalidTraceWindow,
}

#[derive(Clone)]
struct Partition {
    direction: Direction,
    start: u64,
    end: u64,
}

#[derive(Clone)]
struct LinkTiming {
    direction: Direction,
    latency: u64,
    jitter: u64,
}

pub struct Plan {
    rng: u64,
    latency: u64,
    jitter: u64,
    partitions: Vec<Partition>,
    links: Vec<LinkTiming>,
    pending: Vec<Observation>,
}

impl Plan {
    pub fn new(seed: u64, latency: u64, jitter: u64) -> Result<Self, PlanError> {
        if jitter > MAX_JITTER {
            return Err(PlanError::JitterTooLarge);
        }
        Ok(Self {
            rng: seed,
            latency,
            jitter,
            partitions: Vec::new(),
            links: Vec::new(),
            pending: Vec::new(),
        })
    }

    /// Copy the scheduled prefix and current jitter position so two callers
    /// can explore different synthetic futures without sharing mutable state.
    /// This is an in-memory fork, not a persisted checkpoint or peer session.
    pub fn fork(&self) -> Self {
        Self {
            rng: self.rng,
            latency: self.latency,
            jitter: self.jitter,
            partitions: self.partitions.clone(),
            links: self.links.clone(),
            pending: self.pending.clone(),
        }
    }

    /// Drop arrivals for this direction during the half-open interval [start,end).
    pub fn partition(
        &mut self,
        direction: Direction,
        start: u64,
        end: u64,
    ) -> Result<(), PlanError> {
        if start >= end || direction.from == direction.to {
            return Err(PlanError::InvalidPartition);
        }
        if self.partitions.len() == MAX_PARTITIONS {
            return Err(PlanError::TooManyPartitions);
        }
        self.partitions.push(Partition {
            direction,
            start,
            end,
        });
        Ok(())
    }

    /// Remove one exact half-open outage from this plan. Other overlapping
    /// or duplicate outages keep applying. Arrival times and send order are
    /// unchanged; subsequent trace evaluation uses the edited fault plan.
    pub fn remove_partition(&mut self, direction: Direction, start: u64, end: u64) -> bool {
        if let Some(index) = self.partitions.iter().position(|partition| {
            partition.direction == direction && partition.start == start && partition.end == end
        }) {
            self.partitions.remove(index);
            true
        } else {
            false
        }
    }

    /// Set timing for subsequent sends in one direction. The reverse link
    /// keeps its own timing, and already queued arrivals do not move.
    pub fn set_link_timing(
        &mut self,
        direction: Direction,
        latency: u64,
        jitter: u64,
    ) -> Result<(), PlanError> {
        if direction.from == direction.to {
            return Err(PlanError::InvalidLink);
        }
        if jitter > MAX_JITTER {
            return Err(PlanError::JitterTooLarge);
        }
        let timing = LinkTiming {
            direction,
            latency,
            jitter,
        };
        if let Some(existing) = self
            .links
            .iter_mut()
            .find(|link| link.direction == direction)
        {
            *existing = timing;
        } else {
            if self.links.len() == MAX_LINK_TIMINGS {
                return Err(PlanError::TooManyLinkTimings);
            }
            self.links.push(timing);
        }
        Ok(())
    }

    /// Restore the default timing for future sends in this direction.
    /// Returns true when an override was removed, freeing one timing slot.
    /// Queued sends and timing in the reverse direction are unchanged.
    pub fn clear_link_timing(&mut self, direction: Direction) -> bool {
        let old_len = self.links.len();
        self.links.retain(|link| link.direction != direction);
        self.links.len() != old_len
    }

    /// Remaining slots in this synthetic plan's event budget.
    ///
    /// A regular send uses one slot; a send with a duplicate uses two.
    /// Having enough slots does not guarantee that the arrival tick fits.
    pub fn remaining_event_slots(&self) -> usize {
        MAX_EVENTS - self.pending.len()
    }

    pub fn send(
        &mut self,
        at: u64,
        direction: Direction,
        message_id: u64,
    ) -> Result<(), PlanError> {
        self.schedule(at, direction, message_id, None)
    }

    /// Schedule a duplicate observation of the same synthetic message.
    /// Both copies share one jitter sample; the duplicate arrives `delay`
    /// ticks later (or at the same tick in insertion order). Both consume
    /// event slots and independently encounter arrival-time partitions.
    pub fn send_with_duplicate(
        &mut self,
        at: u64,
        direction: Direction,
        message_id: u64,
        delay: u64,
    ) -> Result<(), PlanError> {
        self.schedule(at, direction, message_id, Some(delay))
    }

    fn schedule(
        &mut self,
        at: u64,
        direction: Direction,
        message_id: u64,
        duplicate_delay: Option<u64>,
    ) -> Result<(), PlanError> {
        let required = if duplicate_delay.is_some() { 2 } else { 1 };
        if required > self.remaining_event_slots() {
            return Err(PlanError::TooManyEvents);
        }
        let (latency, jitter) = self
            .links
            .iter()
            .find(|link| link.direction == direction)
            .map_or((self.latency, self.jitter), |link| {
                (link.latency, link.jitter)
            });
        let base = at.checked_add(latency).ok_or(PlanError::DeadlineOverflow)?;
        base.checked_add(jitter)
            .and_then(|latest| latest.checked_add(duplicate_delay.unwrap_or(0)))
            .ok_or(PlanError::DeadlineOverflow)?;
        // SplitMix64 keeps replay independent of platform RNGs or hashing seeds.
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.rng;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let randomized_delay = (value ^ (value >> 31)) % (jitter + 1);
        let arrival = base + randomized_delay;
        let first = Observation {
            arrival,
            sequence: self.pending.len(),
            direction,
            message_id,
            outcome: Outcome::Delivered,
        };
        self.pending.push(first);
        if let Some(delay) = duplicate_delay {
            self.pending.push(Observation {
                arrival: arrival + delay,
                sequence: self.pending.len(),
                ..first
            });
        }
        Ok(())
    }

    /// Consume this plan, observing arrivals at or before the global tick.
    /// Use a fork when a later replay should retain the original schedule.
    /// The prefix keeps insertion sequence numbers and arrival-time outcomes.
    pub fn trace_through(mut self, inclusive_tick: u64) -> Vec<Observation> {
        self.pending.retain(|event| event.arrival <= inclusive_tick);
        self.trace()
    }

    /// Consume this plan, observing arrivals within an inclusive global
    /// tick window. Fork first to retain the schedule for other windows.
    /// Sequence numbers and arrival-time partition outcomes stay unchanged.
    pub fn trace_between(mut self, first: u64, last: u64) -> Result<Vec<Observation>, PlanError> {
        if first > last {
            return Err(PlanError::InvalidTraceWindow);
        }
        self.pending
            .retain(|event| first <= event.arrival && event.arrival <= last);
        Ok(self.trace())
    }

    /// Inspect an inclusive arrival window without cloning or consuming the plan.
    /// Copies only matching events; final order and outcomes match `trace_between`.
    pub fn observe_between(&self, first: u64, last: u64) -> Result<Vec<Observation>, PlanError> {
        self.observe_matching(first, last, |_| true)
    }

    /// Inspect one direction within an inclusive arrival window.
    /// Global insertion sequence numbers and arrival-time outcomes are preserved.
    pub fn observe_direction_between(
        &self,
        direction: Direction,
        first: u64,
        last: u64,
    ) -> Result<Vec<Observation>, PlanError> {
        self.observe_matching(first, last, |event| event.direction == direction)
    }

    fn observe_matching(
        &self,
        first: u64,
        last: u64,
        matches: impl Fn(&Observation) -> bool,
    ) -> Result<Vec<Observation>, PlanError> {
        if first > last {
            return Err(PlanError::InvalidTraceWindow);
        }
        let mut events: Vec<_> = self
            .pending
            .iter()
            .copied()
            .filter(|event| first <= event.arrival && event.arrival <= last && matches(event))
            .collect();
        resolve_trace(&mut events, &self.partitions);
        Ok(events)
    }

    /// Stable (arrival tick, insertion sequence) order. Loss does not enqueue a retry.
    pub fn trace(mut self) -> Vec<Observation> {
        resolve_trace(&mut self.pending, &self.partitions);
        self.pending
    }
}

fn resolve_trace(events: &mut [Observation], partitions: &[Partition]) {
    events.sort_unstable_by_key(|event| (event.arrival, event.sequence));
    if events.is_empty() || partitions.is_empty() {
        return;
    }

    // Index only this observation. Keep the raw plan's exact outages
    // so deleting one overlapping or duplicate span still works.
    let mut sorted = partitions.to_vec();
    sorted.sort_unstable_by_key(|span| (span.direction.from, span.direction.to, span.start));
    let mut spans: Vec<Partition> = Vec::with_capacity(sorted.len());
    for span in sorted {
        if let Some(tail) = spans
            .last_mut()
            .filter(|tail| tail.direction == span.direction && span.start <= tail.end)
        {
            tail.end = tail.end.max(span.end);
        } else {
            spans.push(span);
        }
    }
    for event in events {
        let key = (event.direction.from, event.direction.to, event.arrival);
        let first_later = spans
            .partition_point(|span| (span.direction.from, span.direction.to, span.start) <= key);
        if first_later > 0 {
            let span = &spans[first_later - 1];
            if span.direction == event.direction && event.arrival < span.end {
                event.outcome = Outcome::Partitioned;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_TO_B: Direction = Direction { from: 1, to: 2 };
    const B_TO_A: Direction = Direction { from: 2, to: 1 };

    #[test]
    fn indexed_outages_match_a_linear_scan_at_half_open_boundaries() {
        let mut plan = Plan::new(23, 0, 0).unwrap();
        let other = Direction { from: 1, to: 3 };
        for (direction, start, end) in [
            (A_TO_B, 9, 14),
            (B_TO_A, 6, 8),
            (A_TO_B, 3, 7),
            (A_TO_B, 7, 9),
            (A_TO_B, 3, 7),
            (A_TO_B, 4, 5),
            (A_TO_B, 16, 17),
            (other, 0, 1),
            (other, u64::MAX - 2, u64::MAX),
        ] {
            plan.partition(direction, start, end).unwrap();
        }
        for tick in (0..20).rev().chain((u64::MAX - 3)..=u64::MAX) {
            for direction in [A_TO_B, B_TO_A, other] {
                plan.send(tick, direction, tick).unwrap();
            }
        }
        assert!(plan.remove_partition(A_TO_B, 3, 7));

        let mut reference = plan.pending.clone();
        reference.sort_unstable_by_key(|event| (event.arrival, event.sequence));
        for event in &mut reference {
            if plan.partitions.iter().any(|span| {
                span.direction == event.direction
                    && span.start <= event.arrival
                    && event.arrival < span.end
            }) {
                event.outcome = Outcome::Partitioned;
            }
        }
        assert_eq!(plan.observe_between(0, u64::MAX).unwrap(), reference);
        assert_eq!(plan.trace(), reference);
    }

    #[test]
    fn remaining_event_slots_tracks_capacity_without_mutating_forks() {
        let mut plan = Plan::new(0, 1, 0).unwrap();
        assert_eq!(plan.remaining_event_slots(), MAX_EVENTS);
        for id in 0..MAX_EVENTS - 1 {
            plan.send(0, A_TO_B, id as u64).unwrap();
        }
        assert_eq!(plan.remaining_event_slots(), 1);
        assert_eq!(
            plan.send_with_duplicate(1, A_TO_B, 10, 0),
            Err(PlanError::TooManyEvents)
        );
        assert_eq!(
            plan.send(u64::MAX, A_TO_B, 10),
            Err(PlanError::DeadlineOverflow)
        );
        assert_eq!(plan.remaining_event_slots(), 1);
        let mut branch = plan.fork();
        branch.send(1, B_TO_A, 11).unwrap();
        assert_eq!(branch.remaining_event_slots(), 0);
        assert_eq!(branch.send(2, A_TO_B, 12), Err(PlanError::TooManyEvents));
        assert_eq!(plan.remaining_event_slots(), 1);

        let mut pair = Plan::new(0, 1, 0).unwrap();
        pair.send_with_duplicate(0, A_TO_B, 0, 0).unwrap();
        assert_eq!(pair.remaining_event_slots(), MAX_EVENTS - 2);
    }

    #[test]
    fn inclusive_trace_horizon_preserves_ties_and_partition_outcomes() {
        let mut plan = Plan::new(0, 0, 0).unwrap();
        plan.send(u64::MAX, A_TO_B, 40).unwrap();
        plan.send_with_duplicate(5, A_TO_B, 20, 0).unwrap();
        plan.send(0, B_TO_A, 10).unwrap();
        plan.send(6, B_TO_A, 30).unwrap();
        plan.partition(A_TO_B, 5, 6).unwrap();

        let prefix = plan.fork().trace_through(5);
        let events = prefix
            .iter()
            .map(|e| (e.arrival, e.sequence, e.message_id, e.outcome))
            .collect::<Vec<_>>();
        assert_eq!(
            events,
            vec![
                (0, 3, 10, Outcome::Delivered),
                (5, 1, 20, Outcome::Partitioned),
                (5, 2, 20, Outcome::Partitioned),
            ]
        );
        assert_eq!(plan.fork().trace_through(0), prefix[..1]);
        let full = plan.fork().trace();
        assert_eq!(plan.trace_through(u64::MAX), full);
    }

    #[test]
    fn borrowed_window_keeps_the_queued_plan_and_jitter() {
        let mut live = Plan::new(13, 2, 3).unwrap();
        live.set_link_timing(A_TO_B, 1, 0).unwrap();
        live.partition(A_TO_B, 5, 6).unwrap();
        live.send(10, B_TO_A, 9).unwrap();
        live.send_with_duplicate(4, A_TO_B, 10, 1).unwrap();
        live.send(4, A_TO_B, 11).unwrap();
        let mut reference = live.fork();

        let selected = live.observe_between(5, 6).unwrap();
        assert_eq!(
            selected
                .iter()
                .map(|row| (row.arrival, row.sequence, row.outcome))
                .collect::<Vec<_>>(),
            [
                (5, 1, Outcome::Partitioned),
                (5, 3, Outcome::Partitioned),
                (6, 2, Outcome::Delivered)
            ]
        );
        assert_eq!(selected, reference.fork().trace_between(5, 6).unwrap());
        assert_eq!(
            live.observe_between(6, 5),
            Err(PlanError::InvalidTraceWindow)
        );
        assert!(live.observe_between(100, u64::MAX).unwrap().is_empty());

        live.send(8, B_TO_A, 12).unwrap();
        reference.send(8, B_TO_A, 12).unwrap();
        assert_eq!(live.trace(), reference.trace());
    }

    #[test]
    fn directed_window_preserves_sequence_and_arrival_outcomes() {
        let mut plan = Plan::new(13, 0, 0).unwrap();
        plan.partition(A_TO_B, 5, 6).unwrap();
        plan.send(5, B_TO_A, 9).unwrap();
        plan.send_with_duplicate(5, A_TO_B, 10, 1).unwrap();
        plan.send(7, A_TO_B, 11).unwrap();
        let reference = plan.fork().trace();
        let slots = plan.remaining_event_slots();

        let selected = plan.observe_direction_between(A_TO_B, 5, 6).unwrap();
        assert_eq!(
            selected
                .iter()
                .map(|event| (event.sequence, event.outcome))
                .collect::<Vec<_>>(),
            [(1, Outcome::Partitioned), (2, Outcome::Delivered)]
        );
        assert_eq!(
            plan.observe_direction_between(B_TO_A, 5, 5).unwrap(),
            vec![reference[0]]
        );
        assert_eq!(
            plan.observe_direction_between(A_TO_B, 6, 5),
            Err(PlanError::InvalidTraceWindow)
        );
        assert_eq!(plan.remaining_event_slots(), slots);
        assert_eq!(plan.trace(), reference);
    }

    #[test]
    fn bounded_trace_window_keeps_boundary_ties_without_renumbering() {
        let mut plan = Plan::new(0, 0, 0).unwrap();
        plan.send(u64::MAX, B_TO_A, 4).unwrap();
        plan.send(7, B_TO_A, 3).unwrap();
        plan.send_with_duplicate(5, A_TO_B, 2, 0).unwrap();
        plan.send(1, A_TO_B, 1).unwrap();
        plan.partition(A_TO_B, 5, 6).unwrap();

        let picks = plan.fork().trace_between(5, 7).unwrap();
        let events = picks
            .iter()
            .map(|e| (e.arrival, e.sequence, e.message_id, e.outcome))
            .collect::<Vec<_>>();
        assert_eq!(
            events,
            vec![
                (5, 2, 2, Outcome::Partitioned),
                (5, 3, 2, Outcome::Partitioned),
                (7, 1, 3, Outcome::Delivered),
            ]
        );
        assert_eq!(plan.fork().trace_between(5, 5).unwrap(), picks[..2]);
        assert_eq!(plan.fork().trace_between(6, 6).unwrap(), []);
        assert_eq!(
            plan.fork().trace_between(7, 5),
            Err(PlanError::InvalidTraceWindow)
        );
        assert_eq!(
            plan.fork().trace_between(u64::MAX, u64::MAX).unwrap()[0].message_id,
            4
        );
        assert_eq!(
            plan.fork().trace_between(0, u64::MAX).unwrap(),
            plan.trace()
        );
    }

    #[test]
    fn adjacent_trace_windows_reconstruct_seeded_replay() {
        for seed in [0, 1, 7, 41, u64::MAX] {
            let mut plan = Plan::new(seed, 2, 4).unwrap();
            plan.set_link_timing(B_TO_A, 0, 0).unwrap();
            plan.partition(B_TO_A, 13, 14).unwrap();
            plan.partition(A_TO_B, 18, 25).unwrap();

            // A shared-jitter duplicate crosses the window edge and only the
            // second observation is dropped. Also pin both extreme ticks.
            plan.send_with_duplicate(12, B_TO_A, 10_000, 1).unwrap();
            plan.send(0, B_TO_A, 10_001).unwrap();
            plan.send(u64::MAX, B_TO_A, 10_002).unwrap();
            for message in 0..48 {
                let at = (message * 17) % 38;
                let direction = if message % 3 == 0 { B_TO_A } else { A_TO_B };
                if message % 4 == 0 {
                    plan.send_with_duplicate(at, direction, message, message % 5)
                        .unwrap();
                } else {
                    plan.send(at, direction, message).unwrap();
                }
            }

            let mut stitched = Vec::new();
            for (first, last) in [(0, 0), (1, 12), (13, 27), (28, 48), (49, u64::MAX)] {
                stitched.extend(plan.fork().trace_between(first, last).unwrap());
            }
            assert_eq!(stitched.len(), 64);
            let boundary = stitched
                .iter()
                .filter(|event| event.message_id == 10_000)
                .map(|event| (event.arrival, event.sequence, event.outcome))
                .collect::<Vec<_>>();
            assert_eq!(
                boundary,
                [(12, 0, Outcome::Delivered), (13, 1, Outcome::Partitioned)]
            );
            assert_eq!(stitched, plan.trace(), "seed {seed}");
        }
    }

    #[test]
    fn staged_delivery_is_only_durable_if_a_retry_survives_the_partition() {
        use super::journal::{JournalError, VirtualJournal};

        fn run(plan: Plan) -> Vec<u64> {
            let mut journal = VirtualJournal::default();
            for event in plan.trace() {
                if event.outcome == Outcome::Partitioned {
                    continue;
                }
                let payload = event.message_id.to_le_bytes();
                if event.sequence == 0 {
                    journal.stage(&payload).unwrap();
                    journal.crash();
                    journal.reopen();
                    assert_eq!(
                        journal.commit(),
                        Err(JournalError::NothingStaged),
                        "a crashed staged delivery survived without a retry",
                    );
                } else {
                    journal.stage(&payload).unwrap();
                    journal.commit().unwrap();
                }
            }
            journal.crash();
            journal.reopen();
            journal
                .committed()
                .unwrap()
                .iter()
                .map(|bytes| u64::from_le_bytes(bytes.as_slice().try_into().unwrap()))
                .collect()
        }

        let mut healed = Plan::new(1, 0, 0).unwrap();
        healed.send_with_duplicate(1, A_TO_B, 10, 4).unwrap();
        healed.send(6, A_TO_B, 20).unwrap();
        let mut partitioned = healed.fork();
        partitioned.partition(A_TO_B, 5, 6).unwrap();

        assert_eq!(run(healed), vec![10, 20]);
        assert_eq!(run(partitioned), vec![20]);
    }

    #[test]
    fn fork_repeats_the_queued_prefix_and_next_jitter_draw() {
        let mut original = Plan::new(123, 2, 15).unwrap();
        original.set_link_timing(A_TO_B, 7, 31).unwrap();
        original.partition(A_TO_B, 0, 64).unwrap();
        original.send_with_duplicate(0, A_TO_B, 10, 2).unwrap();
        let mut branch = original.fork();

        original.send(80, B_TO_A, 20).unwrap();
        branch.send(80, B_TO_A, 20).unwrap();
        let expected = original.trace();
        assert_eq!(expected.len(), 3);
        assert_eq!(expected[0].outcome, Outcome::Partitioned);
        assert_eq!(expected[1].outcome, Outcome::Partitioned);
        assert_eq!(branch.trace(), expected, "fork lost its seeded schedule");
    }

    #[test]
    fn fork_edits_stay_local_to_its_branch() {
        let mut original = Plan::new(123, 2, 0).unwrap();
        original.send(0, A_TO_B, 10).unwrap();
        let mut branch = original.fork();
        branch.set_link_timing(B_TO_A, 1, 0).unwrap();
        branch.partition(B_TO_A, 40, 44).unwrap();

        branch.send(40, B_TO_A, 20).unwrap();
        original.send(40, B_TO_A, 20).unwrap();
        let baseline = original.trace();
        let changed = branch.trace();
        assert_eq!(changed[0], baseline[0]);
        assert_eq!(
            (baseline[1].arrival, baseline[1].outcome),
            (42, Outcome::Delivered)
        );
        assert_eq!(
            (changed[1].arrival, changed[1].outcome),
            (41, Outcome::Partitioned)
        );
    }

    #[test]
    fn duplicate_can_arrive_after_original_partition_boundary() {
        let mut plan = Plan::new(0, 2, 0).unwrap();
        plan.partition(A_TO_B, 6, 9).unwrap();
        plan.send_with_duplicate(4, A_TO_B, 1, 3).unwrap();
        plan.send(4, B_TO_A, 2).unwrap();
        assert_eq!(
            plan.trace()
                .into_iter()
                .map(|event| (event.arrival, event.message_id, event.outcome))
                .collect::<Vec<_>>(),
            vec![
                (6, 1, Outcome::Partitioned),
                (6, 2, Outcome::Delivered),
                (9, 1, Outcome::Delivered)
            ],
        );
    }

    #[test]
    fn tied_duplicate_keeps_order_and_does_not_consume_second_jitter_sample() {
        let mut repeated = Plan::new(42, 0, 31).unwrap();
        repeated.send_with_duplicate(0, A_TO_B, 1, 0).unwrap();
        repeated.send(50, A_TO_B, 2).unwrap();
        let mut ordinary = Plan::new(42, 0, 31).unwrap();
        ordinary.send(0, A_TO_B, 1).unwrap();
        ordinary.send(50, A_TO_B, 2).unwrap();
        let got = repeated.trace();
        let ordinary = ordinary.trace();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], ordinary[0]);
        assert_eq!(
            got[1],
            Observation {
                sequence: 1,
                ..got[0]
            }
        );
        assert_eq!(
            got[2],
            Observation {
                sequence: 2,
                ..ordinary[1]
            }
        );
    }

    #[test]
    fn refused_duplicate_does_not_change_rng_or_use_the_last_slot() {
        let mut actual = Plan::new(17, 1, 3).unwrap();
        let mut expected = Plan::new(17, 1, 3).unwrap();
        assert_eq!(
            actual.send_with_duplicate(u64::MAX - 4, A_TO_B, 99, 1),
            Err(PlanError::DeadlineOverflow)
        );
        for id in 0..(MAX_EVENTS - 1) {
            actual.send(1, A_TO_B, id as u64).unwrap();
            expected.send(1, A_TO_B, id as u64).unwrap();
        }
        assert_eq!(
            actual.send_with_duplicate(1, A_TO_B, 4, 0),
            Err(PlanError::TooManyEvents)
        );
        actual.send(1, A_TO_B, 5).unwrap();
        expected.send(1, A_TO_B, 5).unwrap();
        assert_eq!(actual.trace(), expected.trace());
    }

    #[test]
    fn partition_is_directional_and_heals_at_its_end() {
        let mut plan = Plan::new(0, 2, 0).unwrap();
        plan.partition(A_TO_B, 5, 8).unwrap();
        plan.send(6, A_TO_B, 11).unwrap();
        plan.send(3, A_TO_B, 22).unwrap();
        plan.send(3, B_TO_A, 33).unwrap();
        plan.send(5, A_TO_B, 44).unwrap();
        let trace: Vec<_> = plan
            .trace()
            .into_iter()
            .map(|e| (e.message_id, e.arrival, e.outcome))
            .collect();
        assert_eq!(
            trace,
            vec![
                (22, 5, Outcome::Partitioned),
                (33, 5, Outcome::Delivered),
                (44, 7, Outcome::Partitioned),
                (11, 8, Outcome::Delivered)
            ]
        );
    }

    #[test]
    fn seeded_jitter_and_ties_are_reproducible() {
        fn run(seed: u64) -> Vec<Observation> {
            let mut plan = Plan::new(seed, 1, 15).unwrap();
            for id in 0..64 {
                plan.send(7, A_TO_B, id).unwrap();
            }
            plan.trace()
        }
        let trace = run(84);
        assert_eq!(trace, run(84));
        assert_ne!(trace, run(85));
        assert!(trace.iter().all(|event| (8..=23).contains(&event.arrival)));
        assert!(trace.windows(2).all(|pair| {
            (pair[0].arrival, pair[0].sequence) < (pair[1].arrival, pair[1].sequence)
        }));
    }

    #[test]
    fn directed_timing_changes_only_subsequent_sends() {
        let mut plan = Plan::new(1, 2, 0).unwrap();
        plan.set_link_timing(A_TO_B, 8, 0).unwrap();
        plan.partition(A_TO_B, 9, 11).unwrap();
        plan.send(1, A_TO_B, 1).unwrap();
        plan.send(1, B_TO_A, 2).unwrap();
        plan.set_link_timing(A_TO_B, 1, 0).unwrap();
        plan.send(1, A_TO_B, 3).unwrap();
        let trace: Vec<_> = plan
            .trace()
            .into_iter()
            .map(|event| (event.message_id, event.arrival, event.outcome))
            .collect();
        assert_eq!(
            trace,
            vec![
                (3, 2, Outcome::Delivered),
                (2, 3, Outcome::Delivered),
                (1, 9, Outcome::Partitioned),
            ]
        );
    }

    #[test]
    fn link_jitter_replays_and_refused_updates_preserve_the_schedule() {
        fn run(reject: bool) -> Vec<Observation> {
            let mut plan = Plan::new(17, 2, 0).unwrap();
            plan.set_link_timing(A_TO_B, 7, 3).unwrap();
            if reject {
                assert_eq!(
                    plan.set_link_timing(A_TO_B, 0, MAX_JITTER + 1),
                    Err(PlanError::JitterTooLarge)
                );
                assert_eq!(
                    plan.set_link_timing(Direction { from: 1, to: 1 }, 0, 0),
                    Err(PlanError::InvalidLink)
                );
            }
            for id in 0..12 {
                plan.send(2, A_TO_B, id).unwrap();
                plan.send(2, B_TO_A, id + 12).unwrap();
            }
            plan.trace()
        }
        let trace = run(true);
        assert_eq!(trace, run(false));
        assert!(
            trace
                .iter()
                .filter(|e| e.direction == A_TO_B)
                .all(|e| (9..=12).contains(&e.arrival))
        );
        assert!(trace.iter().any(|e| e.direction == A_TO_B && e.arrival > 9));
        assert!(
            trace
                .iter()
                .filter(|e| e.direction == B_TO_A)
                .all(|e| e.arrival == 4)
        );
    }

    #[test]
    fn clearing_timing_restores_default_only_for_future_sends() {
        let mut plan = Plan::new(0, 1, 0).unwrap();
        let forward = Direction { from: 1, to: 2 };
        let reverse = Direction { from: 2, to: 1 };
        plan.set_link_timing(forward, 9, 0).unwrap();
        plan.set_link_timing(reverse, 4, 0).unwrap();
        for from in 0..(MAX_LINK_TIMINGS - 2) as u16 {
            plan.set_link_timing(Direction { from, to: 999 }, 5, 0)
                .unwrap();
        }
        let extra = Direction { from: 600, to: 999 };
        assert_eq!(
            plan.set_link_timing(extra, 2, 0),
            Err(PlanError::TooManyLinkTimings)
        );
        plan.send(0, forward, 1).unwrap();
        assert!(plan.clear_link_timing(forward));
        assert!(!plan.clear_link_timing(forward));
        plan.set_link_timing(extra, 2, 0).unwrap();
        plan.send(0, forward, 2).unwrap();
        plan.send(0, reverse, 3).unwrap();
        plan.send(0, extra, 4).unwrap();
        assert_eq!(
            plan.trace()
                .iter()
                .map(|event| (event.message_id, event.arrival))
                .collect::<Vec<_>>(),
            [(2, 1), (4, 2), (3, 4), (1, 9)]
        );
    }

    #[test]
    fn removing_one_exact_outage_preserves_overlaps_reverse_and_fork() {
        let mut baseline = Plan::new(3, 0, 0).unwrap();
        baseline.partition(A_TO_B, 4, 10).unwrap();
        baseline.partition(A_TO_B, 4, 10).unwrap();
        baseline.partition(A_TO_B, 8, 12).unwrap();
        baseline.partition(B_TO_A, 4, 10).unwrap();
        let unrelated = Direction { from: 3, to: 4 };
        for _ in 4..MAX_PARTITIONS {
            baseline.partition(unrelated, 20, 21).unwrap();
        }
        baseline.send(5, A_TO_B, 1).unwrap();
        baseline.send(5, B_TO_A, 2).unwrap();
        baseline.send(8, A_TO_B, 3).unwrap();
        baseline.send(12, A_TO_B, 4).unwrap();

        let mut edited = baseline.fork();
        assert!(!edited.remove_partition(A_TO_B, 4, 9));
        assert_eq!(
            edited.partition(unrelated, 30, 31),
            Err(PlanError::TooManyPartitions)
        );
        assert!(edited.remove_partition(A_TO_B, 4, 10));
        assert_eq!(
            edited.observe_between(5, 5).unwrap()[0].outcome,
            Outcome::Partitioned
        );
        edited.partition(unrelated, 30, 31).unwrap();
        assert_eq!(
            edited.partition(unrelated, 31, 32),
            Err(PlanError::TooManyPartitions)
        );
        assert!(edited.remove_partition(A_TO_B, 4, 10));
        assert!(!edited.remove_partition(A_TO_B, 4, 10));

        let original = baseline.trace();
        let result = edited.trace();
        let schedule = |trace: &[Observation]| {
            trace
                .iter()
                .map(|event| (event.arrival, event.sequence, event.message_id))
                .collect::<Vec<_>>()
        };
        assert_eq!(schedule(&result), schedule(&original));
        assert_eq!(original[0].outcome, Outcome::Partitioned);
        assert_eq!(
            result.iter().map(|event| event.outcome).collect::<Vec<_>>(),
            [
                Outcome::Delivered,
                Outcome::Partitioned,
                Outcome::Partitioned,
                Outcome::Delivered
            ]
        );
    }

    #[test]
    fn replacing_link_timing_does_not_consume_capacity() {
        let mut plan = Plan::new(0, 1, 0).unwrap();
        for from in 0..MAX_LINK_TIMINGS as u16 {
            plan.set_link_timing(Direction { from, to: 999 }, 5, 0)
                .unwrap();
        }
        let extra = Direction {
            from: MAX_LINK_TIMINGS as u16,
            to: 999,
        };
        assert_eq!(
            plan.set_link_timing(extra, 50, 0),
            Err(PlanError::TooManyLinkTimings)
        );
        let replaced = Direction { from: 0, to: 999 };
        plan.set_link_timing(replaced, 2, 0).unwrap();
        plan.send(0, extra, 1).unwrap();
        plan.send(0, replaced, 2).unwrap();
        assert_eq!(
            plan.trace().iter().map(|e| e.arrival).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[test]
    fn tiny_plans_are_bounded_and_overflow_is_nonmutating() {
        assert!(matches!(
            Plan::new(1, 0, MAX_JITTER + 1),
            Err(PlanError::JitterTooLarge)
        ));
        let mut plan = Plan::new(42, 2, 3).unwrap();
        assert_eq!(
            plan.send(u64::MAX - 2, A_TO_B, 0),
            Err(PlanError::DeadlineOverflow)
        );
        assert_eq!(
            plan.partition(A_TO_B, 8, 8),
            Err(PlanError::InvalidPartition)
        );
        for _ in 0..MAX_PARTITIONS {
            plan.partition(A_TO_B, 5, 8).unwrap();
        }
        assert_eq!(
            plan.partition(A_TO_B, 5, 8),
            Err(PlanError::TooManyPartitions)
        );
        for id in 0..MAX_EVENTS {
            plan.send(0, A_TO_B, id as u64).unwrap();
        }
        assert_eq!(plan.send(0, A_TO_B, 0), Err(PlanError::TooManyEvents));
        assert_eq!(plan.trace().len(), MAX_EVENTS);
    }

    #[test]
    fn test_rejected_entries_do_not_shift_a_seeded_schedule() {
        fn run(with_rejected_entries: bool) -> Vec<Observation> {
            let mut plan = Plan::new(7, 2, 7).unwrap();
            plan.send(1, A_TO_B, 1).unwrap();
            if with_rejected_entries {
                assert_eq!(
                    plan.send(u64::MAX - 2, A_TO_B, 99),
                    Err(PlanError::DeadlineOverflow),
                );
                assert_eq!(
                    plan.partition(B_TO_A, 12, 11),
                    Err(PlanError::InvalidPartition),
                );
            }
            plan.send(2, B_TO_A, 2).unwrap();
            plan.send(4, A_TO_B, 3).unwrap();
            plan.trace()
        }

        let expected = run(false);
        assert_eq!(expected.len(), 3);
        assert_eq!(run(true), expected);
    }

    #[test]
    fn test_overlapping_outages_heal_at_the_last_boundary_per_direction() {
        let mut plan = Plan::new(0, 0, 0).unwrap();
        plan.partition(A_TO_B, 4, 8).unwrap();
        plan.partition(A_TO_B, 6, 10).unwrap();
        plan.partition(B_TO_A, 8, 9).unwrap();

        for tick in 3..=10 {
            plan.send(tick, A_TO_B, tick).unwrap();
            plan.send(tick, B_TO_A, tick).unwrap();
        }
        let trace = plan.trace();
        assert_eq!(trace.len(), 16);
        let routes: Vec<_> = trace
            .chunks_exact(2)
            .map(|both| {
                assert_eq!(both[0].arrival, both[1].arrival);
                assert_eq!(both[0].direction, A_TO_B);
                assert_eq!(both[1].direction, B_TO_A);
                (both[0].arrival, both[0].outcome, both[1].outcome)
            })
            .collect();
        use Outcome::{Delivered, Partitioned};
        assert_eq!(
            routes,
            [
                (3, Delivered, Delivered),
                (4, Partitioned, Delivered),
                (5, Partitioned, Delivered),
                (6, Partitioned, Delivered),
                (7, Partitioned, Delivered),
                (8, Partitioned, Partitioned),
                (9, Partitioned, Delivered),
                (10, Delivered, Delivered),
            ]
        );
    }

    #[test]
    fn link_and_journal_replay_preserves_only_committed_prefix() {
        type Snapshot = (u64, u64, Outcome, Vec<Vec<u8>>);

        fn replay() -> Vec<Snapshot> {
            let mut plan = Plan::new(0, 2, 0).unwrap();
            plan.partition(A_TO_B, 4, 8).unwrap();
            plan.send(0, A_TO_B, 1).unwrap(); // Durable before the interruption.
            plan.send(1, A_TO_B, 2).unwrap(); // Delivered, but receiver crashes before commit.
            plan.send(2, A_TO_B, 2).unwrap(); // Retry arrives during the outage.
            plan.send(6, A_TO_B, 2).unwrap(); // Retry arrives exactly as the link recovers.

            let mut receiver = journal::VirtualJournal::default();
            let mut trace = Vec::new();
            for event in plan.trace() {
                if event.outcome == Outcome::Delivered {
                    receiver.stage(&event.message_id.to_le_bytes()).unwrap();
                    if event.sequence == 1 {
                        receiver.crash();
                        assert_eq!(receiver.committed(), Err(journal::JournalError::Offline));
                        receiver.reopen();
                        assert_eq!(receiver.commit(), Err(journal::JournalError::NothingStaged));
                    } else {
                        receiver.commit().unwrap();
                    }
                }
                trace.push((
                    event.arrival,
                    event.message_id,
                    event.outcome,
                    receiver.committed().unwrap().to_vec(),
                ));
            }
            trace
        }

        let first = 1_u64.to_le_bytes().to_vec();
        let second = 2_u64.to_le_bytes().to_vec();
        let expected = vec![
            (2, 1, Outcome::Delivered, vec![first.clone()]),
            (3, 2, Outcome::Delivered, vec![first.clone()]),
            (4, 2, Outcome::Partitioned, vec![first.clone()]),
            (8, 2, Outcome::Delivered, vec![first, second]),
        ];
        assert_eq!(replay(), expected);
        assert_eq!(replay(), expected);
    }

    #[test]
    fn batch_retry_at_healing_exposes_both_records_together() {
        use super::journal::{JournalError, VirtualJournal};

        let mut plan = Plan::new(7, 2, 0).unwrap();
        plan.partition(A_TO_B, 4, 8).unwrap();
        plan.send(1, A_TO_B, 42).unwrap();
        plan.send(2, A_TO_B, 42).unwrap();
        plan.send(6, A_TO_B, 42).unwrap();

        let mut receiver = VirtualJournal::default();
        receiver.stage(b"baseline").unwrap();
        assert_eq!(receiver.commit(), Ok(0));
        let batch: &[&[u8]] = &[b"left", b"right"];
        let baseline = vec![b"baseline".to_vec()];
        let final_records = vec![b"baseline".to_vec(), b"left".to_vec(), b"right".to_vec()];
        let mut observed = Vec::new();

        for event in plan.trace() {
            assert_eq!(event.message_id, 42);
            match (event.arrival, event.outcome) {
                (3, Outcome::Delivered) => {
                    receiver.stage_batch(batch).unwrap();
                    assert_eq!(receiver.committed().unwrap(), baseline.as_slice());
                    receiver.crash();
                    assert_eq!(receiver.committed(), Err(JournalError::Offline));
                    receiver.reopen();
                    assert_eq!(receiver.commit_batch(), Err(JournalError::NothingStaged));
                }
                (4, Outcome::Partitioned) => {}
                (8, Outcome::Delivered) => {
                    receiver.stage_batch(batch).unwrap();
                    assert_eq!(receiver.committed().unwrap(), baseline.as_slice());
                    assert_eq!(receiver.commit_batch(), Ok(1..3));
                }
                other => panic!("unexpected retry event: {other:?}"),
            }
            observed.push(receiver.committed().unwrap().to_vec());
        }

        assert_eq!(
            observed,
            vec![baseline.clone(), baseline, final_records.clone()]
        );
        receiver.crash();
        receiver.reopen();
        assert_eq!(receiver.committed().unwrap(), final_records.as_slice());
    }
}
