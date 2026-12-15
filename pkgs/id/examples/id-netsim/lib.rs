//! First, isolated slice of ID network simulation (#22018).
//! Logic-only integer ticks with directed loss windows, fixed latency and
//! seeded jitter. The separate journal model simulates atomic append recovery.
//! Neither model opens sockets, touches disk nor runs a real ID peer.

pub mod journal;

const MAX_EVENTS: usize = 4096;
const MAX_PARTITIONS: usize = 128;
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
    DeadlineOverflow,
}

struct Partition {
    direction: Direction,
    start: u64,
    end: u64,
}

pub struct Plan {
    rng: u64,
    latency: u64,
    jitter: u64,
    partitions: Vec<Partition>,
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
            pending: Vec::new(),
        })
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

    pub fn send(
        &mut self,
        at: u64,
        direction: Direction,
        message_id: u64,
    ) -> Result<(), PlanError> {
        if self.pending.len() == MAX_EVENTS {
            return Err(PlanError::TooManyEvents);
        }
        let base = at
            .checked_add(self.latency)
            .ok_or(PlanError::DeadlineOverflow)?;
        base.checked_add(self.jitter)
            .ok_or(PlanError::DeadlineOverflow)?;
        // SplitMix64 keeps replay independent of platform RNGs or hashing seeds.
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.rng;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let randomized_delay = (value ^ (value >> 31)) % (self.jitter + 1);
        self.pending.push(Observation {
            arrival: base + randomized_delay,
            sequence: self.pending.len(),
            direction,
            message_id,
            outcome: Outcome::Delivered,
        });
        Ok(())
    }

    /// Stable (arrival tick, insertion sequence) order. Loss does not enqueue a retry.
    pub fn trace(mut self) -> Vec<Observation> {
        self.pending
            .sort_unstable_by_key(|event| (event.arrival, event.sequence));
        for event in &mut self.pending {
            if self.partitions.iter().any(|window| {
                window.direction == event.direction
                    && window.start <= event.arrival
                    && event.arrival < window.end
            }) {
                event.outcome = Outcome::Partitioned;
            }
        }
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_TO_B: Direction = Direction { from: 1, to: 2 };
    const B_TO_A: Direction = Direction { from: 2, to: 1 };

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
}
