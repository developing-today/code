//! Property-based tests for `id_worlds::world_hub` pure validation and directory JSON (#20785).

use std::collections::BTreeSet;
use std::time::Duration;

use id_worlds::world_hub::{
    DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo, directory_json,
    validate_world_name,
};
use proptest::prelude::*;

fn valid_world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn world_info_strategy() -> impl Strategy<Value = WorldInfo> {
    (valid_world_name_strategy(), any::<bool>(), 0_usize..10_000).prop_map(
        |(name, open, presence)| WorldInfo {
            name,
            open,
            presence,
        },
    )
}

proptest! {
    #[test]
    fn valid_world_names_within_bounds_are_always_accepted(
        name in valid_world_name_strategy(),
    ) {
        prop_assert!(name.len() <= MAX_WORLD_NAME_BYTES);
        prop_assert!(validate_world_name(&name).is_ok());
    }

    #[test]
    fn oversized_world_names_are_always_rejected(
        prefix in "[a-z0-9_-]{64}",
        suffix in "[a-z0-9_-]{1,32}",
    ) {
        let oversized = format!("{prefix}{suffix}");
        prop_assert!(oversized.len() > MAX_WORLD_NAME_BYTES);
        prop_assert!(validate_world_name(&oversized).is_err());
    }

    #[test]
    fn names_with_disallowed_characters_are_rejected(
        left in "[a-z0-9_-]{0,16}",
        bad in prop_oneof![
            Just('A'),
            Just('Z'),
            Just('/'),
            Just('\\'),
            Just('.'),
            Just(' '),
            Just(':'),
            Just('@'),
        ],
        right in "[a-z0-9_-]{0,16}",
    ) {
        let candidate = format!("{left}{bad}{right}");
        prop_assert!(validate_world_name(&candidate).is_err());
    }

    #[test]
    fn directory_json_preserves_order_loaded_flag_default_match_and_presence(
        worlds in prop::collection::vec(world_info_strategy(), 0..24),
        default_name in valid_world_name_strategy(),
    ) {
        let json = directory_json(&worlds, &default_name);
        prop_assert_eq!(json["default"].as_str(), Some(default_name.as_str()));

        let Some(entries) = json["worlds"].as_array() else {
            return Err(TestCaseError::fail("directory_json missing worlds array".to_owned()));
        };
        prop_assert_eq!(entries.len(), worlds.len());

        for (entry, info) in entries.iter().zip(worlds.iter()) {
            prop_assert_eq!(entry["name"].as_str(), Some(info.name.as_str()));
            prop_assert_eq!(entry["loaded"].as_bool(), Some(info.open));
            prop_assert_eq!(entry["default"].as_bool(), Some(info.name == default_name));
            prop_assert_eq!(entry["presence"].as_u64(), Some(info.presence as u64));
        }
    }
}

#[test]
fn default_world_name_limits_and_resolve_error_messages_hold_invariants() {
    assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
    assert!(validate_world_name("").is_err());
    assert!(validate_world_name(".").is_err());
    assert!(validate_world_name("..").is_err());

    let limits = HubLimits::default();
    assert!(limits.max_open_worlds > 0);
    assert!(limits.max_sessions > 0);
    assert_eq!(limits.signed_boot_window, Duration::ZERO);
    assert_eq!(limits.max_worlds_per_account, 0);
    assert_eq!(limits.max_storage_bytes_per_account, 0);

    let variants = [
        ResolveError::UnknownWorld,
        ResolveError::InvalidName,
        ResolveError::Busy,
        ResolveError::TooManyWorlds,
        ResolveError::StorageQuota,
        ResolveError::Unavailable,
    ];
    let mut messages = BTreeSet::new();
    for variant in variants {
        let msg = variant.message();
        assert!(!msg.is_empty());
        assert!(msg.is_ascii());
        assert!(messages.insert(msg));
    }
    assert_eq!(messages.len(), variants.len());
}
