#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationScope, EffectClass,
    KNOWN_EXTENSION_NAMESPACES, ManifestExtension, ProviderIdentity, SensitivityClass, TtlClass,
    host_attested_identity,
};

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
