//! Cross-module property-based tests for `declaration` and `used_caps`
//! (`20261225-051302z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T05:13:02Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T23:13:02-06:00`
//! - Randomization seed: `Gemini|2026-12-25T05:13:02Z|2026-12-24T23:13:02-06:00`

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, LifecycleState,
    ProviderDeclaration, ProviderIdentity, SensitivityClass, SignedManifest, TtlClass,
    host_attested_identity,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{DefaultCeiling, ProviderKind, ProviderSide, RequiredScope};
use proptest::prelude::*;

fn make_declaration(
    provider: ProviderIdentity,
    manifest_version: u64,
    epoch: u64,
    cap_id: &str,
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
            capability_id: cap_id.to_owned(),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_declaration_contract_version_signing_lifecycle_and_rollback_refusal(
        key_byte in 1_u8..=250_u8,
        major_a in 0_u16..10_u16,
        minor_a in 0_u16..20_u16,
        major_b in 0_u16..10_u16,
        minor_b in 0_u16..20_u16,
        version in 1_u64..100_u64,
    ) {
        let va = ContractVersion {
            major: major_a.into(),
            minor: minor_a.into(),
        };
        let vb = ContractVersion {
            major: major_b.into(),
            minor: minor_b.into(),
        };
        prop_assert_eq!(va.compatible_with(&vb), major_a == major_b);

        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let provider = ProviderIdentity::from_verifying_key(&key.verifying_key());
        prop_assert_eq!(provider.to_hex().len(), 64);
        prop_assert_eq!(host_attested_identity("builtin").to_hex().len(), 64);

        let decl = make_declaration(provider, version, 1, "sensor.read");
        let digest = decl.digest();
        let signed = SignedManifest::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());

        let mut registry = DeclarationRegistry::new();
        let Ok(filed) = registry.file_signed(&signed, 1_700_000_100) else {
            prop_assert!(false, "signed manifest must file cleanly");
            return Ok(());
        };
        prop_assert_eq!(&filed, &digest);
        if let Some(entry) = registry.fetch_by_digest(&filed) {
            prop_assert_eq!(entry.state, LifecycleState::Filed);
        } else {
            prop_assert!(false, "filed manifest must be fetchable");
            return Ok(());
        }

        prop_assert!(registry.admit(&filed, "admin", 1_700_000_101).is_ok());
        prop_assert!(registry.mark_live(&filed).is_ok());

        // Re-filing the same or lower manifest_version is rejected as RollbackVersion.
        let rollback = SignedManifest::sign(
            make_declaration(provider, version, 1, "sensor.read"),
            &key,
        );
        prop_assert_eq!(
            registry.file_signed(&rollback, 1_700_000_102),
            Err(DeclarationRefusal::RollbackVersion)
        );
    }

    #[test]
    fn prop_used_caps_record_roundtrip_and_under_declaration_detection(
        use_time in any::<bool>(),
        use_chat in any::<bool>(),
        decl_time in any::<bool>(),
        decl_chat in any::<bool>(),
        subject_suffix in "[a-z0-9_-]{1,12}",
    ) {
        let mut used_set = BTreeSet::new();
        if use_time {
            used_set.insert("time.now".to_owned());
        }
        if use_chat {
            used_set.insert("chat.say".to_owned());
        }

        let Ok(used) = UsedCaps::new(
            used_set.clone(),
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        ) else {
            prop_assert!(false, "valid UsedCaps must construct");
            return Ok(());
        };
        prop_assert!(!used.certified());
        prop_assert!(!used.is_certified_pure());

        let subject = format!("world:{subject_suffix}");
        let encoded = used.to_record_string(&subject);
        let Ok((parsed_subject, parsed_used)) = UsedCaps::parse_record(&encoded) else {
            prop_assert!(false, "encoded UsedCaps record must parse back");
            return Ok(());
        };
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed_used, used.clone());

        let mut declared = BTreeSet::new();
        if decl_time {
            declared.insert("time.now".to_owned());
        }
        if decl_chat {
            declared.insert("chat.say".to_owned());
        }

        let pairing = used.pair_with_declared(&declared);
        prop_assert!(!pairing.unknown_use);
        let expected_under: BTreeSet<String> = used_set.difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        // Uncertified records never report over_declared (#25003).
        prop_assert!(pairing.over_declared.is_none());
    }
}
