//! Cross-module property-based tests for `used_caps`, `declaration`, and
//! `platform_declaration` invariants in `id-caps`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    ContractVersion, DeclarationRegistry, ProviderIdentity, host_attested_identity,
};
use id_caps::platform_declaration::{
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;

fn catalog_name_strategy() -> impl Strategy<Value = &'static str> {
    let names: Vec<&'static str> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect();
    proptest::sample::select(names)
}

fn subject_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,24}".prop_map(String::from)
}

proptest! {
    #[test]
    fn used_caps_sealed_certification_roundtrip_and_pairing(
        used_vec in proptest::collection::vec(catalog_name_strategy(), 0..=4),
        declared_vec in proptest::collection::vec(catalog_name_strategy(), 0..=4),
        subject in subject_strategy(),
        partial in any::<bool>(),
    ) {
        let used: BTreeSet<String> = used_vec.iter().map(|s| (*s).to_owned()).collect();
        let declared: BTreeSet<String> = declared_vec.iter().map(|s| (*s).to_owned()).collect();
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main".to_owned());

        // #25003: UsedCaps::new must always refuse certified = true.
        prop_assert!(
            UsedCaps::new(used.clone(), true, entry_points.clone(), partial, BTreeSet::new())
                .is_err()
        );

        // Empty entry_points must be rejected.
        prop_assert!(
            UsedCaps::new(used.clone(), false, BTreeSet::new(), partial, BTreeSet::new()).is_err()
        );

        let created = UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new());
        prop_assert!(created.is_ok());
        if let Ok(record) = created {
            prop_assert!(!record.certified());
            prop_assert!(!record.is_certified_pure());

            let serialized = record.to_record_string(&subject);
            let parsed = UsedCaps::parse_record(&serialized);
            prop_assert!(parsed.is_ok());
            if let Ok((parsed_subject, parsed_record)) = parsed {
                prop_assert_eq!(parsed_subject, subject);
                prop_assert_eq!(parsed_record, record.clone());
            }

            let pairing = record.pair_with_declared(&declared);
            prop_assert!(pairing.over_declared.is_none());
            prop_assert!(!pairing.unknown_use);
            for name in &pairing.under_declared {
                prop_assert!(!declared.contains(name));
                prop_assert_ne!(name.as_str(), UNKNOWN_CAP_USAGE_KEY);
            }

            let pure_set = record.used_pure();
            let impure_set = record.used_impure();
            prop_assert!(pure_set.is_disjoint(&impure_set));
        }

        // Invalid JSON / wrong version fails closed.
        prop_assert!(UsedCaps::parse_record("{\"v\":999}").is_err(), "condition must hold");
    }

    #[test]
    fn declaration_contract_version_identity_and_static_catalog(
        maj_a in 0u32..=10,
        min_a in 0u32..=20,
        maj_b in 0u32..=10,
        min_b in 0u32..=20,
        seed in any::<[u8; 32]>(),
        host_a in subject_strategy(),
        host_b in subject_strategy(),
    ) {
        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);

        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();
        let identity = ProviderIdentity::from_verifying_key(&verifying_key);
        prop_assert_eq!(identity.to_hex().len(), 64);
        prop_assert!(identity.verifying_key().is_ok());

        let id_a1 = host_attested_identity(&host_a);
        let id_a2 = host_attested_identity(&host_a);
        prop_assert_eq!(id_a1, id_a2);
        if host_a != host_b {
            prop_assert_ne!(id_a1, host_attested_identity(&host_b));
        }

        let mut registry = DeclarationRegistry::new();
        let loaded = registry.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert!(!loaded.is_empty());
        prop_assert_eq!(
            registry.default_ceiling_names(),
            PROVIDER_REGISTRY.default_ceiling_names()
        );
    }

    #[test]
    fn platform_declaration_sign_verify_and_epoch_monotonicity(
        seed in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1u64..=1_000_000_000,
        use_roc in any::<bool>(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        let decl = if use_roc {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(digest_a, digest_b);

        let signed = SignedPlatformDeclaration::sign(decl, &signing_key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(None).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());
        // Epoch replay or rollback must fail closed.
        prop_assert!(signed.verify_and_validate(Some(epoch)).is_err());
        prop_assert!(signed.verify_and_validate(Some(epoch.saturating_add(1))).is_err());

        // Tampering with the signed declaration invalidates verification.
        let mut tampered = signed;
        tampered.declaration.epoch = epoch.saturating_add(1);
        prop_assert!(tampered.verify_signature().is_err());
    }
}
