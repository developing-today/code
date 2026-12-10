#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRefusal, DeclarationRegistry,
    DeclarationScope, EffectClass, KNOWN_EXTENSION_NAMESPACES, LifecycleState, ManifestExtension,
    ProviderIdentity, SensitivityClass, SignedManifest, TtlClass, host_attested_identity,
    project_static,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn contract_version_compatibility_matches_major_only() {
    let v1_0 = ContractVersion { major: 1, minor: 0 };
    let v1_7 = ContractVersion { major: 1, minor: 7 };
    let v2_0 = ContractVersion { major: 2, minor: 0 };

    assert!(v1_0.compatible_with(&v1_7));
    assert!(v1_7.compatible_with(&v1_0));
    assert!(!v1_0.compatible_with(&v2_0));
    assert!(!v2_0.compatible_with(&v1_7));
}

#[test]
fn host_attested_identity_is_deterministic_and_distinct() {
    let a1 = host_attested_identity("provider.alpha");
    let a2 = host_attested_identity("provider.alpha");
    let b = host_attested_identity("provider.beta");

    assert_eq!(a1, a2);
    assert_ne!(a1, b);
    assert_eq!(a1.to_hex().len(), 64);
    assert_eq!(ProviderIdentity(a1.0), a2);
}

#[test]
fn declaration_vocabulary_constants_and_variants_are_well_formed() {
    assert_eq!(CURRENT_FORMAT_VERSION, 1);
    assert!(KNOWN_EXTENSION_NAMESPACES.contains(&"id.display"));

    let ext = ManifestExtension {
        namespace: "id.display".to_owned(),
        required: false,
        value: "compact".to_owned(),
    };
    assert_eq!(ext.namespace, "id.display");
    assert_ne!(SensitivityClass::S0, SensitivityClass::S3);
    assert_ne!(EffectClass::Observation, EffectClass::Actuation);
    assert_ne!(
        DeclarationScope::World("w1".to_owned()),
        DeclarationScope::Server("w1".to_owned())
    );
    assert_ne!(TtlClass::Static, TtlClass::Heartbeat(30));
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
