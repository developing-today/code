//! Spec-derived test table: Swarm Fetch-Loop Driver (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/swarm_fetch.rs` (#2261).
//!
//! - `CHUNK_BYTES` is 1024 bytes (16 chunks per `CHUNK_GROUP_BYTES`).
//! - `byte_range_to_chunks` maps a half-open `ByteRange` to `(first_chunk,
//!   one_past_last_chunk)`, mapping empty ranges to `(first, first)` and
//!   rounding unaligned end offsets upward via `div_ceil`.
//! - `drive_to_completion` and `drive_with_accounting` feed `FetchOutcome`
//!   (`Verified`, `BadGroup`, `Unavailable`) back into `Scheduler::apply`,
//!   stopping on completion, `uncovered()`, or empty assignments.
//! - `DriveStats::duplicated_bytes` equals `seen_bytes.saturating_sub(blob_size)`.
//!
//! Coverage statement: covers `CHUNK_BYTES`, `FetchOutcome`, `DriveStats`,
//! `byte_range_to_chunks`, `drive_to_completion`, and `drive_with_accounting`.
//! Does not cover live QUIC or iroh-blobs transport.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{ByteRange, CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{
    CHUNK_BYTES, FetchOutcome, byte_range_to_chunks, drive_to_completion, drive_with_accounting,
};

#[test]
fn byte_range_to_chunks_handles_empty_aligned_and_tail_ranges() {
    assert_eq!(CHUNK_BYTES, 1024);
    assert_eq!(CHUNK_GROUP_BYTES / CHUNK_BYTES, 16);

    let cases = [
        (ByteRange::new(0, 0), (0, 0)),
        (ByteRange::new(4096, 4096), (4, 4)),
        (ByteRange::new(0, 1), (0, 1)),
        (ByteRange::new(0, 1024), (0, 1)),
        (ByteRange::new(0, 1025), (0, 2)),
        (ByteRange::new(0, CHUNK_GROUP_BYTES), (0, 16)),
        (
            ByteRange::new(CHUNK_GROUP_BYTES, 2 * CHUNK_GROUP_BYTES + 1),
            (16, 33),
        ),
    ];
    for (range, expected) in cases {
        assert_eq!(byte_range_to_chunks(range), expected, "range={range:?}");
    }
}

#[tokio::test]
async fn drive_to_completion_succeeds_across_two_complete_holders() {
    let blob_size = 4 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("alpha".to_owned(), HeldRanges::Complete),
            ("beta".to_owned(), HeldRanges::Complete),
        ],
    );

    let stats = drive_to_completion(&mut sched, blob_size, |_holder, _range| async {
        FetchOutcome::Verified
    })
    .await;

    assert!(stats.complete);
    assert_eq!(stats.verified_groups, 4);
    assert!(stats.waves >= 1);
    assert_eq!(stats.duplicated_bytes, 0);
}

#[tokio::test]
async fn drive_with_accounting_recovers_from_bad_group_and_counts_duplicates() {
    let g = CHUNK_GROUP_BYTES;
    let blob_size = 2 * g;
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("corrupt".to_owned(), HeldRanges::Complete),
            ("healthy".to_owned(), HeldRanges::Complete),
        ],
    );

    let (stats, provenance) =
        drive_with_accounting(&mut sched, blob_size, |holder, range| async move {
            let len = range.end - range.start;
            if holder == 0 {
                (FetchOutcome::BadGroup, len)
            } else {
                (FetchOutcome::Verified, len)
            }
        })
        .await;

    assert!(stats.complete);
    assert_eq!(stats.verified_groups, 2);
    assert_eq!(provenance.len(), 2);
    assert!(stats.duplicated_bytes > 0);
    assert!(
        provenance
            .iter()
            .all(|line| line.contains("holder healthy"))
    );
}

#[tokio::test]
async fn drive_with_accounting_fails_over_on_unavailable_and_stalls_on_uncovered() {
    let g = CHUNK_GROUP_BYTES;
    let blob_size = 2 * g;

    // Case 1: holder 0 unavailable -> holder 1 completes all groups.
    let mut sched_failover = Scheduler::new(
        blob_size,
        vec![
            ("down".to_owned(), HeldRanges::Complete),
            ("up".to_owned(), HeldRanges::Complete),
        ],
    );
    let (stats_ok, prov_ok) =
        drive_with_accounting(&mut sched_failover, blob_size, |holder, range| async move {
            if holder == 0 {
                (FetchOutcome::Unavailable, 0)
            } else {
                (FetchOutcome::Verified, range.end - range.start)
            }
        })
        .await;
    assert!(stats_ok.complete);
    assert_eq!(prov_ok.len(), 2);
    assert_eq!(stats_ok.duplicated_bytes, 0);

    // Case 2: all holders report Unavailable -> stops incomplete with uncovered range.
    let mut sched_stall = Scheduler::new(blob_size, vec![("gone".to_owned(), HeldRanges::Unknown)]);
    let (stats_stall, prov_stall) =
        drive_with_accounting(&mut sched_stall, blob_size, |_holder, _range| async {
            (FetchOutcome::Unavailable, 0)
        })
        .await;
    assert!(!stats_stall.complete);
    assert_eq!(stats_stall.verified_groups, 0);
    assert!(prov_stall.is_empty());
    assert_eq!(sched_stall.uncovered(), Some(ByteRange::new(0, blob_size)));
}
