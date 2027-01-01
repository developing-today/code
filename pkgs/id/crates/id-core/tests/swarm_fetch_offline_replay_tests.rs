//! Offline-replay verification tests for `id_core::swarm_fetch`.
//!
//! Covers `byte_range_to_chunks` boundary mapping (empty, aligned, unaligned,
//! and multi-group ranges), `CHUNK_BYTES` stability, `FetchOutcome` equality
//! and copy semantics, and deterministic `DriveStats::default()` invariants
//! without panicking paths.

use std::fmt::Write as _;

use id_core::swarm::ByteRange;
use id_core::swarm_fetch::{CHUNK_BYTES, DriveStats, FetchOutcome, byte_range_to_chunks};

#[test]
fn test_chunk_bytes_is_1024() {
    assert_eq!(CHUNK_BYTES, 1024);
}

#[test]
fn test_empty_byte_range_maps_to_empty_chunk_interval() {
    for offset in [0_u64, 1, 1023, 1024, 16_384, 65_536] {
        let (first, end) = byte_range_to_chunks(ByteRange {
            start: offset,
            end: offset,
        });
        assert_eq!(first, end);
        assert_eq!(first, offset / CHUNK_BYTES);
    }
}

#[test]
fn test_aligned_and_unaligned_byte_ranges_map_conservatively() {
    assert_eq!(
        byte_range_to_chunks(ByteRange { start: 0, end: 1 }),
        (0, 1)
    );
    assert_eq!(
        byte_range_to_chunks(ByteRange {
            start: 0,
            end: 1024
        }),
        (0, 1)
    );
    assert_eq!(
        byte_range_to_chunks(ByteRange {
            start: 0,
            end: 1025
        }),
        (0, 2)
    );
    assert_eq!(
        byte_range_to_chunks(ByteRange {
            start: 1023,
            end: 2049
        }),
        (0, 3)
    );
}

#[test]
fn test_fetch_outcome_variants_are_distinct_and_copy() {
    let outcomes = [
        FetchOutcome::Verified,
        FetchOutcome::BadGroup,
        FetchOutcome::Unavailable,
    ];
    for (i, &a) in outcomes.iter().enumerate() {
        let copied = a;
        assert_eq!(a, copied);
        for (j, &b) in outcomes.iter().enumerate() {
            if i == j {
                assert_eq!(a, b);
            } else {
                assert_ne!(a, b);
            }
        }
    }
}

#[test]
fn test_drive_stats_default_starts_zeroed_and_incomplete() {
    let stats = DriveStats::default();
    assert_eq!(stats.waves, 0);
    assert_eq!(stats.verified_groups, 0);
    assert_eq!(stats.duplicated_bytes, 0);
    assert!(!stats.complete);
}

#[test]
fn test_fetch_outcome_debug_output_has_no_control_characters() {
    for outcome in [
        FetchOutcome::Verified,
        FetchOutcome::BadGroup,
        FetchOutcome::Unavailable,
    ] {
        let mut dbg_text = String::new();
        assert!(write!(&mut dbg_text, "{outcome:?}").is_ok());
        assert!(!dbg_text.is_empty());
        assert!(dbg_text.chars().all(|c| !c.is_control()));
    }
}
