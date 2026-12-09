#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRegistry, KNOWN_EXTENSION_NAMESPACES,
    ProviderIdentity, host_attested_identity,
};
use id_caps::world_caps::ProviderRegistry;

#[test]
fn provider_identity_verifying_key_and_hex_round_trip() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let verifying = key.verifying_key();
    let id = ProviderIdentity::from_verifying_key(&verifying);

    assert_eq!(id.verifying_key().unwrap(), verifying);
    assert_eq!(id.to_hex().len(), 64);
    assert_eq!(CURRENT_FORMAT_VERSION, 1);
    assert!(KNOWN_EXTENSION_NAMESPACES.contains(&"id.display"));
}

#[test]
fn contract_version_compatibility_checks_major_and_minor() {
    let v1_0 = ContractVersion { major: 1, minor: 0 };
    let v1_2 = ContractVersion { major: 1, minor: 2 };
    let v2_0 = ContractVersion { major: 2, minor: 0 };

    assert!(v1_2.compatible_with(&v1_0));
    assert!(v1_0.compatible_with(&v1_0));
    assert!(!v1_0.compatible_with(&v2_0));
    assert!(!v2_0.compatible_with(&v1_0));
}

#[test]
fn host_attested_identity_is_deterministic_per_name() {
    let a1 = host_attested_identity("core.clock");
    let a2 = host_attested_identity("core.clock");
    let b = host_attested_identity("core.storage");

    assert_eq!(a1, a2);
    assert_ne!(a1, b);
}

#[test]
fn declaration_registry_loads_static_catalog_and_exposes_cards() {
    let mut decl_reg = DeclarationRegistry::new();
    let static_reg = ProviderRegistry::default();
    let digests = decl_reg.load_static_catalog(&static_reg);

    assert!(!digests.is_empty());
    assert!(decl_reg.fetch_by_digest(&digests[0]).is_some());
    assert!(!decl_reg.declaration_view().is_empty());
    assert!(!decl_reg.default_ceiling_names().is_empty());
}
