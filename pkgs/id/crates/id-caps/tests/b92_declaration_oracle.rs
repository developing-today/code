#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    project_static, ContractVersion, DeclarationRefusal, DeclarationRegistry, LifecycleState,
    ProviderIdentity, SignedManifest, CURRENT_FORMAT_VERSION,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn contract_version_compatibility_tracks_major_and_minor() {
    let v1_0 = ContractVersion { major: 1, minor: 0 };
    let v1_2 = ContractVersion { major: 1, minor: 2 };
    let v2_0 = ContractVersion { major: 2, minor: 0 };
    assert!(v1_2.compatible_with(&v1_0));
    assert!(!v2_0.compatible_with(&v1_0));
}

#[test]
fn static_catalog_projects_and_loads_live_declarations() {
    let mut registry = DeclarationRegistry::new();
    let digests = registry.load_static_catalog(&PROVIDER_REGISTRY);
    assert!(!digests.is_empty());
    let first = registry.fetch_by_digest(&digests[0]).unwrap();
    assert_eq!(first.state, LifecycleState::Live);
    assert_eq!(first.declaration.format_version, CURRENT_FORMAT_VERSION);
    assert!(!registry.declaration_view().is_empty());
}

#[test]
fn signed_manifest_verifies_valid_signature_and_rejects_tampering() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let entry = PROVIDER_REGISTRY.entries().first().unwrap();
    let mut decl = project_static(entry);
    decl.provider = ProviderIdentity::from_verifying_key(&key.verifying_key());
    decl.name = "custom.oracle.provider".to_owned();

    let mut signed = SignedManifest::sign(decl, &key);
    assert!(signed.verify_signature().is_ok());

    signed.declaration.manifest_version += 1;
    assert_eq!(
        signed.verify_signature().unwrap_err(),
        DeclarationRefusal::BadSignature
    );
}
