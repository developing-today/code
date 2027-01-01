//! Property-based tests for `id_sync::replay` (Run 173 audit).
//!
//! Covers protocol constants, `Progress` completion and saturating `pinned()`
//! arithmetic, JSON serialization fidelity, `check_id` strict 64-char lowercase
//! hex validation, and `Replica::open_with_slots` slot clamping and writer
//! authorization checks.
//!
//! Refs #4406, #25105.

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
fn replay_protocol_constants_are_well_formed() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(PAGE > 0);
    assert!(MAX_BYTES > 0);
    assert!(PAGE.checked_mul(68).is_some());
}

proptest! {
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
        if quarantined >= copied {
            prop_assert_eq!(progress.pinned(), 0);
        }

        let val = serde_json::to_value(&progress).unwrap();
        let obj = val.as_object().unwrap();
        prop_assert_eq!(obj.get("copied").and_then(serde_json::Value::as_u64), u64::try_from(copied).ok());
        prop_assert_eq!(obj.get("quarantined").and_then(serde_json::Value::as_u64), u64::try_from(quarantined).ok());
        match &next {
            Some(cursor) => prop_assert_eq!(obj.get("next").and_then(serde_json::Value::as_str), Some(cursor.as_str())),
            None => prop_assert!(obj.get("next").is_some_and(serde_json::Value::is_null)),
        }
    }

    #[test]
    fn check_id_accepts_every_64_char_lowercase_hex(bytes in any::<[u8; 32]>()) {
        let id = to_lower_hex(&bytes);
        prop_assert_eq!(id.len(), 64);
        prop_assert!(check_id(&id).is_ok());
    }

    #[test]
    fn check_id_rejects_uppercase_wrong_length_or_non_hex(
        bytes in any::<[u8; 32]>(),
        pos in 0_usize..64,
        upper in prop_oneof![Just('A'), Just('B'), Just('C'), Just('D'), Just('E'), Just('F')],
        non_hex in prop::char::range('g', 'z'),
        short_len in 0_usize..64,
        extra in "[0-9a-f]{1,16}",
    ) {
        let valid = to_lower_hex(&bytes);

        let mut with_upper = valid.clone().into_bytes();
        with_upper[pos] = upper as u8;
        let upper_str = String::from_utf8(with_upper).unwrap();
        prop_assert!(check_id(&upper_str).is_err());

        let mut with_non_hex = valid.clone().into_bytes();
        with_non_hex[pos] = non_hex as u8;
        let non_hex_str = String::from_utf8(with_non_hex).unwrap();
        prop_assert!(check_id(&non_hex_str).is_err());

        prop_assert!(check_id(&valid[..short_len]).is_err());

        let too_long = format!("{valid}{extra}");
        prop_assert!(check_id(&too_long).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn replica_open_with_slots_clamps_zero_and_tracks_writers(
        requested_slots in 0_usize..=64,
        writer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        probe_seed in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|seed| SecretKey::from_bytes(seed).public())
            .collect();
        let probe = SecretKey::from_bytes(&probe_seed).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots).unwrap();
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for writer in &writers {
            prop_assert!(replica.is_writer(writer));
        }
        prop_assert_eq!(replica.is_writer(&probe), writers.contains(&probe));
    }
}
