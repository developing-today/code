//! Property-based tests for `id_caps::world_caps::client` (#4403, #25105).
//!
//! Covers client-side provider manifests (`CLIENT_FILE_READ_MANIFEST`,
//! `CLIENT_NOTIFY_MANIFEST`, `CLIENT_CATALOG_ENTRIES`), namespace invariants,
//! default-ceiling exclusion, registry alignment, and fail-closed lookup for
//! unregistered `client.*` names.

use id_caps::cap_class::is_known_cap_class;
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY, ProviderKind,
    ProviderSide, RequiredScope, catalog_names, default_ceiling_from, default_ceiling_names,
    is_known,
};
use proptest::prelude::*;

#[test]
fn client_catalog_constants_and_bounds_hold() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
    assert!(
        CLIENT_FILE_READ_MANIFEST
            .side_contract_violation()
            .is_none()
    );
    assert!(CLIENT_NOTIFY_MANIFEST.side_contract_violation().is_none());
    assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());

    let catalog = catalog_names();
    let default_ceiling = default_ceiling_names();
    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(catalog.contains(entry.name));
        assert!(!default_ceiling.contains(entry.name));
    }
}

proptest! {
    #[test]
    fn prop_client_catalog_entries_satisfy_client_side_contract(
        idx in 0..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let Some(entry) = CLIENT_CATALOG_ENTRIES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CLIENT_CATALOG_ENTRIES"));
        };
        prop_assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        prop_assert!(entry.version >= 1);
        prop_assert_eq!(entry.kind, ProviderKind::Request);
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert_eq!(entry.required_scope, RequiredScope::Join);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert!(entry.side_contract_violation().is_none());
        prop_assert!(is_known(entry.name));
        prop_assert!(!default_ceiling_names().contains(entry.name));

        let Some(registered) = PROVIDER_REGISTRY.get(entry.name) else {
            return Err(TestCaseError::fail(format!(
                "client entry {} missing from PROVIDER_REGISTRY",
                entry.name
            )));
        };
        prop_assert_eq!(registered.name, entry.name);
        prop_assert_eq!(registered.version, entry.version);
        prop_assert_eq!(registered.side, entry.side);
        prop_assert_eq!(registered.default_ceiling, entry.default_ceiling);
        prop_assert_eq!(registered.class, entry.class);
    }

    #[test]
    fn prop_client_manifest_classes_are_known_and_disclosing(
        idx in 0..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let Some(entry) = CLIENT_CATALOG_ENTRIES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CLIENT_CATALOG_ENTRIES"));
        };
        prop_assert!(is_known_cap_class(entry.class));
        let resolved = entry.cap_class();
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_unknown());
        prop_assert!(!resolved.is_none());
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(entry.name), resolved);
    }

    #[test]
    fn prop_unregistered_client_namespace_names_fail_closed(
        suffix in "[a-z0-9._\\-]{0,32}",
    ) {
        let candidate = format!("{CLIENT_PROVIDER_NAMESPACE}{suffix}");
        prop_assume!(
            candidate != CLIENT_FILE_READ_NAME && candidate != CLIENT_NOTIFY_NAME
        );
        prop_assert!(!is_known(&candidate));
        prop_assert!(PROVIDER_REGISTRY.get(&candidate).is_none());
        prop_assert!(!default_ceiling_names().contains(&candidate));
        prop_assert!(PROVIDER_REGISTRY.class_for_name(&candidate).is_unknown());
    }

    #[test]
    fn prop_client_entries_excluded_from_arbitrary_subsets_default_ceiling(
        mask in 0u8..4u8,
    ) {
        let mut subset = Vec::new();
        for (idx, entry) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
            if ((mask >> idx) & 1) == 1 {
                subset.push(*entry);
            }
        }
        prop_assert!(default_ceiling_from(&subset).is_empty());
    }
}
