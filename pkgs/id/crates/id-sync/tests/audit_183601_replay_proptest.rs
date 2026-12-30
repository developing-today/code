//! Property-based tests for `id_sync::replay` (Run 158 audit).
//!
//! Covers `Progress` completion, saturating `pinned()` arithmetic, JSON
//! serialization, `check_id` 64-char lowercase hex validation, and
//! `Replica::open` / `Replica::open_with_slots` slot clamping and writer
//! authorization invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use iroh::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(64);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)]);
        out.push(HEX[usize::from(b & 0x0f)]);
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn replay_protocol_constants_are_valid() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(MAX_BYTES > 0);
    assert!(PAGE > 0);
}

proptest! {
    #[test]
    fn progress_completion_and_saturating_pinned(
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
        if quarantined >= copied {
            prop_assert_eq!(progress.pinned(), 0);
        }

        let val = serde_json::to_value(&progress).unwrap();
        prop_assert_eq!(val.get("copied").and_then(serde_json::Value::as_u64), u64::try_from(copied).ok());
        prop_assert_eq!(val.get("quarantined").and_then(serde_json::Value::as_u64), u64::try_from(quarantined).ok());
        match &next {
            Some(cursor) => prop_assert_eq!(val.get("next").and_then(serde_json::Value::as_str), Some(cursor.as_str())),
            None => prop_assert!(val.get("next").is_some_and(serde_json::Value::is_null)),
        }
    }

    #[test]
    fn check_id_accepts_lower_hex_and_rejects_uppercase_or_wrong_len(
        digest in any::<[u8; 32]>(),
        bad_len in prop_oneof![0usize..64, 65usize..96],
    ) {
        let valid = to_lower_hex(&digest);
        prop_assert!(check_id(&valid).is_ok());

        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(check_id(&upper).is_err());
        }

        let wrong_len = "a".repeat(bad_len);
        prop_assert!(check_id(&wrong_len).is_err());

        // Non-hex character in a 64-byte string must fail.
        let non_hex = format!("g{}", &valid[1..]);
        prop_assert!(check_id(&non_hex).is_err());
    }

    #[test]
    fn replica_open_with_slots_clamps_and_checks_writers(
        slots in 0usize..=32,
        writer_seeds in prop::collection::vec(1u8..=100, 0..=4),
        outsider_seed in 101u8..=200,
    ) {
        let dir = tempdir().unwrap();
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|&s| SecretKey::from_bytes(&[s; 32]).public())
            .collect();
        let outsider = SecretKey::from_bytes(&[outsider_seed; 32]).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, slots).unwrap();
        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }
        prop_assert!(!replica.is_writer(&outsider));

        let default_dir = tempdir().unwrap();
        let default_replica = Replica::open(default_dir.path(), &[], &writers).unwrap();
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
    }
}
