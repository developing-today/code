//! Property-based tests for `id_sync::replay` (Crate Audit 1A, Run 231601).
//!
//! Covers protocol constants, strict 64-char lowercase hex validation in
//! `check_id`, `Progress` completion and saturating `pinned()` arithmetic at
//! extreme boundaries, JSON serialization fidelity, and `Replica::open` /
//! `Replica::open_with_slots` concurrency clamping and writer authorization.
//!
//! Refs #25105, #4406.

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use iroh::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        if let Some(&hi) = HEX.get(usize::from(b >> 4)) {
            out.push(char::from(hi));
        }
        if let Some(&lo) = HEX.get(usize::from(b & 0x0f)) {
            out.push(char::from(lo));
        }
    }
    out
}

#[test]
fn replay_constants_match_contract() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(PAGE > 0);
    assert!(MAX_BYTES > 0);
    assert!(PAGE.checked_mul(68).is_some());
}

proptest! {
    #[test]
    fn check_id_accepts_64_lowercase_hex_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        short_len in 0usize..64,
        extra in "[0-9a-f]{1,16}",
        bad_char in prop::sample::select(&['g', 'z', 'A', 'F', ' ', '-', '_', '/'][..]),
        bad_pos in 0usize..64,
    ) {
        let valid = to_lower_hex(&raw);
        prop_assert_eq!(valid.len(), 64);
        prop_assert!(check_id(&valid).is_ok());

        if let Some(short) = valid.get(..short_len) {
            prop_assert!(check_id(short).is_err());
        }
        { let candidate = format!("{valid}{extra}"); prop_assert!(check_id(&candidate).is_err()); }

        let mut chars: Vec<char> = valid.chars().collect();
        if let Some(slot) = chars.get_mut(bad_pos) {
            *slot = bad_char;
        }
        let mutated: String = chars.into_iter().collect();
        prop_assert!(check_id(&mutated).is_err());
    }

    #[test]
    fn progress_completion_saturating_pinned_and_json_fidelity(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        next_bytes in prop::option::of(any::<[u8; 32]>()),
    ) {
        let next = next_bytes.map(|b| to_lower_hex(&b));
        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };

        prop_assert_eq!(progress.is_complete(), next.is_none());
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);

        let Ok(val) = serde_json::to_value(&progress) else {
            return Err(TestCaseError::fail("Progress serialization failed"));
        };
        prop_assert_eq!(
            val.get("next").and_then(|v| v.as_str()).map(str::to_owned),
            next
        );
        prop_assert_eq!(
            val.get("copied").and_then(|v| v.as_u64()),
            u64::try_from(copied).ok()
        );
        prop_assert_eq!(
            val.get("quarantined").and_then(|v| v.as_u64()),
            u64::try_from(quarantined).ok()
        );
    }

    #[test]
    fn replica_open_with_slots_clamps_zero_and_enforces_writer_set(
        requested_slots in 0usize..=64,
        writer_seeds in proptest::collection::vec(any::<[u8; 32]>(), 0..=4),
        outsider_seed in any::<[u8; 32]>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|seed| SecretKey::from_bytes(seed).public())
            .collect();
        let outsider = SecretKey::from_bytes(&outsider_seed).public();

        let Ok(replica) = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots) else {
            return Err(TestCaseError::fail("Replica::open_with_slots failed"));
        };

        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for writer in &writers {
            prop_assert!(replica.is_writer(writer));
        }
        prop_assert_eq!(replica.is_writer(&outsider), writers.contains(&outsider));

        let Ok(default_dir) = tempdir() else {
            return Err(TestCaseError::fail("second tempdir creation failed"));
        };
        let Ok(default_replica) = Replica::open(default_dir.path(), &[], &writers) else {
            return Err(TestCaseError::fail("Replica::open failed"));
        };
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
    }
}
