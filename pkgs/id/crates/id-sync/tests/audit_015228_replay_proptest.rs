//! Property-based tests for `id_sync::replay`.
//!
//! Run 213 (`id-sync-audit-015228-replay-v1`)
//! Refs #4406

use id_sync::replay::{ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica, check_id};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #[test]
    fn progress_helpers_and_json_serialization_invariants(
        next in prop::option::of("[0-9a-f]{64}"),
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

        let Ok(json) = serde_json::to_value(&progress) else {
            return Err(TestCaseError::fail("Progress JSON serialization failed"));
        };
        prop_assert_eq!(json.get("copied").and_then(serde_json::Value::as_u64), Some(copied as u64));
        prop_assert_eq!(
            json.get("quarantined").and_then(serde_json::Value::as_u64),
            Some(quarantined as u64)
        );
        match next {
            None => prop_assert_eq!(json.get("next"), Some(&serde_json::Value::Null)),
            Some(cursor) => {
                prop_assert_eq!(
                    json.get("next").and_then(serde_json::Value::as_str),
                    Some(cursor.as_str())
                );
            }
        }
    }

    #[test]
    fn check_id_accepts_64_lowercase_hex_and_rejects_malformed_inputs(
        valid_hex in "[0-9a-f]{64}",
        short_hex in "[0-9a-f]{0,63}",
        long_hex in "[0-9a-f]{65,80}",
        bad_char in "[A-Z g-z!@#$%^&*]",
        pos in 0usize..64usize,
    ) {
        prop_assert!(check_id(&valid_hex).is_ok());
        prop_assert!(check_id(&short_hex).is_err());
        prop_assert!(check_id(&long_hex).is_err());

        let mut corrupted = valid_hex.into_bytes();
        let replacement = bad_char.as_bytes()[0];
        corrupted[pos] = replacement;
        let Ok(corrupted_str) = String::from_utf8(corrupted) else {
            return Err(TestCaseError::fail("ASCII replacement produced invalid UTF-8"));
        };
        prop_assert!(check_id(&corrupted_str).is_err());
    }

    #[test]
    fn replica_slot_clamping_and_writer_membership_invariants(
        slots in 0usize..=64usize,
        writer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        probe_seed in any::<[u8; 32]>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("failed to create temporary directory"));
        };
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|seed| SecretKey::from_bytes(seed).public())
            .collect();
        let probe = SecretKey::from_bytes(&probe_seed).public();

        let Ok(replica) = Replica::open_with_slots(dir.path(), &[], &writers, slots) else {
            return Err(TestCaseError::fail("Replica::open_with_slots failed"));
        };
        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        prop_assert_eq!(replica.is_writer(&probe), writers.contains(&probe));
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }

        let Ok(default_dir) = tempdir() else {
            return Err(TestCaseError::fail("failed to create second temporary directory"));
        };
        let Ok(default_replica) = Replica::open(default_dir.path(), &[], &writers) else {
            return Err(TestCaseError::fail("Replica::open failed"));
        };
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert!(ALPN.starts_with(b"/id/replay/"));
    }
}
