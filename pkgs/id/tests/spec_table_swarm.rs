#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::swarm`.
//!
//! Covers `CHUNK_GROUP_BYTES`, `MAX_SOURCES`, `ByteRange`, and `Scheduler`
//! lifecycle: uncovered detection, multi-holder disjoint assignment capping,
//! verified completion and provenance, `BadGroup` requeue/deprioritization,
//! and `Missing` negative knowledge updates.

use std::collections::BTreeSet;

use id_core::holders::HeldRanges;
use id_core::swarm::{
    ByteRange, CHUNK_GROUP_BYTES, MAX_SOURCES, SchedEvent, Scheduler,
};

#[test]
fn table_swarm_constants_and_empty_blob_completion() {
    assert_eq!(CHUNK_GROUP_BYTES, 16 * 1024);
    assert_eq!(MAX_SOURCES, 4);

    let mut empty = Scheduler::new(0, vec![]);
    assert!(empty.is_complete());
    assert_eq!(empty.uncovered(), None);
    assert!(empty.assignments().is_empty());
}

#[test]
fn table_uncovered_detection_with_known_and_optimistic_holders() {
    let size = CHUNK_GROUP_BYTES * 3;

    // Known holder only covers first group -> groups 1..3 are uncovered.
    let partial = Scheduler::new(
        size,
        vec![(
            "h0".to_owned(),
            HeldRanges::Ranges(vec![(0, CHUNK_GROUP_BYTES)]),
        )],
    );
    assert_eq!(
        partial.uncovered(),
        Some(ByteRange::new(CHUNK_GROUP_BYTES, size))
    );

    // Adding an optimistic Unknown holder covers remaining groups until Missing is reported.
    let mut optimistic = Scheduler::new(
        size,
        vec![
            (
                "h0".to_owned(),
                HeldRanges::Ranges(vec![(0, CHUNK_GROUP_BYTES)]),
            ),
            ("h1".to_owned(), HeldRanges::Unknown),
        ],
    );
    assert_eq!(optimistic.uncovered(), None);

    // Reporting Missing on group 2 from h1 makes group 2 uncovered.
    optimistic.apply(&SchedEvent::Missing {
        holder: 1,
        range: ByteRange::new(CHUNK_GROUP_BYTES * 2, size),
    });
    assert_eq!(
        optimistic.uncovered(),
        Some(ByteRange::new(CHUNK_GROUP_BYTES * 2, size))
    );
}

#[test]
fn table_multi_holder_assignment_cap_disjointness_and_completion() {
    let size = CHUNK_GROUP_BYTES * 6 + 500;
    let holders: Vec<(String, HeldRanges)> = (0..6)
        .map(|i| (format!("holder-{i}"), HeldRanges::Complete))
        .collect();
    let mut sched = Scheduler::new(size, holders);

    let first_wave = sched.assignments();
    assert!(!first_wave.is_empty());
    assert!(
        first_wave.len() <= MAX_SOURCES,
        "active holders must not exceed MAX_SOURCES"
    );

    // Verify assigned ranges across holders are pairwise disjoint.
    let mut seen_starts = BTreeSet::new();
    for assignment in &first_wave {
        for range in &assignment.ranges {
            assert!(range.start < range.end);
            assert!(
                seen_starts.insert(range.start),
                "duplicate range start {:?}",
                range
            );
        }
    }

    // Drive scheduler to completion by verifying every assigned range.
    let mut steps = 0usize;
    let mut wave = first_wave;
    while !sched.is_complete() {
        steps += 1;
        assert!(steps <= 16, "scheduler should complete in bounded waves");
        for assignment in &wave {
            for &range in &assignment.ranges {
                sched.apply(&SchedEvent::Verified {
                    holder: assignment.holder,
                    range,
                });
            }
        }
        wave = sched.assignments();
    }

    assert!(sched.is_complete());
    assert_eq!(sched.uncovered(), None);
    assert!(!sched.provenance.is_empty());
}

#[test]
fn table_bad_group_requeues_and_deprioritizes_faulty_holder() {
    let size = CHUNK_GROUP_BYTES * 2;
    let mut sched = Scheduler::new(
        size,
        vec![
            ("bad-peer".to_owned(), HeldRanges::Complete),
            ("good-peer".to_owned(), HeldRanges::Complete),
        ],
    );

    // Report repeated BadGroup from holder 0 to drop its score to DEPRIORITISE_AT.
    let r0 = ByteRange::new(0, CHUNK_GROUP_BYTES);
    let r1 = ByteRange::new(CHUNK_GROUP_BYTES, size);
    let _ = sched.assignments();
    sched.apply(&SchedEvent::BadGroup {
        holder: 0,
        range: r0,
    });
    sched.apply(&SchedEvent::BadGroup {
        holder: 0,
        range: r1,
    });

    // Next wave should assign remaining work to holder 1 (good-peer).
    let next = sched.assignments();
    assert!(
        next.iter().any(|a| a.holder == 1),
        "good-peer should receive work after bad-peer is deprioritized"
    );
    for assignment in &next {
        for &range in &assignment.ranges {
            sched.apply(&SchedEvent::Verified {
                holder: assignment.holder,
                range,
            });
        }
    }
    while !sched.is_complete() {
        let more = sched.assignments();
        assert!(!more.is_empty());
        for assignment in &more {
            for &range in &assignment.ranges {
                sched.apply(&SchedEvent::Verified {
                    holder: assignment.holder,
                    range,
                });
            }
        }
    }
    assert!(sched.is_complete());
}
