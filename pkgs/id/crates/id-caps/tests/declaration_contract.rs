#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, KNOWN_EXTENSION_NAMESPACES,
    LifecycleState, ProviderDeclaration, ProviderIdentity, SensitivityClass, SignedManifest,
    TtlClass, host_attested_identity,
};
use id_caps::world_caps::{DefaultCeiling, ProviderKind, ProviderSide, RequiredScope};

fn sample_declaration(
    provider: ProviderIdentity,
    manifest_version: u64,
    epoch: u64,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance: "primary".to_owned(),
        name: "acme.sensor".to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("lobby".to_owned()),
        ttl_class: TtlClass::Heartbeat(60),
        issued_at: 1_700_000_000,
        expires_at: Some(1_700_003_600),
        capabilities: vec![CapabilityEntry {
            capability_id: "sensor.read".to_owned(),
            contract_version: ContractVersion { major: 1, minor: 0 },
            argument_schema: "record { channel: string }".to_owned(),
            bounds: vec![DeclaredBound::ArgsBytes(256)],
            required_scope: RequiredScope::Join,
            sensitivity_class: SensitivityClass::S0,
            effect_class: EffectClass::Observation,
            default_ceiling: DefaultCeiling::Excluded,
            store_and_forward: false,
            deprecated: false,
        }],
        extensions: Vec::new(),
    }
}

#[test]
fn contract_version_compatibility_requires_same_major() {
    let v1_0 = ContractVersion { major: 1, minor: 0 };
    let v1_2 = ContractVersion { major: 1, minor: 2 };
    let v2_0 = ContractVersion { major: 2, minor: 0 };
    assert!(v1_0.compatible_with(&v1_2));
    assert!(!v1_0.compatible_with(&v2_0));
    assert!(KNOWN_EXTENSION_NAMESPACES.contains(&"id.display"));
}

#[test]
fn signed_manifest_files_admits_marks_live_and_rejects_rollback() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let provider = ProviderIdentity::from_verifying_key(&key.verifying_key());
    assert_eq!(provider.to_hex().len(), 64);
    assert_eq!(host_attested_identity("builtin").to_hex().len(), 64);

    let decl = sample_declaration(provider, 1, 1);
    let digest = decl.digest();
    assert!(!decl.canonical_bytes().is_empty());
    assert!(decl.capability("sensor.read").is_some());

    let signed = SignedManifest::sign(decl.clone(), &key);
    assert!(signed.verify_signature().is_ok());

    let mut registry = DeclarationRegistry::new();
    let filed_digest = registry.file_signed(&signed, 1_700_000_100).unwrap();
    assert_eq!(filed_digest, digest);
    assert_eq!(
        registry.fetch_by_digest(&filed_digest).unwrap().state,
        LifecycleState::Filed
    );

    let admission = registry
        .admit(&filed_digest, "admin", 1_700_000_101)
        .unwrap();
    assert_eq!(admission.manifest_digest, filed_digest);
    registry.mark_live(&filed_digest).unwrap();
    assert_eq!(registry.declaration_view().len(), 1);

    let rollback = SignedManifest::sign(sample_declaration(provider, 1, 1), &key);
    assert_eq!(
        registry.file_signed(&rollback, 1_700_000_102),
        Err(DeclarationRefusal::RollbackVersion)
    );
}
