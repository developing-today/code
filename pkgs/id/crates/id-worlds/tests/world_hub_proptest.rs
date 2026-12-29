//! Property-based tests for `world_hub` name validation, cross-world access,
//! directory JSON serialization, and error/limit invariants (Refs #20785).
//! ABI drift audit (2026-12-28T19:29:20Z, base 98ec133e3449): pure Rust
//! property-based test suite exercising pkgs/id/crates/id-worlds/src/world_hub.rs
//! with zero FFI symbols, host shims, or Roc platform bindings; no drift against
//! pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md, or
//! pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::world::Isolation;
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo,
    cross_world_allowed, directory_json, validate_world_name,
};
use proptest::prelude::*;

fn isolation_strategy() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn cross_access_strategy() -> impl Strategy<Value = CrossAccess> {
    prop_oneof![Just(CrossAccess::Read), Just(CrossAccess::Write)]
}

fn world_info_strategy() -> impl Strategy<Value = WorldInfo> {
    ("[a-z0-9_-]{1,16}", any::<bool>(), 0usize..512usize).prop_map(|(name, open, presence)| {
        WorldInfo {
            name,
            open,
            presence,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_validate_world_name_matches_charset_and_length_oracle(
        candidate in prop_oneof![
            "[a-z0-9_-]{1,64}",
            "[a-z0-9_-]{65,96}",
            "\\PC{0,80}",
            Just(String::new()),
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just("Lobby".to_owned()),
            Just("a/b".to_owned()),
        ],
    ) {
        let expected_ok = !candidate.is_empty()
            && candidate.len() <= MAX_WORLD_NAME_BYTES
            && candidate
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        prop_assert_eq!(validate_world_name(&candidate).is_ok(), expected_ok);
        prop_assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
    }

    #[test]
    fn prop_cross_world_allowed_truth_table_and_write_implies_read(
        access in cross_access_strategy(),
        reader in isolation_strategy(),
        owner in isolation_strategy(),
        owner_write in any::<bool>(),
    ) {
        let both_unisolated = matches!(
            (reader, owner),
            (Isolation::Unisolated, Isolation::Unisolated)
        );
        let expected = match access {
            CrossAccess::Read => both_unisolated,
            CrossAccess::Write => both_unisolated && owner_write,
        };
        let actual = cross_world_allowed(access, reader, owner, owner_write);
        prop_assert_eq!(actual, expected);

        let can_read = cross_world_allowed(CrossAccess::Read, reader, owner, owner_write);
        let can_write = cross_world_allowed(CrossAccess::Write, reader, owner, owner_write);
        if can_write {
            prop_assert!(can_read);
        }
    }

    #[test]
    fn prop_directory_json_preserves_order_loaded_flag_and_default_marker(
        worlds in prop::collection::vec(world_info_strategy(), 0..=16),
        default_name in "[a-z0-9_-]{1,16}",
    ) {
        let value = directory_json(&worlds, &default_name);
        prop_assert_eq!(
            value.get("default").and_then(serde_json::Value::as_str),
            Some(default_name.as_str())
        );

        let Some(entries) = value.get("worlds").and_then(serde_json::Value::as_array) else {
            return Err(TestCaseError::fail("directory_json missing worlds array"));
        };
        prop_assert_eq!(entries.len(), worlds.len());

        for (entry, info) in entries.iter().zip(&worlds) {
            prop_assert_eq!(
                entry.get("name").and_then(serde_json::Value::as_str),
                Some(info.name.as_str())
            );
            prop_assert_eq!(
                entry.get("loaded").and_then(serde_json::Value::as_bool),
                Some(info.open)
            );
            prop_assert_eq!(
                entry.get("default").and_then(serde_json::Value::as_bool),
                Some(info.name == default_name)
            );
            prop_assert_eq!(
                entry.get("presence").and_then(serde_json::Value::as_u64),
                Some(info.presence as u64)
            );
        }
    }
}

#[test]
fn resolve_error_messages_are_distinct_and_hub_limits_default_is_bounded() {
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

    let defaults = HubLimits::default();
    assert!(defaults.max_open_worlds > 0);
    assert!(defaults.max_sessions > 0);
}
