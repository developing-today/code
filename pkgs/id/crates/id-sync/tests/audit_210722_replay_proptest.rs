//! Property-based tests for `id_sync::replay`.
//!
//! Covers `Progress` completion, saturating `pinned()` arithmetic, JSON
//! serialization, `check_id` content-ID validation boundaries, and
//! `Replica::open_with_slots` slot clamping and writer authorization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use iroh::SecretKey;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(64);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)]);
        out.push(HEX[usize::from(b & 0x0f)]);
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn replay_protocol_constants_are_sane() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(MAX_BYTES > 0);
    assert!(PAGE > 0);
}

proptest! {
    #[test]
    fn progress_pinned_saturates_and_serializes_cleanly(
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

        let json = serde_json::to_value(&progress).unwrap();
        prop_assert_eq!(json["copied"].as_u64(), u64::try_from(copied).ok());
        prop_assert_eq!(json["quarantined"].as_u64(), u64::try_from(quarantined).ok());
        match next {
            Some(ref cursor) => prop_assert_eq!(json["next"].as_str(), Some(cursor.as_str())),
            None => prop_assert!(json["next"].is_null()),
        }
    }

    #[test]
    fn check_id_accepts_64_lowercase_hex_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        bad_len in prop_oneof![0usize..64, 65usize..96],
    ) {
        let valid = hex_lower(&raw);
        prop_assert!(check_id(&valid).is_ok());

        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(check_id(&upper).is_err());
        }

        let wrong_len = "a".repeat(bad_len);
        prop_assert!(check_id(&wrong_len).is_err());

        let mut bad_char = valid;
        bad_char.pop();
        bad_char.push('g');
        prop_assert!(check_id(&bad_char).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn replica_open_with_slots_clamps_zero_and_tracks_writers(
        writer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        outsider_seed in any::<[u8; 32]>(),
        requested_slots in 0usize..16,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|seed| SecretKey::from_bytes(seed).public())
            .collect();
        let outsider = SecretKey::from_bytes(&outsider_seed).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots).unwrap();
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for writer in &writers {
            prop_assert!(replica.is_writer(writer));
        }
        prop_assert_eq!(replica.is_writer(&outsider), writers.contains(&outsider));
    }
}
