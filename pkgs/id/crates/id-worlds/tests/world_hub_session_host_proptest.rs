//! Property-based tests for `world_hub` and `session_host` invariants.
//!
//! Covers world-name validation, cross-world isolation matrix, directory JSON
//! serialization shape, pinned hub views, admin token verification, jurisdiction
//! admission, and per-account storage charge/release arithmetic.

use id_worlds::groups::Isolation;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldHub,
    WorldInfo, cross_world_allowed, directory_json, validate_world_name,
};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

fn valid_world_name_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            prop::char::range('a', 'z'),
            prop::char::range('0', '9'),
            Just('-'),
            Just('_'),
        ],
        1..=MAX_WORLD_NAME_BYTES,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_validate_world_name_matches_strict_charset_and_bounds(
        raw in "[ -~]{0,80}"
    ) {
        let expected_ok = !raw.is_empty()
            && raw.len() <= MAX_WORLD_NAME_BYTES
            && raw != "."
            && raw != ".."
            && raw
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        prop_assert_eq!(validate_world_name(&raw).is_ok(), expected_ok);
    }

    #[test]
    fn prop_cross_world_allowed_matrix_invariant(
        is_write in any::<bool>(),
        reader_unisolated in any::<bool>(),
        owner_unisolated in any::<bool>(),
        owner_write in any::<bool>(),
    ) {
        let access = if is_write {
            CrossAccess::Write
        } else {
            CrossAccess::Read
        };
        let reader = if reader_unisolated {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };
        let owner = if owner_unisolated {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };

        let expected = reader_unisolated && owner_unisolated && (!is_write || owner_write);
        prop_assert_eq!(
            cross_world_allowed(access, reader, owner, owner_write),
            expected
        );
    }

    #[test]
    fn prop_directory_json_preserves_shape_and_default_flag(
        entries in proptest::collection::vec(
            (valid_world_name_strategy(), any::<bool>(), 0usize..=10_000usize),
            0..=16
        ),
        default_name in valid_world_name_strategy(),
    ) {
        let infos: Vec<WorldInfo> = entries
            .iter()
            .map(|(name, open, presence)| WorldInfo {
                name: name.clone(),
                open: *open,
                presence: *presence,
            })
            .collect();

        let json = directory_json(&infos, &default_name);
        prop_assert_eq!(json["default"].as_str(), Some(default_name.as_str()));

        let arr = json["worlds"].as_array();
        prop_assert!(arr.is_some());
        if let Some(arr) = arr {
            prop_assert_eq!(arr.len(), infos.len());
            for (item, info) in arr.iter().zip(infos.iter()) {
                prop_assert_eq!(item["name"].as_str(), Some(info.name.as_str()));
                prop_assert_eq!(item["loaded"].as_bool(), Some(info.open));
                prop_assert_eq!(item["default"].as_bool(), Some(info.name == default_name));
                prop_assert_eq!(
                    item["presence"].as_u64(),
                    u64::try_from(info.presence).ok()
                );
            }
        }
    }

    #[test]
    fn prop_hub_pin_admin_jurisdiction_and_storage_ledger_invariants(
        world_name in valid_world_name_strategy(),
        pin_name in valid_world_name_strategy(),
        admin_token in "[a-zA-Z0-9_-]{1,32}",
        wrong_suffix in "[a-zA-Z0-9]{1,8}",
        caller_jurisdiction in prop::option::of("[a-z]{2,8}"),
        ops in proptest::collection::vec((any::<bool>(), 0u64..=1_000_000u64), 0..=24),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new(&world_name, WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let service = WorldService::new(handle, Some(admin_token.clone()));
            let hub = WorldHub::single_named(&world_name, service);

            // Default constants and error messages remain non-empty.
            assert_eq!(DEFAULT_WORLD_NAME, "lobby");
            let limits = HubLimits::default();
            assert!(limits.max_open_worlds > 0);
            assert!(limits.max_sessions > 0);
            for err in [
                ResolveError::UnknownWorld,
                ResolveError::InvalidName,
                ResolveError::Busy,
                ResolveError::TooManyWorlds,
                ResolveError::StorageQuota,
                ResolveError::Unavailable,
            ] {
                assert!(!err.message().is_empty());
            }

            // Pinning isolates the view without mutating the parent hub.
            assert_eq!(hub.pinned_world(), None);
            assert_eq!(hub.default_world(), world_name.as_str());
            let pinned = hub.pinned_to(&pin_name);
            assert_eq!(pinned.pinned_world(), Some(pin_name.as_str()));
            assert_eq!(pinned.default_world(), pin_name.as_str());
            assert_eq!(hub.pinned_world(), None);

            // Admin token exact-match check.
            assert!(hub.admin_ok(&admin_token));
            let wrong = format!("{admin_token}{wrong_suffix}");
            assert!(!hub.admin_ok(&wrong));
            assert!(!hub.admin_ok(""));

            // Unpartitioned hub admits any caller jurisdiction.
            assert_eq!(hub.partition(), None);
            assert!(hub.admits_caller_jurisdiction(caller_jurisdiction.as_deref()));

            // Unbounded storage ledger tracks saturating add/sub accurately.
            assert_eq!(hub.storage_limit_per_account(), 0);
            let mut expected_bytes: u64 = 0;
            for (is_charge, amount) in ops {
                if is_charge {
                    if let Ok(()) = hub.try_charge_storage_as("acct-a", amount) {
                        expected_bytes = expected_bytes.saturating_add(amount);
                    }
                } else {
                    hub.release_storage_as("acct-a", amount);
                    expected_bytes = expected_bytes.saturating_sub(amount);
                }
                assert_eq!(hub.storage_charged_by("acct-a"), expected_bytes);
            }
            hub.release_storage_as("acct-a", u64::MAX);
            assert_eq!(hub.storage_charged_by("acct-a"), 0);

            if let Some(svc) = hub.open_service(&world_name) {
                let _ = svc.world().shutdown().await;
            }
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
