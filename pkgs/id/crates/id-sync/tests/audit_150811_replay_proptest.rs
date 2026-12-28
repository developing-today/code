//! Property-based tests for `id_sync::replay`.
//!
//! Covers protocol constants, `Progress` completion and saturating `pinned()`
//! arithmetic, JSON serialization fidelity, `check_id` strict 64-char lowercase
//! hex validation, and `Replica::open_with_slots` slot clamping and writer checks.
//!
//! Refs #4406, #25105.

use std::fmt::Write as _;

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use iroh::SecretKey;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[test]
fn test_replay_constants_invariants() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(MAX_BYTES > 0);
    assert!(PAGE > 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Progress::pinned()` saturates cleanly without underflow, `is_complete()`
    /// tracks `next.is_none()`, and JSON serialization preserves all fields.
    #[test]
    fn prop_progress_pinned_saturation_completion_and_json(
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

        let json = serde_json::to_value(&progress)
            .map_err(|err| TestCaseError::fail(format!("serde_json::to_value failed: {err}")))?;
        prop_assert_eq!(json["copied"].as_u64(), u64::try_from(copied).ok());
        prop_assert_eq!(json["quarantined"].as_u64(), u64::try_from(quarantined).ok());
        match next {
            Some(ref cursor) => prop_assert_eq!(json["next"].as_str(), Some(cursor.as_str())),
            None => prop_assert!(json["next"].is_null()),
        }
    }

    /// `check_id` accepts any 64-char lowercase hex digest and rejects
    /// uppercase hex, wrong lengths, and non-hex characters at any position.
    #[test]
    fn prop_check_id_strict_lowercase_hex64_boundaries(
        raw in any::<[u8; 32]>(),
        bad_len in prop_oneof![0_usize..64_usize, 65_usize..96_usize],
        pos in 0_usize..64_usize,
        bad_ch in prop_oneof![Just('g'), Just('z'), Just('G'), Just('-'), Just(' '), Just('/')],
    ) {
        let valid = hex_lower(&raw);
        prop_assert!(check_id(&valid).is_ok());

        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(check_id(&upper).is_err());
        }

        let wrong_len = "a".repeat(bad_len);
        prop_assert!(check_id(&wrong_len).is_err());

        let mut chars: Vec<char> = valid.chars().collect();
        chars[pos] = bad_ch;
        let mutated: String = chars.into_iter().collect();
        prop_assert!(check_id(&mutated).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// `Replica::open_with_slots` clamps `0` slots to `1`, tracks writer count,
    /// and authorizes exactly the configured writer keys.
    #[test]
    fn prop_replica_open_with_slots_clamps_zero_and_tracks_writers(
        writer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        outsider_seed in any::<[u8; 32]>(),
        requested_slots in 0_usize..16_usize,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|seed| SecretKey::from_bytes(seed).public())
            .collect();
        let outsider = SecretKey::from_bytes(&outsider_seed).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots)
            .map_err(|err| TestCaseError::fail(format!("Replica::open_with_slots failed: {err}")))?;
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for writer in &writers {
            prop_assert!(replica.is_writer(writer));
        }
        prop_assert_eq!(replica.is_writer(&outsider), writers.contains(&outsider));
    }
}
