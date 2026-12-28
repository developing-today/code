//! Property-based tests for `world_hub` naming, directory JSON, and cross-world
//! isolation rules (`id-worlds` audit wave 47, Refs #20785).

use id_worlds::world::Isolation;
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, MAX_WORLD_NAME_BYTES, WorldInfo, cross_world_allowed,
    directory_json, validate_world_name,
};
use proptest::prelude::*;

fn arb_valid_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,30}"
}

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Unisolated), Just(Isolation::Isolated)]
}

proptest! {
    #[test]
    fn world_name_validation_accepts_valid_and_rejects_oversized_or_empty(
        valid in arb_valid_world_name(),
        extra in 1usize..64,
    ) {
        prop_assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
        prop_assert!(validate_world_name(&valid).is_ok());
        prop_assert!(validate_world_name("").is_err());

        let oversized = "a".repeat(MAX_WORLD_NAME_BYTES + extra);
        prop_assert!(validate_world_name(&oversized).is_err());
    }

    #[test]
    fn cross_world_allowed_matches_isolation_and_write_policy(
        reader in arb_isolation(),
        owner in arb_isolation(),
        owner_write in any::<bool>(),
    ) {
        let both_open = reader == Isolation::Unisolated && owner == Isolation::Unisolated;
        prop_assert_eq!(
            cross_world_allowed(CrossAccess::Read, reader, owner, owner_write),
            both_open
        );
        prop_assert_eq!(
            cross_world_allowed(CrossAccess::Write, reader, owner, owner_write),
            both_open && owner_write
        );
        // Write permission is always at least as strict as read permission.
        if cross_world_allowed(CrossAccess::Write, reader, owner, owner_write) {
            prop_assert!(cross_world_allowed(CrossAccess::Read, reader, owner, owner_write));
        }
    }

    #[test]
    fn directory_json_preserves_world_count_loaded_default_and_presence(
        entries in prop::collection::vec((arb_valid_world_name(), any::<bool>(), 0usize..500), 0..16),
        default_name in arb_valid_world_name(),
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
        let arr = json["worlds"]
            .as_array()
            .ok_or_else(|| TestCaseError::fail("worlds must be a JSON array"))?;
        prop_assert_eq!(arr.len(), infos.len());

        for (item, info) in arr.iter().zip(&infos) {
            prop_assert_eq!(item["name"].as_str(), Some(info.name.as_str()));
            prop_assert_eq!(item["loaded"].as_bool(), Some(info.open));
            prop_assert_eq!(item["default"].as_bool(), Some(info.name == default_name));
            prop_assert_eq!(
                item["presence"].as_u64(),
                Some(u64::try_from(info.presence).unwrap_or(u64::MAX))
            );
        }
    }
}
