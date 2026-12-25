//! Property-based tests for `id_sync::replay`.
//!
//! Exercises `Progress::{is_complete, pinned}` saturating invariants and JSON
//! serialization, `check_id` 64-char lowercase hex validation, and `Replica`
//! concurrency slot clamping (`open`, `open_with_slots`), writer ACL checks
//! (`writer_count`, `is_writer`), and clone semantics.

use id_sync::replay::{
    ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, MAX_BYTES, PAGE, Progress, Replica, check_id,
};
use iroh::{EndpointId, SecretKey};
use proptest::prelude::*;
use tempfile::tempdir;

fn endpoint_from_tag(tag: u8) -> EndpointId {
    SecretKey::from_bytes(&[tag; 32]).public()
}

fn arb_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

#[test]
fn replay_constants_and_alpn_are_well_formed() {
    assert_eq!(ALPN, b"/id/replay/1");
    assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);
    assert!(MAX_BYTES > 0);
    assert!(PAGE > 0);
}

proptest! {
    #[test]
    fn progress_is_complete_pinned_saturating_and_json_shape(
        next in prop::option::of(arb_hex64()),
        copied in prop_oneof![0_usize..=10_000_usize, Just(usize::MAX)],
        quarantined in prop_oneof![0_usize..=10_000_usize, Just(usize::MAX)],
    ) {
        let p = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };

        prop_assert_eq!(p.is_complete(), next.is_none());
        prop_assert_eq!(p.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(p.pinned() <= p.copied);
        if quarantined >= copied {
            prop_assert_eq!(p.pinned(), 0);
        }

        let val = serde_json::to_value(&p);
        prop_assert!(val.is_ok());
        if let Ok(val) = val {
            prop_assert_eq!(val.get("copied").and_then(serde_json::Value::as_u64), u64::try_from(copied).ok());
            prop_assert_eq!(val.get("quarantined").and_then(serde_json::Value::as_u64), u64::try_from(quarantined).ok());
            match &next {
                Some(cursor) => prop_assert_eq!(val.get("next").and_then(serde_json::Value::as_str), Some(cursor.as_str())),
                None => prop_assert!(val.get("next").is_some_and(serde_json::Value::is_null)),
            }
        }
    }

    #[test]
    fn check_id_accepts_64_lowercase_hex_and_rejects_malformed(
        valid in arb_hex64(),
        short_len in 0_usize..64_usize,
        extra_len in 1_usize..=32_usize,
        bad_pos in 0_usize..64_usize,
        bad_char in prop_oneof![
            Just('A'),
            Just('F'),
            Just('g'),
            Just('z'),
            Just('-'),
            Just(' '),
            Just('/'),
        ],
    ) {
        prop_assert!(check_id(&valid).is_ok());

        if let Some(short) = valid.get(..short_len) {
            prop_assert!(check_id(short).is_err());
        }

        let long = format!("{valid}{}", "a".repeat(extra_len));
        prop_assert!(check_id(&long).is_err());

        let mut mutated: Vec<char> = valid.chars().collect();
        if let Some(slot) = mutated.get_mut(bad_pos) {
            *slot = bad_char;
        }
        let malformed: String = mutated.into_iter().collect();
        prop_assert!(check_id(&malformed).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn replica_open_uses_default_slots_and_enforces_writer_acl(
        writer_tags in prop::collection::vec(0_u8..32_u8, 0..=6),
        probe_tag in 0_u8..32_u8,
    ) {
        let Ok(dir) = tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let writers: Vec<EndpointId> = writer_tags.iter().copied().map(endpoint_from_tag).collect();
        let opened = Replica::open(dir.path(), &[], &writers);
        prop_assert!(opened.is_ok());
        let Ok(replica) = opened else {
            return Ok(());
        };

        prop_assert_eq!(replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert_eq!(replica.writer_count(), writers.len());
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }

        let probe = endpoint_from_tag(probe_tag);
        prop_assert_eq!(replica.is_writer(&probe), writers.contains(&probe));
    }

    #[test]
    fn replica_open_with_slots_clamps_zero_to_one_and_preserves_positive(
        slots in 0_usize..=64_usize,
    ) {
        let Ok(dir) = tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let opened = Replica::open_with_slots(dir.path(), &[], &[], slots);
        prop_assert!(opened.is_ok());
        let Ok(replica) = opened else {
            return Ok(());
        };

        prop_assert_eq!(replica.available_slots(), slots.max(1));
        prop_assert_eq!(replica.writer_count(), 0);
    }

    #[test]
    fn replica_clone_preserves_slots_and_writer_membership(
        slots in 0_usize..=16_usize,
        writer_tags in prop::collection::vec(0_u8..16_u8, 0..=4),
        probe_tag in 0_u8..16_u8,
    ) {
        let Ok(dir) = tempdir() else {
            prop_assert!(false, "tempdir creation failed");
            return Ok(());
        };
        let writers: Vec<EndpointId> = writer_tags.iter().copied().map(endpoint_from_tag).collect();
        let opened = Replica::open_with_slots(dir.path(), &[], &writers, slots);
        prop_assert!(opened.is_ok());
        let Ok(replica) = opened else {
            return Ok(());
        };

        let cloned = replica.clone();
        let probe = endpoint_from_tag(probe_tag);
        prop_assert_eq!(cloned.available_slots(), replica.available_slots());
        prop_assert_eq!(cloned.writer_count(), replica.writer_count());
        prop_assert_eq!(cloned.is_writer(&probe), replica.is_writer(&probe));
    }
}
