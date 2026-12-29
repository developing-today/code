//! Property-based invariant tests for `world_hub` and `world_net`.
//!
//! Guards world-name validation boundaries, directory JSON serialization,
//! cross-world isolation truth tables, resolve-error client messages, and
//! `route_frame` world-binding isolation (#4576).

use std::collections::BTreeSet;

use id_worlds::world::Isolation;
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo,
    cross_world_allowed, directory_json, validate_world_name,
};
use id_worlds::world_net::{WORLD_ALPN, route_frame};
use proptest::prelude::*;

fn valid_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}".prop_map(String::from)
}

fn isolation_strategy() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn cross_access_strategy() -> impl Strategy<Value = CrossAccess> {
    prop_oneof![Just(CrossAccess::Read), Just(CrossAccess::Write)]
}

proptest! {
    #[test]
    fn validate_world_name_accepts_valid_charset_and_rejects_violations(
        valid in valid_world_name(),
        extra_len in 1usize..=16usize,
        bad_char in prop_oneof![
            Just('A'),
            Just('Z'),
            Just('/'),
            Just('\\'),
            Just(' '),
            Just('.'),
            Just(':'),
        ],
    ) {
        prop_assert!(validate_world_name(&valid).is_ok());
        prop_assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
        prop_assert!(validate_world_name("").is_err());
        prop_assert!(validate_world_name(".").is_err());
        prop_assert!(validate_world_name("..").is_err());

        let too_long = "a".repeat(MAX_WORLD_NAME_BYTES + extra_len);
        prop_assert!(validate_world_name(&too_long).is_err());

        let with_bad = format!("ok{bad_char}name");
        prop_assert!(validate_world_name(&with_bad).is_err());
    }

    #[test]
    fn directory_json_preserves_order_maps_open_to_loaded_and_marks_default(
        entries in prop::collection::vec((valid_world_name(), any::<bool>(), 0usize..1024usize), 0..16),
        default_name in valid_world_name(),
    ) {
        let worlds: Vec<WorldInfo> = entries
            .iter()
            .map(|(name, open, presence)| WorldInfo {
                name: name.clone(),
                open: *open,
                presence: *presence,
            })
            .collect();

        let json = directory_json(&worlds, &default_name);
        prop_assert_eq!(json.get("default").and_then(|v| v.as_str()), Some(default_name.as_str()));

        let arr = json
            .get("worlds")
            .and_then(|v| v.as_array())
            .ok_or_else(|| TestCaseError::fail("directory_json missing worlds array"))?;
        prop_assert_eq!(arr.len(), worlds.len());

        for (item, expected) in arr.iter().zip(worlds.iter()) {
            prop_assert_eq!(item.get("name").and_then(|v| v.as_str()), Some(expected.name.as_str()));
            prop_assert_eq!(item.get("loaded").and_then(|v| v.as_bool()), Some(expected.open));
            prop_assert_eq!(
                item.get("default").and_then(|v| v.as_bool()),
                Some(expected.name == default_name)
            );
            prop_assert_eq!(
                item.get("presence").and_then(|v| v.as_u64()),
                u64::try_from(expected.presence).ok()
            );
        }
    }

    #[test]
    fn cross_world_allowed_truth_table_invariants(
        access in cross_access_strategy(),
        reader in isolation_strategy(),
        owner in isolation_strategy(),
        owner_write in any::<bool>(),
    ) {
        let allowed = cross_world_allowed(access, reader, owner, owner_write);
        let both_unisolated = matches!(
            (reader, owner),
            (Isolation::Unisolated, Isolation::Unisolated)
        );
        let expected = match access {
            CrossAccess::Read => both_unisolated,
            CrossAccess::Write => both_unisolated && owner_write,
        };
        prop_assert_eq!(allowed, expected);
    }

    #[test]
    fn resolve_error_messages_are_nonempty_and_distinct(_dummy in 0u8..1u8) {
        let all = [
            ResolveError::UnknownWorld,
            ResolveError::InvalidName,
            ResolveError::Busy,
            ResolveError::TooManyWorlds,
            ResolveError::StorageQuota,
            ResolveError::Unavailable,
        ];
        let mut seen = BTreeSet::new();
        for err in all {
            let msg = err.message();
            prop_assert!(!msg.is_empty());
            prop_assert!(seen.insert(msg));
        }
        prop_assert_eq!(seen.len(), all.len());
    }

    #[test]
    fn route_frame_overwrites_world_on_objects_and_preserves_other_keys(
        target_world in valid_world_name(),
        spoofed_world in valid_world_name(),
        action in "[a-z_]{1,16}",
        seq in any::<u64>(),
    ) {
        let frame = serde_json::json!({
            "op": action,
            "seq": seq,
            "world": spoofed_world,
        });
        let routed_str = route_frame(&frame, Some(&target_world));
        let parsed: serde_json::Value = serde_json::from_str(&routed_str)
            .map_err(|err| TestCaseError::fail(format!("parse routed frame: {err}")))?;
        prop_assert_eq!(parsed.get("world").and_then(|v| v.as_str()), Some(target_world.as_str()));
        prop_assert_eq!(parsed.get("op").and_then(|v| v.as_str()), Some(action.as_str()));
        prop_assert_eq!(parsed.get("seq").and_then(|v| v.as_u64()), Some(seq));
    }

    #[test]
    fn route_frame_passthrough_on_none_or_non_object(
        world in valid_world_name(),
        num in any::<i64>(),
        flag in any::<bool>(),
        text in "[a-z0-9 ]{0,24}",
    ) {
        prop_assert_eq!(WORLD_ALPN, b"/id-world/1");

        let obj = serde_json::json!({ "k": text, "n": num });
        prop_assert_eq!(route_frame(&obj, None), obj.to_string());

        for non_obj in [
            serde_json::Value::Null,
            serde_json::Value::Bool(flag),
            serde_json::Value::from(num),
            serde_json::Value::from(text),
            serde_json::json!([1, 2, 3]),
        ] {
            prop_assert_eq!(route_frame(&non_obj, Some(&world)), non_obj.to_string());
            prop_assert_eq!(route_frame(&non_obj, None), non_obj.to_string());
        }
    }
}
