//! Property-based tests for `world_memo`, `world_profile`, `world_native`,
//! and `world_hub` (Wave 5 #4 audit, Refs #20785).

#![allow(missing_docs)]

use id_sync::rich_profile::InterpolationCadence;
use id_worlds::groups::worlds::Isolation;
use id_worlds::world_cache::CacheScope;
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, MAX_WORLD_NAME_BYTES, WorldInfo, cross_world_allowed,
    directory_json, validate_world_name,
};
use id_worlds::world_memo::{
    DEFAULT_MEMO_LRU_BYTES, MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue,
    PureCallMemo, content_hash, memo_key,
};
use id_worlds::world_native::is_native_module;
use id_worlds::world_profile::{
    MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker, WorldProfileError,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_world_memo_key_eligibility_scope_and_budget(
        artifact in "[a-f0-9]{8,16}",
        iface in "[a-f0-9]{8,16}",
        prior_snap in "[a-f0-9]{8,16}",
        input_h in "[a-f0-9]{8,16}",
        output in prop::collection::vec(any::<u8>(), 1..24),
        next_snapshot in prop::collection::vec(any::<u8>(), 1..24),
        certified_pure in any::<bool>(),
        grants in prop::collection::vec("[a-z_]{1,8}", 0..3),
    ) {
        prop_assert!(DEFAULT_MEMO_LRU_BYTES > 0);
        let ch = content_hash(&output);
        prop_assert_eq!(ch.len(), 64);
        prop_assert_eq!(&ch, &content_hash(&output));

        let key_in = MemoKeyInput {
            artifact_hash: artifact,
            interface_hash: iface,
            prior_snapshot_hash: prior_snap,
            input_hash: input_h.clone(),
            engine_config: "wasmtime-v1".to_owned(),
            hardware_class: "x86_64".to_owned(),
        };
        let k1 = memo_key(&key_in);
        prop_assert_eq!(k1.len(), 64);
        prop_assert_eq!(&k1, &memo_key(&key_in));

        let mut mutated = key_in.clone();
        mutated.input_hash = format!("{input_h}-alt");
        prop_assert_ne!(k1, memo_key(&mutated));

        let elig = MemoEligibility::new(certified_pure, grants.clone());
        prop_assert_eq!(elig.is_eligible(), certified_pure && grants.is_empty());

        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let budget = 32u64;
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), budget) else {
            prop_assert!(false, "PureCallMemo::open must succeed");
            return Ok(());
        };
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };
        let total_len = u64::try_from(output.len().saturating_add(next_snapshot.len())).unwrap_or(u64::MAX);

        if !elig.is_eligible() {
            prop_assert_eq!(
                memo.store(&key_in, "alice", CacheScope::Author, &elig, &val).ok(),
                Some(MemoStoreOutcome::Ineligible)
            );
            prop_assert_eq!(
                memo.lookup(&key_in, "alice", &elig).ok(),
                Some(MemoLookup::Miss)
            );
            prop_assert_eq!(memo.entry_count(), 0);
        } else if total_len > budget {
            prop_assert_eq!(
                memo.store(&key_in, "alice", CacheScope::Author, &elig, &val).ok(),
                Some(MemoStoreOutcome::Oversize)
            );
            prop_assert_eq!(memo.entry_count(), 0);
        } else {
            // Author-scoped entry hits for alice and misses for bob.
            prop_assert_eq!(
                memo.store(&key_in, "alice", CacheScope::Author, &elig, &val).ok(),
                Some(MemoStoreOutcome::Stored)
            );
            let hit = memo.lookup(&key_in, "alice", &elig).ok();
            prop_assert!(matches!(hit, Some(MemoLookup::Hit { ref value, .. }) if value == &val), "assertion failed");
            prop_assert_eq!(
                memo.lookup(&key_in, "bob", &elig).ok(),
                Some(MemoLookup::Miss)
            );

            // Re-storing under Server scope makes it visible to bob as well.
            prop_assert_eq!(
                memo.store(&key_in, "alice", CacheScope::Server, &elig, &val).ok(),
                Some(MemoStoreOutcome::Stored)
            );
            let server_hit = memo.lookup(&key_in, "bob", &elig).ok();
            prop_assert!(matches!(server_hit, Some(MemoLookup::Hit { ref value, .. }) if value == &val), "assertion failed");
        }
    }

    #[test]
    fn prop_world_profile_tracker_cadence_and_room_id_validation(
        room_id in "[a-z0-9_-]{1,24}",
        elapsed_ms in 0.0f64..100.0f64,
    ) {
        prop_assert!(MAX_CACHED_ASSETS > 0);
        prop_assert!(MAX_RETAINED_DELTAS > 0);

        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 20,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };

        let empty_res = RichReplicaTracker::new(String::new(), cadence);
        prop_assert!(matches!(empty_res, Err(WorldProfileError::InvalidRoomId(_))));

        let tracker_res = RichReplicaTracker::new(room_id.clone(), cadence);
        prop_assert!(tracker_res.is_ok());
        if let Ok(tracker) = tracker_res {
            prop_assert_eq!(tracker.room_id(), room_id.as_str());
            prop_assert!(tracker.prefetch_rooms().is_empty());
            prop_assert!(tracker.prefetch_cabinets().is_empty());
            let interval = cadence.frame_interval_ms();
            prop_assert_eq!(tracker.should_interpolate_step(elapsed_ms), elapsed_ms >= interval);
        }
    }

    #[test]
    fn prop_world_native_elf_magic_detection(
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(is_native_module(&payload), payload.starts_with(b"\x7fELF"));
        let mut with_magic = b"\x7fELF".to_vec();
        with_magic.extend_from_slice(&payload);
        prop_assert!(is_native_module(&with_magic));
    }

    #[test]
    fn prop_world_hub_name_validation_cross_access_and_directory_json(
        valid_name in "[a-z0-9_-]{1,64}",
        bad_suffix in "[A-Z/\\\\ ]{1,8}",
        open_flag in any::<bool>(),
        presence in 0usize..512usize,
        reader_uniso in any::<bool>(),
        owner_uniso in any::<bool>(),
        owner_write in any::<bool>(),
    ) {
        prop_assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
        prop_assert!(validate_world_name(&valid_name).is_ok());
        prop_assert!(validate_world_name("").is_err());
        prop_assert!(validate_world_name(".").is_err());
        prop_assert!(validate_world_name("..").is_err());
        prop_assert!(validate_world_name(&"a".repeat(MAX_WORLD_NAME_BYTES + 1)).is_err());
        prop_assert!(validate_world_name(&format!("w{bad_suffix}")).is_err(), "assertion failed");

        let reader = if reader_uniso {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };
        let owner = if owner_uniso {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };
        let both = reader_uniso && owner_uniso;
        prop_assert_eq!(cross_world_allowed(CrossAccess::Read, reader, owner, owner_write), both);
        prop_assert_eq!(
            cross_world_allowed(CrossAccess::Write, reader, owner, owner_write),
            both && owner_write
        );

        let worlds = vec![WorldInfo {
            name: valid_name.clone(),
            open: open_flag,
            presence,
        }];
        let json = directory_json(&worlds, &valid_name);
        prop_assert_eq!(
            json.get("default").and_then(serde_json::Value::as_str),
            Some(valid_name.as_str())
        );
        let list = json.get("worlds").and_then(serde_json::Value::as_array);
        prop_assert!(list.is_some());
        if let Some(arr) = list {
            prop_assert_eq!(arr.len(), 1);
            prop_assert_eq!(arr[0].get("name").and_then(serde_json::Value::as_str), Some(valid_name.as_str()));
            prop_assert_eq!(arr[0].get("loaded").and_then(serde_json::Value::as_bool), Some(open_flag));
            prop_assert_eq!(arr[0].get("default").and_then(serde_json::Value::as_bool), Some(true));
            prop_assert_eq!(
                arr[0].get("presence").and_then(serde_json::Value::as_u64),
                u64::try_from(presence).ok()
            );
        }
    }
}
