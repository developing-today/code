//! Property-based tests for [`id_sync::replay`] replica slot/writer configuration
//! and [`Progress`] accounting (`Refs #29141`).
//!
//! Covers [`Replica::open_with_slots`] clamping to at least 1 permit, writer
//! membership and count invariants, [`Progress::is_complete`] and saturating
//! [`Progress::pinned`], and protocol constants.

use id_sync::replay::{ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica};
use iroh_base::{EndpointId, SecretKey};
use proptest::prelude::*;
use tempfile::tempdir;

fn endpoint_from_seed(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn replica_open_with_slots_clamps_permits_and_tracks_writers(
        requested_slots in 0usize..=32usize,
        writer_seeds in prop::collection::vec(1u8..=200u8, 0..8),
        probe_seed in 201u8..=254u8,
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let writers: Vec<EndpointId> = writer_seeds.iter().copied().map(endpoint_from_seed).collect();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots)
            .map_err(|err| TestCaseError::fail(format!("Replica::open_with_slots failed: {err:#}")))?;

        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for peer in &writers {
            prop_assert!(replica.is_writer(peer));
        }
        prop_assert!(!replica.is_writer(&endpoint_from_seed(probe_seed)));
    }

    #[test]
    fn replica_open_uses_default_max_concurrent_slots(
        writer_seeds in prop::collection::vec(1u8..=100u8, 0..4),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let writers: Vec<EndpointId> = writer_seeds.iter().copied().map(endpoint_from_seed).collect();

        let replica = Replica::open(dir.path(), &[], &writers)
            .map_err(|err| TestCaseError::fail(format!("Replica::open failed: {err:#}")))?;

        prop_assert_eq!(replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert_eq!(replica.writer_count(), writers.len());
    }

    #[test]
    fn progress_is_complete_and_pinned_saturates_without_underflow(
        next in proptest::option::of("[0-9a-f]{64}"),
        copied in any::<usize>(),
        quarantined in any::<usize>(),
    ) {
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };

        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);
        if quarantined >= copied {
            prop_assert_eq!(progress.pinned(), 0);
        } else {
            prop_assert_eq!(progress.pinned() + quarantined, copied);
        }
    }

    #[test]
    fn replay_protocol_constants_match_contract(_dummy in 0u8..1u8) {
        prop_assert_eq!(ALPN, b"/id/replay/1");
        prop_assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    }
}
