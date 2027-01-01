//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `ProviderSide` namespace /
//! default-ceiling contract and `ProviderKind` vs `ArgumentSchema` alignment across all 97
//! `PRODUCTION_CATALOG_ENTRIES`):
//! - Every `ProviderSide::Client` entry starts with `CLIENT_PROVIDER_NAMESPACE` (`"client."`) and
//!   sets `DefaultCeiling::Excluded`
//! - Every `ProviderSide::Host` entry does not start with `CLIENT_PROVIDER_NAMESPACE`
//! - Every entry has `version >= 1`
//! - `ProviderKind::PlatformModule` uses `ArgumentSchema::NotApplicable` and
//!   `ProviderKind::Subscription` uses `ArgumentSchema::Subscription(_)`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    ArgumentSchema, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES,
    ProviderKind, ProviderSide,
};

#[test]
fn production_catalog_provider_side_and_schema_invariants() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert!(entry.version >= 1, "{} version must be >= 1", entry.name);

        match entry.side {
            ProviderSide::Client => {
                assert!(
                    entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                    "client provider {} must start with {CLIENT_PROVIDER_NAMESPACE}",
                    entry.name
                );
                assert_eq!(
                    entry.default_ceiling,
                    DefaultCeiling::Excluded,
                    "client provider {} must be DefaultCeiling::Excluded",
                    entry.name
                );
            }
            ProviderSide::Host => {
                assert!(
                    !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                    "host provider {} must not start with {CLIENT_PROVIDER_NAMESPACE}",
                    entry.name
                );
            }
        }

        match entry.kind {
            ProviderKind::PlatformModule => {
                assert_eq!(
                    entry.argument_schema,
                    ArgumentSchema::NotApplicable,
                    "platform module {} must use ArgumentSchema::NotApplicable",
                    entry.name
                );
            }
            ProviderKind::Subscription => {
                assert!(
                    matches!(entry.argument_schema, ArgumentSchema::Subscription(_)),
                    "subscription {} must use ArgumentSchema::Subscription",
                    entry.name
                );
            }
            ProviderKind::Request | ProviderKind::Event => {}
        }
    }
}
