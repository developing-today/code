#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY, ProviderSide,
};

#[test]
fn client_manifests_carry_client_namespace_and_pass_side_contract() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert!(!CLIENT_CATALOG_ENTRIES.is_empty());

    for manifest in CLIENT_CATALOG_ENTRIES {
        assert!(manifest.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(manifest.side, ProviderSide::Client);
        assert_eq!(manifest.side_contract_violation(), None);
        assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
    }
}

#[test]
fn client_file_read_and_notify_constants_and_registry_lookup() {
    assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
    assert!(MAX_CLIENT_FILE_READ_BYTES > 0);
    assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES > 0);

    assert!(PROVIDER_REGISTRY.get(CLIENT_FILE_READ_NAME).is_some());
    assert!(PROVIDER_REGISTRY.get(CLIENT_NOTIFY_NAME).is_some());
}

#[test]
fn client_providers_never_appear_in_default_ceiling() {
    let defaults = PROVIDER_REGISTRY.default_ceiling_names();
    for manifest in CLIENT_CATALOG_ENTRIES {
        assert!(!defaults.contains(manifest.name));
    }
}
