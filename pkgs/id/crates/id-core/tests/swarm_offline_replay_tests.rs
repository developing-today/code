//! Offline-replay verification tests for `id_core::swarm` (#2261, #2050).
//!
//! These deterministic, synchronous tests verify empty and non-aligned blob
//! boundaries, idempotency of replayed `Verified` events, isolation against
//! stale or cross-holder `BadGroup`/`Missing` events, faulty-holder
//! deprioritisation, `Complete` downgrade on gaps, optimistic negative-knowledge
//! tracking, `MAX_SOURCES` enforcement, and endgame duplicate-request completion.

use std::collections::BTreeSet;

use id_core::holders::HeldRanges;
use id_core::swarm::{ByteRange, CHUNK_GROUP_BYTES, MAX_SOURCES, SchedEvent, Scheduler};

fn holder_complete(name: &str) -> (String, HeldRanges) {
    (name.to_owned(), HeldRanges::Complete)
}

fn holder_unknown(name: &str) -> (String, HeldRanges) {
    (name.to_owned(), HeldRanges::Unknown)
}

fn holder_ranges(name: &str, rs: Vec<(u64, u64)>) -> (String, HeldRanges) {
    (name.to_owned(), HeldRanges::Ranges(rs))
}

#[test]
fn offline_replay_empty_blob_and_non_aligned_tail_group_boundaries() {
    assert_eq!(CHUNK_GROUP_BYTES, 16 * 1024);
    assert_eq!(MAX_SOURCES, 4);

    let mut empty = Scheduler::new(0, vec![holder_complete("h0")]);
    assert!(empty.is_complete());
    assert_eq!(empty.uncovered(), None);
    assert!(empty.assignments().is_empty());

    let blob_size = CHUNK_GROUP_BYTES + 123;
    let mut sched = Scheduler::new(blob_size, vec![holder_complete("h0")]);
    assert!(!sched.is_complete());
    assert_eq!(sched.uncovered(), None);

    let plan = sched.assignments();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].holder, 0);
    assert_eq!(plan[0].ranges, vec![ByteRange::new(0, blob_size)]);

    sched.apply(&SchedEvent::Verified {
        holder: 0,
        range: ByteRange::new(0, blob_size),
    });
    assert!(sched.is_complete());
    assert_eq!(sched.uncovered(), None);
    assert_eq!(sched.provenance.len(), 2);
}

#[test]
fn offline_replay_duplicate_verified_events_are_idempotent() {
    let blob_size = 2 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        blob_size,
        vec![holder_complete("alpha"), holder_complete("beta")],
    );

    let plan = sched.assignments();
    assert!(!plan.is_empty());

    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);
    let g1 = ByteRange::new(CHUNK_GROUP_BYTES, blob_size);

    sched.apply(&SchedEvent::Verified {
        holder: 0,
        range: g0,
    });
    assert_eq!(sched.provenance.len(), 1);
    assert!(!sched.is_complete());

    // Replaying Verified from the same or another holder must not duplicate provenance.
    sched.apply(&SchedEvent::Verified {
        holder: 0,
        range: g0,
    });
    sched.apply(&SchedEvent::Verified {
        holder: 1,
        range: g0,
    });
    assert_eq!(sched.provenance.len(), 1);
    assert!(!sched.is_complete());

    sched.apply(&SchedEvent::Verified {
        holder: 1,
        range: g1,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.provenance.len(), 2);
}

#[test]
fn offline_replay_stale_bad_group_and_missing_cannot_revert_done_or_other_holder() {
    let mut sched = Scheduler::new(
        CHUNK_GROUP_BYTES,
        vec![holder_complete("alpha"), holder_complete("beta")],
    );
    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);

    let plan = sched.assignments();
    assert_eq!(plan.len(), 1);
    let assigned_holder = plan[0].holder;
    let other_holder = 1 - assigned_holder;

    // A stale BadGroup from a non-assigned holder must not revert the in-flight assignment.
    sched.apply(&SchedEvent::BadGroup {
        holder: other_holder,
        range: g0,
    });
    assert!(!sched.is_complete());

    // Mark group Done via the assigned holder.
    sched.apply(&SchedEvent::Verified {
        holder: assigned_holder,
        range: g0,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.provenance.len(), 1);

    // Late BadGroup and Missing events for an already-Done group must never revert completion.
    sched.apply(&SchedEvent::BadGroup {
        holder: assigned_holder,
        range: g0,
    });
    sched.apply(&SchedEvent::Missing {
        holder: assigned_holder,
        range: g0,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.uncovered(), None);
    assert!(sched.assignments().is_empty());
}

#[test]
fn offline_replay_bad_group_deprioritises_faulty_holder_and_requeues_elsewhere() {
    let mut sched = Scheduler::new(
        CHUNK_GROUP_BYTES,
        vec![holder_complete("alpha"), holder_complete("beta")],
    );
    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);

    let first = sched.assignments();
    assert_eq!(first.len(), 1);
    let faulty = first[0].holder;
    let healthy = 1 - faulty;

    // One BadGroup drops score to -2 (DEPRIORITISE_AT) and requeues the group.
    sched.apply(&SchedEvent::BadGroup {
        holder: faulty,
        range: g0,
    });
    assert!(!sched.is_complete());

    let retry = sched.assignments();
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].holder, healthy);
    assert_eq!(retry[0].ranges, vec![g0]);

    sched.apply(&SchedEvent::Verified {
        holder: healthy,
        range: g0,
    });
    assert!(sched.is_complete());
}

#[test]
fn offline_replay_complete_holder_missing_downgrades_and_prevents_retry_loop() {
    let blob_size = 3 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(blob_size, vec![holder_complete("solo")]);

    let initial = sched.assignments();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].ranges, vec![ByteRange::new(0, blob_size)]);

    let middle = ByteRange::new(CHUNK_GROUP_BYTES, 2 * CHUNK_GROUP_BYTES);
    sched.apply(&SchedEvent::Missing {
        holder: 0,
        range: middle,
    });

    // Middle group is now explicitly uncovered; solo holder must not be retried on it.
    assert_eq!(sched.uncovered(), Some(middle));
    assert!(sched.assignments().is_empty());

    // Remaining outer groups can still verify cleanly.
    sched.apply(&SchedEvent::Verified {
        holder: 0,
        range: ByteRange::new(0, CHUNK_GROUP_BYTES),
    });
    sched.apply(&SchedEvent::Verified {
        holder: 0,
        range: ByteRange::new(2 * CHUNK_GROUP_BYTES, blob_size),
    });
    assert!(!sched.is_complete());
    assert_eq!(sched.uncovered(), Some(middle));
    assert_eq!(sched.provenance.len(), 2);
}

#[test]
fn offline_replay_optimistic_unknown_holder_learns_negative_knowledge_only() {
    let blob_size = 2 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        blob_size,
        vec![holder_unknown("opt-a"), holder_unknown("opt-b")],
    );
    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);

    assert_eq!(sched.uncovered(), None);
    let initial = sched.assignments();
    assert!(!initial.is_empty());

    let g0_holder = initial
        .iter()
        .find(|a| a.ranges.iter().any(|r| r.start == 0))
        .map_or(0, |a| a.holder);
    let other = 1 - g0_holder;

    sched.apply(&SchedEvent::Missing {
        holder: g0_holder,
        range: g0,
    });
    // Still potentially covered by `other`.
    assert_eq!(sched.uncovered(), None);

    let next = sched.assignments();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].holder, other);
    assert_eq!(next[0].ranges, vec![g0]);

    sched.apply(&SchedEvent::Missing {
        holder: other,
        range: g0,
    });
    // Both optimistic holders excluded group 0: nobody-home now fires.
    assert_eq!(sched.uncovered(), Some(g0));
    assert!(sched.assignments().is_empty());
}

#[test]
fn offline_replay_known_beats_unknown_and_max_sources_cap_holds() {
    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);
    let mut known_vs_unknown = Scheduler::new(
        CHUNK_GROUP_BYTES,
        vec![
            holder_unknown("opt"),
            holder_ranges("known", vec![(0, CHUNK_GROUP_BYTES)]),
        ],
    );
    let pref = known_vs_unknown.assignments();
    assert_eq!(pref.len(), 1);
    assert_eq!(pref[0].holder, 1);
    assert_eq!(pref[0].ranges, vec![g0]);

    let blob_size = 6 * CHUNK_GROUP_BYTES;
    let holders = vec![
        holder_complete("h0"),
        holder_complete("h1"),
        holder_complete("h2"),
        holder_complete("h3"),
        holder_complete("h4"),
        holder_complete("h5"),
    ];
    let mut capped = Scheduler::new(blob_size, holders);
    let plan = capped.assignments();

    let distinct_holders: BTreeSet<usize> = plan.iter().map(|a| a.holder).collect();
    assert!(distinct_holders.len() <= MAX_SOURCES);

    let mut covered_bytes = 0_u64;
    for assignment in &plan {
        for range in &assignment.ranges {
            assert_eq!(range.start % CHUNK_GROUP_BYTES, 0);
            assert!(range.end > range.start);
            assert!(range.end <= blob_size);
            covered_bytes += range.end - range.start;
        }
    }
    assert_eq!(covered_bytes, blob_size);
}

#[test]
fn offline_replay_endgame_duplicates_in_flight_and_first_verified_wins() {
    let mut sched = Scheduler::new(
        CHUNK_GROUP_BYTES,
        vec![holder_complete("slow"), holder_complete("fast")],
    );
    let g0 = ByteRange::new(0, CHUNK_GROUP_BYTES);

    let first = sched.assignments();
    assert_eq!(first.len(), 1);
    let primary = first[0].holder;
    let backup = 1 - primary;

    // All wanted groups are in flight: next assignments call must trigger endgame duplication.
    let endgame = sched.assignments();
    assert_eq!(endgame.len(), 1);
    assert_eq!(endgame[0].holder, backup);
    assert_eq!(endgame[0].ranges, vec![g0]);

    // Backup holder finishes first.
    sched.apply(&SchedEvent::Verified {
        holder: backup,
        range: g0,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.provenance.len(), 1);

    // Late arrival from primary holder does not duplicate provenance or undo completion.
    sched.apply(&SchedEvent::Verified {
        holder: primary,
        range: g0,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.provenance.len(), 1);
}
