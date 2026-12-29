//! Property-based tests for `id_sync::replay` (#4406).
//!
//! Run 151 (`gemini-id-sync-audit-r151`) producer-authored test suite.

use std::fmt::Write as _;

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_replica_slot_clamping_and_default_configuration(
        requested_slots in 0usize..64usize,
    ) {
        let Ok(dir_default) = tempfile::tempdir() else {
            prop_assert!(false, "creating temp dir for default Replica must succeed");
            return Ok(());
        };
        let Ok(default_replica) = Replica::open(dir_default.path(), &[], &[]) else {
            prop_assert!(false, "Replica::open must succeed");
            return Ok(());
        };
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert_eq!(default_replica.writer_count(), 0);

        let Ok(dir_custom) = tempfile::tempdir() else {
            prop_assert!(false, "creating temp dir for custom Replica must succeed");
            return Ok(());
        };
        let Ok(custom_replica) = Replica::open_with_slots(dir_custom.path(), &[], &[], requested_slots)
        else {
            prop_assert!(false, "Replica::open_with_slots must succeed");
            return Ok(());
        };
        // Zero requested slots must clamp to 1 so the replica can always serve requests.
        prop_assert_eq!(custom_replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(custom_replica.writer_count(), 0);
    }

    #[test]
    fn proptest_progress_is_complete_and_pinned_saturation(
        next in prop::option::of("[0-9a-f]{64}"),
        copied in prop_oneof![0usize..10_000usize, (usize::MAX - 8)..=usize::MAX],
        quarantined in prop_oneof![0usize..10_000usize, (usize::MAX - 8)..=usize::MAX],
    ) {
        let has_next = next.is_some();
        let progress = Progress {
            next,
            copied,
            quarantined,
        };

        prop_assert_eq!(progress.is_complete(), !has_next);
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(progress.pinned() <= copied);
        if quarantined >= copied {
            prop_assert_eq!(progress.pinned(), 0);
        }

        let Ok(val) = serde_json::to_value(&progress) else {
            prop_assert!(false, "Progress must serialize to JSON");
            return Ok(());
        };
        prop_assert_eq!(val.get("copied").and_then(serde_json::Value::as_u64), u64::try_from(copied).ok());
        prop_assert_eq!(
            val.get("quarantined").and_then(serde_json::Value::as_u64),
            u64::try_from(quarantined).ok()
        );
    }

    #[test]
    fn proptest_check_id_hex_boundaries_and_constants(
        raw in any::<[u8; 32]>(),
        trunc_len in 0usize..63usize,
        bad_suffix in "[g-zG-Z!@#$%^&*()]{1,4}",
    ) {
        prop_assert_eq!(ALPN, b"/id/replay/1");
        prop_assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
        prop_assert!(MAX_BYTES > 0);
        prop_assert!(PAGE > 0);

        let valid_hex = to_hex_lower(&raw);
        prop_assert!(check_id(&valid_hex).is_ok());

        // Truncated hex strings are rejected.
        prop_assert!(check_id(&valid_hex[..trunc_len]).is_err());

        // Over-length and non-hex strings are rejected.
        let oversized = format!("{valid_hex}00");
        prop_assert!(check_id(&oversized).is_err());
        let invalid_chars = format!("{}{}", &valid_hex[..60], &bad_suffix[..1]);
        prop_assert!(check_id(&invalid_chars).is_err());
    }
}
