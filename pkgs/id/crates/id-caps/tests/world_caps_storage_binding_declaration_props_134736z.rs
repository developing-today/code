//! Property-based tests for `world_caps`, `storage_binding`, and `declaration`.
//!
//! Producer batch `20261223-134736z` (Refs #4403, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationScope, DeclaredBound,
    EffectClass, ProviderDeclaration, ProviderIdentity, SensitivityClass, SignedManifest, TtlClass,
};
use id_caps::storage_binding::{
    StoreBackend, StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::storage_needs_from_app_toml;
use id_caps::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope, parse_wants,
};
use proptest::prelude::*;

fn sample_decl(key: &SigningKey, version: u64, epoch: u64) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        instance: "main".to_owned(),
        name: "audit.echo".to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version: version,
        epoch,
        scope: DeclarationScope::World("world-1".to_owned()),
        ttl_class: TtlClass::Heartbeat(300),
        issued_at: 100,
        expires_at: Some(10_000),
        capabilities: vec![CapabilityEntry {
            capability_id: "echo".to_owned(),
            contract_version: ContractVersion { major: 1, minor: 0 },
            argument_schema: "record { text: string }".to_owned(),
            bounds: vec![DeclaredBound::ArgsBytes(4096)],
            required_scope: RequiredScope::Chat,
            sensitivity_class: SensitivityClass::S1,
            effect_class: EffectClass::Actuation,
            default_ceiling: DefaultCeiling::Excluded,
            store_and_forward: false,
            deprecated: false,
        }],
        extensions: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_caps_registry_contracts_and_parse_wants_reject_non_object_args(
        bad_idx in 0usize..4,
    ) {
        for entry in PROVIDER_REGISTRY.entries() {
            prop_assert!(entry.side_contract_violation().is_none());
            prop_assert!(PROVIDER_REGISTRY.get(entry.name).is_some());
        }
        prop_assert!(PROVIDER_REGISTRY.default_ceiling_names().is_subset(&PROVIDER_REGISTRY.catalog_names()));

        let bad_args = ["42", "\"text\"", "[1,2]", "true"][bad_idx];
        let doc = format!(r#"{{"requests":[{{"id":"r1","cap":"records.read","args":{bad_args}}}]}}"#);
        prop_assert!(parse_wants(&doc).is_err());

        let ok_doc = r#"{"v":1,"subscribe":["players"],"requests":[{"id":"r1","cap":"time.now"}]}"#;
        let wants = parse_wants(ok_doc).expect("valid wants parses");
        prop_assert_eq!(wants.requests.len(), 1);
    }

    #[test]
    fn storage_binding_enum_roundtrips_and_ephemeral_binding_readiness(
        max_bytes in 64u64..1_000_000,
    ) {
        for b in StoreBackend::ALL {
            prop_assert_eq!(StoreBackend::parse(b.as_str()), Some(b));
            prop_assert_eq!(b.to_string(), b.as_str());
        }
        for d in StoreDurability::ALL {
            prop_assert_eq!(StoreDurability::parse(d.as_str()), Some(d));
            prop_assert_eq!(d.to_string(), d.as_str());
        }

        let app_toml = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\nrequired = true\n"
        );
        // Current plane format: needs are bound to stores explicitly
        // via [storage.bindings]; there is no "memory" backend (redb
        // is the local store).
        let plane_toml = "[storage.stores.mem]\nbackend = \"redb\"\nkinds = [\"ephemeral_session_scratch\"]\ndurability = \"ephemeral\"\nsession_wipe = true\n[storage.bindings]\nscratch = \"mem\"\n";

        let needs = storage_needs_from_app_toml(&app_toml).expect("valid needs");
        let plane = storage_plane_from_toml(plane_toml).expect("valid plane");
        let report = bind_storage_needs(&needs, &plane);
        prop_assert!(report.is_launch_ready(&needs));
        prop_assert_eq!(report.bound_store("scratch"), Some("mem"));
        prop_assert_eq!(report.shortfall_count(), 0);
    }

    #[test]
    fn declaration_signed_manifest_verifies_and_detects_tampering(
        seed_byte in any::<u8>(),
        version in 1u64..1000,
        epoch in 1u64..100,
    ) {
        let sk = SigningKey::from_bytes(&[seed_byte; 32]);
        let decl = sample_decl(&sk, version, epoch);
        let digest1 = decl.digest();
        let digest2 = decl.digest();
        prop_assert_eq!(digest1, digest2);

        let mut signed = SignedManifest::sign(decl, &sk);
        prop_assert!(signed.verify_signature().is_ok());

        // Tampering with manifest_version must invalidate signature.
        signed.declaration.manifest_version = version.saturating_add(1);
        prop_assert!(signed.verify_signature().is_err());

        // ContractVersion compatibility requires same major and self.minor >= other.minor.
        let v1 = ContractVersion { major: 1, minor: 2 };
        let v2 = ContractVersion { major: 1, minor: 1 };
        let v3 = ContractVersion { major: 2, minor: 0 };
        prop_assert!(v1.compatible_with(&v2));
        prop_assert!(!v1.compatible_with(&v3));
    }
}
