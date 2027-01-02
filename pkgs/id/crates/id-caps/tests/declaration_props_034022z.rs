//! Property-based tests for `id_caps::declaration` (#5898, #5899, #5900,
//! #5903, #5904, #5905, #8362).

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, HeartbeatRefusal,
    KNOWN_EXTENSION_NAMESPACES, LifecycleState, ManifestExtension, ProviderDeclaration,
    ProviderIdentity, SensitivityClass, SignedManifest, SignedWithdrawal, TtlClass,
    host_attested_identity,
};
use id_caps::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

fn make_capability(cap_id: String, major: u32, minor: u32) -> CapabilityEntry {
    CapabilityEntry {
        capability_id: cap_id,
        contract_version: ContractVersion { major, minor },
        argument_schema: String::from("{}"),
        bounds: vec![DeclaredBound::ArgsBytes(1024), DeclaredBound::Items(16)],
        required_scope: RequiredScope::Join,
        sensitivity_class: SensitivityClass::S1,
        effect_class: EffectClass::Observation,
        default_ceiling: DefaultCeiling::Excluded,
        store_and_forward: false,
        deprecated: false,
    }
}

fn make_host_declaration(
    key: &SigningKey,
    name: String,
    instance: String,
    epoch: u64,
    manifest_version: u64,
    ttl_class: TtlClass,
    issued_at: u64,
    expires_at: Option<u64>,
) -> ProviderDeclaration {
    let provider = ProviderIdentity::from_verifying_key(&key.verifying_key());
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance,
        name,
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World(String::from("world-alpha")),
        ttl_class,
        issued_at,
        expires_at,
        capabilities: vec![make_capability(String::from("cap.read"), 1, 0)],
        extensions: vec![],
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

proptest! {
    #[test]
    fn prop_contract_version_compatibility_is_equivalence_relation(
        a_maj in any::<u32>(),
        a_min in any::<u32>(),
        b_maj in any::<u32>(),
        b_min in any::<u32>(),
        c_maj in any::<u32>(),
        c_min in any::<u32>(),
    ) {
        let a = ContractVersion { major: a_maj, minor: a_min };
        let b = ContractVersion { major: b_maj, minor: b_min };
        let c = ContractVersion { major: c_maj, minor: c_min };

        prop_assert!(a.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), b.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), a.major == b.major);
        if a.compatible_with(&b) && b.compatible_with(&c) {
            prop_assert!(a.compatible_with(&c));
        }
    }

    #[test]
    fn prop_canonical_bytes_and_digest_deterministic_and_mutation_sensitive(
        seed in any::<[u8; 32]>(),
        name in ident_strategy(),
        instance in ident_strategy(),
        epoch in 0u64..10_000,
        version in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let decl = make_host_declaration(
            &key,
            format!("host.{name}"),
            instance,
            epoch,
            version,
            TtlClass::Static,
            100,
            Some(1000),
        );

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(digest_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let mut mutated = decl;
        mutated.manifest_version = version.saturating_add(1);
        prop_assert_ne!(mutated.canonical_bytes(), bytes_a);
        prop_assert_ne!(mutated.digest(), digest_a);
    }

    #[test]
    fn prop_signed_manifest_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        name in ident_strategy(),
        instance in ident_strategy(),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let decl = make_host_declaration(
            &key,
            format!("host.{name}"),
            instance,
            1,
            1,
            TtlClass::Static,
            10,
            Some(500),
        );
        let signed = SignedManifest::sign(decl, &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        let mut bad_sig = signed.clone();
        if let Some(slot) = bad_sig.signature.get_mut(flip_idx) {
            *slot ^= flip_mask;
        }
        prop_assert_eq!(bad_sig.verify_signature(), Err(DeclarationRefusal::BadSignature));

        let mut tampered_decl = signed;
        tampered_decl.declaration.epoch = tampered_decl.declaration.epoch.saturating_add(1);
        prop_assert_eq!(tampered_decl.verify_signature(), Err(DeclarationRefusal::BadSignature));
    }

    #[test]
    fn prop_file_signed_rejects_bad_format_version_and_expired_manifest(
        seed in any::<[u8; 32]>(),
        name in ident_strategy(),
        bad_version in any::<u32>().prop_filter("must differ from current", |v| *v != CURRENT_FORMAT_VERSION),
        issued_at in 0u64..10_000,
        lifetime in 1u64..10_000,
        extra_elapsed in 0u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut reg = DeclarationRegistry::new();

        let mut wrong_fmt = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-1"),
            1,
            1,
            TtlClass::Static,
            issued_at,
            Some(issued_at.saturating_add(lifetime)),
        );
        wrong_fmt.format_version = bad_version;
        let signed_wrong = SignedManifest::sign(wrong_fmt, &key);
        prop_assert_eq!(
            reg.file_signed(&signed_wrong, issued_at),
            Err(DeclarationRefusal::UnknownFormatVersion)
        );

        let expires_at = issued_at.saturating_add(lifetime);
        let expired_decl = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-1"),
            1,
            1,
            TtlClass::Static,
            issued_at,
            Some(expires_at),
        );
        let signed_expired = SignedManifest::sign(expired_decl, &key);
        let now_expired = expires_at.saturating_add(extra_elapsed);
        prop_assert_eq!(
            reg.file_signed(&signed_expired, now_expired),
            Err(DeclarationRefusal::ExpiredManifest)
        );
    }

    #[test]
    fn prop_file_signed_enforces_forward_only_epoch_and_version(
        seed in any::<[u8; 32]>(),
        name in ident_strategy(),
        base_epoch in 1u64..1_000,
        base_version in 1u64..1_000,
        version_step in 1u64..100,
        epoch_step in 1u64..100,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut reg = DeclarationRegistry::new();

        let d1 = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-a"),
            base_epoch,
            base_version,
            TtlClass::Static,
            10,
            None,
        );
        let s1 = SignedManifest::sign(d1, &key);
        prop_assert!(reg.file_signed(&s1, 10).is_ok());

        let rollback_ver = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-a"),
            base_epoch,
            base_version,
            TtlClass::Static,
            11,
            None,
        );
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(rollback_ver, &key), 11),
            Err(DeclarationRefusal::RollbackVersion)
        );

        let rollback_epoch = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-a"),
            base_epoch - 1,
            base_version.saturating_add(version_step),
            TtlClass::Static,
            12,
            None,
        );
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(rollback_epoch, &key), 12),
            Err(DeclarationRefusal::RollbackEpoch)
        );

        let next_ver = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-a"),
            base_epoch,
            base_version.saturating_add(version_step),
            TtlClass::Static,
            13,
            None,
        );
        prop_assert!(reg.file_signed(&SignedManifest::sign(next_ver, &key), 13).is_ok());

        let next_epoch = make_host_declaration(
            &key,
            format!("host.{name}"),
            String::from("inst-a"),
            base_epoch.saturating_add(epoch_step),
            1,
            TtlClass::Static,
            14,
            None,
        );
        prop_assert!(reg.file_signed(&SignedManifest::sign(next_epoch, &key), 14).is_ok());
    }

    #[test]
    fn prop_file_signed_rejects_name_collision_and_extension_violations(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in ident_strategy(),
        ext_suffix in ident_strategy(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut reg = DeclarationRegistry::new();

        let shared_name = format!("host.{name}");
        let d_a = make_host_declaration(
            &key_a,
            shared_name.clone(),
            String::from("inst-1"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        prop_assert!(reg.file_signed(&SignedManifest::sign(d_a, &key_a), 10).is_ok());

        let d_b = make_host_declaration(
            &key_b,
            shared_name,
            String::from("inst-1"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(d_b, &key_b), 10),
            Err(DeclarationRefusal::NameCollision)
        );

        let mut prohibited = make_host_declaration(
            &key_b,
            format!("host.prohibited.{name}"),
            String::from("inst-2"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        prohibited.extensions.push(ManifestExtension {
            namespace: format!("secret.{ext_suffix}"),
            required: false,
            value: String::from("x"),
        });
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(prohibited, &key_b), 10),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        let unknown_ns = format!("vendor.{ext_suffix}");
        prop_assume!(!KNOWN_EXTENSION_NAMESPACES.contains(&unknown_ns.as_str()));
        let mut unknown_req = make_host_declaration(
            &key_b,
            format!("host.reqext.{name}"),
            String::from("inst-3"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        unknown_req.extensions.push(ManifestExtension {
            namespace: unknown_ns.clone(),
            required: true,
            value: String::from("1"),
        });
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(unknown_req, &key_b), 10),
            Err(DeclarationRefusal::UnknownRequiredExtension)
        );

        let mut unknown_opt = make_host_declaration(
            &key_b,
            format!("host.optext.{name}"),
            String::from("inst-4"),
            1,
            1,
            TtlClass::Static,
            10,
            None,
        );
        unknown_opt.extensions.push(ManifestExtension {
            namespace: unknown_ns,
            required: false,
            value: String::from("1"),
        });
        prop_assert!(reg.file_signed(&SignedManifest::sign(unknown_opt, &key_b), 10).is_ok());
    }

    #[test]
    fn prop_heartbeat_and_session_lifecycle_invariants(
        seed in any::<[u8; 32]>(),
        name in ident_strategy(),
        session_id in ident_strategy(),
        interval in 2u64..1_000,
        admit_at in 10u64..1_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut reg = DeclarationRegistry::new();

        let hb_decl = make_host_declaration(
            &key,
            format!("host.hb.{name}"),
            String::from("inst-hb"),
            1,
            1,
            TtlClass::Heartbeat(interval),
            admit_at,
            None,
        );
        let Ok(hb_digest) = reg.file_signed(&SignedManifest::sign(hb_decl, &key), admit_at) else {
            return Err(TestCaseError::fail("expected heartbeat manifest to file"));
        };
        let Ok(admission) = reg.admit(&hb_digest, "admin", admit_at) else {
            return Err(TestCaseError::fail("expected heartbeat manifest to admit"));
        };
        prop_assert_eq!(admission.ceiling, DefaultCeiling::Excluded);

        prop_assert_eq!(
            reg.mark_live_with_heartbeat_at(&hb_digest, admit_at - 1),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        prop_assert_eq!(reg.mark_live_with_heartbeat_at(&hb_digest, admit_at), Ok(()));
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&hb_digest, admit_at - 1),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&hb_digest, admit_at + interval - 1),
            Ok(())
        );
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&hb_digest, admit_at + interval - 1 + interval),
            Err(HeartbeatRefusal::Expired)
        );

        let sess_decl = make_host_declaration(
            &key,
            format!("host.sess.{name}"),
            String::from("inst-sess"),
            1,
            1,
            TtlClass::Session,
            admit_at,
            None,
        );
        let Ok(sess_digest) = reg.file_signed(&SignedManifest::sign(sess_decl, &key), admit_at) else {
            return Err(TestCaseError::fail("expected session manifest to file"));
        };
        prop_assert!(reg.admit(&sess_digest, "admin", admit_at).is_ok());
        prop_assert_eq!(reg.mark_live_for_session(&sess_digest, &session_id), Ok(()));
        prop_assert_eq!(reg.end_session(&session_id), 1);
        if let Some(rec) = reg.fetch_by_digest(&sess_digest) {
            prop_assert_eq!(rec.state, LifecycleState::Stale);
        } else {
            return Err(TestCaseError::fail("expected session record to remain fetchable"));
        }

        let withdrawal = SignedWithdrawal::sign(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            String::from("inst-hb"),
            1,
            1,
            &key,
        );
        prop_assert_eq!(reg.withdraw(&withdrawal), Ok(()));
        if let Some(rec) = reg.fetch_by_digest(&hb_digest) {
            prop_assert_eq!(rec.state, LifecycleState::Tombstoned);
        } else {
            return Err(TestCaseError::fail("expected withdrawn record to exist before sweep"));
        }
    }

    #[test]
    fn prop_host_attested_identity_deterministic_and_distinct(
        a in ident_strategy(),
        b in ident_strategy(),
    ) {
        prop_assert_eq!(host_attested_identity(&a), host_attested_identity(&a));
        if a != b {
            prop_assert_ne!(host_attested_identity(&a), host_attested_identity(&b));
        }
    }
}

#[test]
fn static_catalog_projection_matches_default_ceiling_names() {
    let mut reg = DeclarationRegistry::new();
    let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
    assert!(!digests.is_empty());
    assert_eq!(
        reg.default_ceiling_names(),
        PROVIDER_REGISTRY.default_ceiling_names()
    );
}
