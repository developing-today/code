#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica, check_id,
};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_64_from_bytes(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

proptest! {
    #[test]
    fn progress_pinned_and_completion_invariants(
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
        if copied >= quarantined {
            prop_assert_eq!(progress.pinned() + quarantined, copied);
        } else {
            prop_assert_eq!(progress.pinned(), 0);
        }

        let json = serde_json::to_value(&progress).unwrap();
        prop_assert_eq!(json["copied"].as_u64(), u64::try_from(copied).ok());
        prop_assert_eq!(json["quarantined"].as_u64(), u64::try_from(quarantined).ok());
        match &next {
            Some(cursor) => prop_assert_eq!(json["next"].as_str(), Some(cursor.as_str())),
            None => prop_assert!(json["next"].is_null()),
        }
    }

    #[test]
    fn check_id_accepts_any_lowercase_64_hex_digest(bytes in any::<[u8; 32]>()) {
        let id = hex_64_from_bytes(&bytes);
        prop_assert_eq!(id.len(), 64);
        prop_assert!(check_id(&id).is_ok());
    }

    #[test]
    fn check_id_rejects_wrong_length_hex(
        raw in proptest::collection::vec(0u8..16u8, 0..128)
            .prop_filter("length must not be 64", |v| v.len() != 64),
    ) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let s: String = raw.into_iter().map(|n| char::from(HEX[usize::from(n)])).collect();
        prop_assert!(check_id(&s).is_err());
    }

    #[test]
    fn check_id_rejects_non_hex_character_in_64_char_id(
        bytes in any::<[u8; 32]>(),
        pos in 0usize..64usize,
        bad_ch in prop_oneof![
            Just('g'),
            Just('z'),
            Just('G'),
            Just(' '),
            Just('-'),
            Just('/'),
        ],
    ) {
        let mut chars: Vec<char> = hex_64_from_bytes(&bytes).chars().collect();
        chars[pos] = bad_ch;
        let bad: String = chars.into_iter().collect();
        prop_assert!(check_id(&bad).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn replica_open_with_slots_clamps_zero_and_tracks_writers(
        requested_slots in 0usize..=64usize,
        writer_seeds in proptest::collection::vec(1u8..=200u8, 0..8),
        outsider_seed in 201u8..=255u8,
    ) {
        let dir = tempdir().unwrap();
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|&s| SecretKey::from_bytes(&[s; 32]).public())
            .collect();
        let outsider = SecretKey::from_bytes(&[outsider_seed; 32]).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots).unwrap();
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writers.len());
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }
        prop_assert!(!replica.is_writer(&outsider));
    }

    #[test]
    fn replica_open_uses_default_slots_and_alpn_is_stable(
        writer_seeds in proptest::collection::vec(1u8..=100u8, 0..4),
    ) {
        let dir = tempdir().unwrap();
        let writers: Vec<_> = writer_seeds
            .iter()
            .map(|&s| SecretKey::from_bytes(&[s; 32]).public())
            .collect();

        let replica = Replica::open(dir.path(), &[], &writers).unwrap();
        prop_assert_eq!(replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert_eq!(replica.writer_count(), writers.len());
        prop_assert_eq!(ALPN, b"/id/replay/1");
    }
}
