//! Spec-derived test table: Multi-provider Swarm Retrieval Scheduler (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/swarm.rs` (#2261).
//!
//! - `CHUNK_GROUP_BYTES` is 16 KiB and `MAX_SOURCES` is 4.
//! - `Scheduler::assignments` assigns wanted chunk groups rarest-first, disjoint
//!   across holders, coalescing adjacent ranges per holder, and capping active
//!   concurrent sources at `MAX_SOURCES`.
//! - When every remaining wanted group is already in flight, `assignments`
//!   enters endgame and duplicates trailing ranges onto another capable holder.
//! - `Scheduler::apply` handles `Verified` (marks done, appends provenance),
//!   `BadGroup` (requeues, deprioritises holder), and `Missing` (shrinks known
//!   ranges or records negative knowledge for `HeldRanges::Unknown`, requeues).
//! - `Scheduler::uncovered` reports the explicit byte range of wanted groups no
//!   holder can serve (distinct nobody-home signal).
//!
//! Coverage statement: covers `CHUNK_GROUP_BYTES`, `MAX_SOURCES`, `ByteRange`,
//! `Assignment`, `SchedEvent`, and `Scheduler::{new, uncovered, is_complete,
//! assignments, apply}`. Does not cover network transport or iroh-blobs I/O.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{ByteRange, CHUNK_GROUP_BYTES, MAX_SOURCES, SchedEvent, Scheduler};

#[test]
fn constants_and_empty_blob_complete_immediately() {
    assert_eq!(CHUNK_GROUP_BYTES, 16 * 1024);
    assert_eq!(MAX_SOURCES, 4);

    let mut sched = Scheduler::new(0, vec![("h0".to_owned(), HeldRanges::Complete)]);
    assert!(sched.is_complete());
    assert_eq!(sched.uncovered(), None);
    assert!(sched.assignments().is_empty());
}

#[test]
fn assignments_cap_at_max_sources_and_stay_disjoint() {
    let blob_size = 8 * CHUNK_GROUP_BYTES;
    let holders = (0..6)
        .map(|i| (format!("h{i}"), HeldRanges::Complete))
        .collect();
    let mut sched = Scheduler::new(blob_size, holders);

    let assignments = sched.assignments();
    assert!(assignments.len() <= MAX_SOURCES);
    assert_eq!(assignments.len(), MAX_SOURCES);

    // Every byte of the blob is covered once with no overlaps across holders.
    let mut all_ranges: Vec<ByteRange> = assignments
        .iter()
        .flat_map(|a| a.ranges.iter().copied())
        .collect();
    all_ranges.sort();
    let mut cursor = 0u64;
    for r in all_ranges {
        assert_eq!(r.start, cursor);
        assert!(r.end > r.start);
        cursor = r.end;
    }
    assert_eq!(cursor, blob_size);
}

#[test]
fn rarest_first_tail_range_and_uncovered_reporting() {
    let g = CHUNK_GROUP_BYTES;
    let blob_size = 3 * g + 500;
    // Group 0 held by h0+h1, group 1 held only by h1, group 2 held by nobody, group 3 (tail) by h0.
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("h0".to_owned(), HeldRanges::Ranges(vec![(0, g), (3 * g, blob_size)])),
            ("h1".to_owned(), HeldRanges::Ranges(vec![(0, 2 * g)])),
        ],
    );

    assert_eq!(sched.uncovered(), Some(ByteRange::new(2 * g, 3 * g)));

    let wave = sched.assignments();
    assert!(!wave.is_empty());
    // Verify tail range ends cleanly at blob_size (3*g + 500), not 4*g.
    let h0 = wave.iter().find(|a| a.holder == 0).unwrap();
    assert!(h0.ranges.contains(&ByteRange::new(3 * g, blob_size)));
}

#[test]
fn bad_group_requeues_and_deprioritises_holder() {
    let g = CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        g,
        vec![
            ("bad".to_owned(), HeldRanges::Complete),
            ("good".to_owned(), HeldRanges::Complete),
        ],
    );

    let first = sched.assignments();
    assert_eq!(first.len(), 1);
    let initial_holder = first[0].holder;
    let range = first[0].ranges[0];
    assert_eq!(range, ByteRange::new(0, g));

    // BadGroup drops score to -2 (DEPRIORITISE_AT) and requeues the range.
    sched.apply(&SchedEvent::BadGroup {
        holder: initial_holder,
        range,
    });
    assert!(!sched.is_complete());

    let retry = sched.assignments();
    assert_eq!(retry.len(), 1);
    assert_ne!(retry[0].holder, initial_holder);

    sched.apply(&SchedEvent::Verified {
        holder: retry[0].holder,
        range,
    });
    assert!(sched.is_complete());
    assert_eq!(sched.provenance.len(), 1);
}

#[test]
fn endgame_duplicates_in_flight_and_missing_learns_negative_knowledge() {
    let g = CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        g,
        vec![
            ("opt-a".to_owned(), HeldRanges::Unknown),
            ("opt-b".to_owned(), HeldRanges::Unknown),
        ],
    );
    assert_eq!(sched.uncovered(), None);

    // First wave assigns group 0 to one holder; second call enters endgame and duplicates to the other.
    let w1 = sched.assignments();
    assert_eq!(w1.len(), 1);
    let h_first = w1[0].holder;

    let endgame = sched.assignments();
    assert_eq!(endgame.len(), 1);
    assert_ne!(endgame[0].holder, h_first);
    assert_eq!(endgame[0].ranges, vec![ByteRange::new(0, g)]);

    // If first holder reports Missing, it is excluded; if second also reports Missing, range becomes uncovered.
    sched.apply(&SchedEvent::Missing {
        holder: h_first,
        range: ByteRange::new(0, g),
    });
    let w2 = sched.assignments();
    assert_eq!(w2.len(), 1);
    let h_second = w2[0].holder;
    assert_ne!(h_second, h_first);

    sched.apply(&SchedEvent::Missing {
        holder: h_second,
        range: ByteRange::new(0, g),
    });
    assert_eq!(sched.uncovered(), Some(ByteRange::new(0, g)));
    assert!(!sched.is_complete());
}
