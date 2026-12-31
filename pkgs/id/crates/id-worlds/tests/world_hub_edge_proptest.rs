//! Property-based edge tests for `id_worlds::world_hub` (Refs #20785).

use std::collections::BTreeSet;
use std::sync::Arc;

use proptest::prelude::*;

use id_worlds::world::Isolation;
use id_worlds::world_hub::{
    CrossAccess, HubLimits, MAX_WORLD_NAME_BYTES, OpenFuture, ResolveError, WorldHub, WorldInfo,
    WorldOpener, cross_world_allowed, directory_json, validate_world_name,
};

struct EmptyOpener;

impl WorldOpener for EmptyOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, _name: &str) -> bool {
        false
    }

    fn list(&self) -> Vec<String> {
        Vec::new()
    }

    fn durable(&self) -> bool {
        true
    }
}

fn valid_world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn isolation_strategy() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn cross_access_strategy() -> impl Strategy<Value = CrossAccess> {
    prop_oneof![Just(CrossAccess::Read), Just(CrossAccess::Write)]
}

fn world_info_strategy() -> impl Strategy<Value = WorldInfo> {
    (valid_world_name_strategy(), any::<bool>(), 0usize..512).prop_map(|(name, open, presence)| {
        WorldInfo {
            name,
            open,
            presence,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn validate_world_name_accepts_valid_and_rejects_invalid_names(
        valid in valid_world_name_strategy(),
        extra_len in 1usize..16,
        bad_name in prop_oneof![
            Just(String::new()),
            Just(String::from(".")),
            Just(String::from("..")),
            "[A-Z][a-z0-9_-]{0,12}",
            "[a-z]{1,6}/[a-z]{1,6}",
            "[a-z]{1,6} [a-z]{1,6}",
        ]
    ) {
        prop_assert!(validate_world_name(&valid).is_ok());

        let too_long = "a".repeat(MAX_WORLD_NAME_BYTES.saturating_add(extra_len));
        prop_assert!(validate_world_name(&too_long).is_err());
        prop_assert!(validate_world_name(&bad_name).is_err());
    }

    #[test]
    fn cross_world_allowed_truth_table_invariants(
        access in cross_access_strategy(),
        reader in isolation_strategy(),
        owner in isolation_strategy(),
        owner_write in any::<bool>()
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
        if matches!(reader, Isolation::Isolated) || matches!(owner, Isolation::Isolated) {
            prop_assert!(!allowed);
        }
    }

    #[test]
    fn directory_json_preserves_counts_loaded_flag_and_default_marker(
        worlds in prop::collection::vec(world_info_strategy(), 0..12),
        default_world in valid_world_name_strategy()
    ) {
        let payload = directory_json(&worlds, &default_world);
        prop_assert_eq!(
            payload.get("default").and_then(serde_json::Value::as_str),
            Some(default_world.as_str())
        );
        let items = payload
            .get("worlds")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| TestCaseError::fail("directory_json missing worlds array"))?;
        prop_assert_eq!(items.len(), worlds.len());

        for (info, entry) in worlds.iter().zip(items.iter()) {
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
                Some(info.name == default_world)
            );
            let expected_presence = u64::try_from(info.presence)
                .map_err(|err| TestCaseError::fail(format!("presence conversion failed: {err}")))?;
            prop_assert_eq!(
                entry.get("presence").and_then(serde_json::Value::as_u64),
                Some(expected_presence)
            );
        }
    }

    #[test]
    fn world_hub_pinned_view_and_invalid_name_rejection(
        default_name in valid_world_name_strategy(),
        pin_name in valid_world_name_strategy(),
        other_name in valid_world_name_strategy(),
        invalid_name in prop_oneof![
            Just(String::new()),
            Just(String::from("..")),
            "[A-Z]{1,8}",
            "[a-z]{1,4}/[a-z]{1,4}",
        ]
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
        let hub = WorldHub::new(
            Arc::new(EmptyOpener),
            None,
            default_name.clone(),
            HubLimits::default(),
        );
        prop_assert_eq!(hub.default_world(), default_name.as_str());
        prop_assert_eq!(hub.pinned_world(), None);

        let pinned = hub.pinned_to(&pin_name);
        prop_assert_eq!(pinned.default_world(), pin_name.as_str());
        prop_assert_eq!(pinned.pinned_world(), Some(pin_name.as_str()));

        rt.block_on(async {
            let bad = hub.lease(Some(&invalid_name), None).await;
            prop_assert_eq!(bad.err(), Some(ResolveError::InvalidName));

            if other_name != pin_name {
                let denied = pinned.lease(Some(&other_name), None).await;
                prop_assert_eq!(denied.err(), Some(ResolveError::UnknownWorld));
            }
            Ok(())
        })?;
    }
}

#[test]
fn resolve_error_messages_are_distinct_and_non_empty() {
    let variants = [
        ResolveError::UnknownWorld,
        ResolveError::InvalidName,
        ResolveError::Busy,
        ResolveError::TooManyWorlds,
        ResolveError::StorageQuota,
        ResolveError::Unavailable,
    ];
    let mut seen = BTreeSet::new();
    for variant in variants {
        let msg = variant.message();
        assert!(!msg.is_empty());
        assert!(seen.insert(msg));
    }
}
