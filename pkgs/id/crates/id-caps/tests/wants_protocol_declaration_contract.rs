//! Contract and property tests pinning `id_caps::declaration` against
//! `WANTS_PROTOCOL.md` (provider declaration model, canonical encoding,
//! Ed25519 signing/withdrawal, forward-only version/epoch rules, D6
//! lifecycle transitions, heartbeat/session liveness, and static catalog
//! projection).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, HeartbeatRefusal,
    KNOWN_EXTENSION_NAMESPACES, LifecycleState, ManifestExtension, Provenance, ProviderDeclaration,
    ProviderIdentity, SensitivityClass, SignedManifest, SignedWithdrawal, TtlClass,
    host_attested_identity, project_static,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide,
    RequiredScope,
};
use proptest::prelude::*;

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn base_capability(capability_id: &str, default_ceiling: DefaultCeiling) -> CapabilityEntry {
    CapabilityEntry {
        capability_id: capability_id.to_owned(),
        contract_version: ContractVersion { major: 1, minor: 0 },
        argument_schema: "record { input: string }".to_owned(),
        bounds: vec![
            DeclaredBound::ArgsBytes(1024),
            DeclaredBound::Items(16),
            DeclaredBound::IdentifierBytes(64),
            DeclaredBound::ResponseBytes(4096),
            DeclaredBound::HorizonMillis(5000),
            DeclaredBound::WorldLimit("max_items".to_owned()),
        ],
        required_scope: RequiredScope::Join,
        sensitivity_class: SensitivityClass::S1,
        effect_class: EffectClass::Observation,
        default_ceiling,
        store_and_forward: false,
        deprecated: false,
    }
}

fn sample_declaration(
    key: &SigningKey,
    name: &str,
    epoch: u64,
    manifest_version: u64,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        instance: "primary".to_owned(),
        name: name.to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-alpha".to_owned()),
        ttl_class: TtlClass::Heartbeat(60),
        issued_at: 1_700_000_000,
        expires_at: Some(1_700_003_600),
        capabilities: vec![base_capability("echo", DefaultCeiling::Excluded)],
        extensions: Vec::new(),
    }
}

#[test]
fn constants_and_refusal_codes_are_stable_and_distinct() {
    assert_eq!(CURRENT_FORMAT_VERSION, 1);
    assert_eq!(KNOWN_EXTENSION_NAMESPACES, &["id.display"]);

    let all_refusals = [
        (
            DeclarationRefusal::UnknownFormatVersion,
            "declaration.unknown_format_version",
        ),
        (
            DeclarationRefusal::BadSignature,
            "declaration.bad_signature",
        ),
        (
            DeclarationRefusal::NameCollision,
            "declaration.name_collision",
        ),
        (
            DeclarationRefusal::RollbackVersion,
            "declaration.rollback_version",
        ),
        (
            DeclarationRefusal::RollbackEpoch,
            "declaration.rollback_epoch",
        ),
        (
            DeclarationRefusal::UnknownRequiredExtension,
            "declaration.unknown_required_extension",
        ),
        (
            DeclarationRefusal::ProhibitedContent,
            "declaration.prohibited_content",
        ),
        (DeclarationRefusal::ExpiredManifest, "declaration.expired"),
        (
            DeclarationRefusal::UnknownManifest,
            "declaration.unknown_manifest",
        ),
        (
            DeclarationRefusal::WrongLifecycleState,
            "declaration.wrong_lifecycle_state",
        ),
        (
            DeclarationRefusal::FederationScopeNotConfigured,
            "declaration.federation_scope_not_configured",
        ),
    ];

    let mut seen_codes = BTreeSet::new();
    for (refusal, expected) in all_refusals {
        assert_eq!(refusal.code(), expected);
        assert_eq!(format!("{refusal}"), expected);
        assert!(seen_codes.insert(expected));
        let wrapped = HeartbeatRefusal::from(refusal);
        assert_eq!(format!("{wrapped}"), expected);
    }
    assert_eq!(seen_codes.len(), 11);

    assert_eq!(
        format!("{}", HeartbeatRefusal::NotTracked),
        "declaration.heartbeat_not_tracked"
    );
    assert_eq!(
        format!("{}", HeartbeatRefusal::ClockRegressed),
        "declaration.heartbeat_clock_regressed"
    );
    assert_eq!(
        format!("{}", HeartbeatRefusal::Expired),
        "declaration.heartbeat_expired"
    );
}

#[test]
fn host_attested_identity_and_static_catalog_projection_invariants() {
    let id_a = host_attested_identity("provider.a");
    let id_a_again = host_attested_identity("provider.a");
    let id_b = host_attested_identity("provider.b");
    assert_eq!(id_a, id_a_again);
    assert_ne!(id_a, id_b);
    assert_eq!(id_a.to_hex().len(), 64);

    let mut registry = DeclarationRegistry::new();
    let digests = registry.load_static_catalog(&PROVIDER_REGISTRY);
    assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());
    assert_eq!(
        registry.default_ceiling_names(),
        PROVIDER_REGISTRY.default_ceiling_names()
    );

    for (entry, digest) in PROVIDER_REGISTRY.entries().iter().zip(&digests) {
        let projected = project_static(entry);
        assert_eq!(projected.digest(), *digest);
        assert_eq!(projected.format_version, CURRENT_FORMAT_VERSION);
        assert_eq!(projected.ttl_class, TtlClass::Static);
        assert_eq!(projected.provider, host_attested_identity(entry.name));

        let Some(record) = registry.fetch_by_digest(digest) else {
            assert!(
                registry.fetch_by_digest(digest).is_some(),
                "projected static digest must be stored"
            );
            return;
        };
        assert_eq!(record.provenance, Provenance::HostAttested);
        assert_eq!(record.state, LifecycleState::Live);
        let Some(admission) = &record.admission else {
            assert!(record.admission.is_some());
            return;
        };
        assert_eq!(admission.admitted_by, "host-binary");
        assert_eq!(admission.ceiling, entry.default_ceiling);
    }
}

#[test]
fn filing_validation_rejects_bad_format_signature_shape_extensions_and_expiry() {
    let key = test_key(11);
    let other_key = test_key(12);
    let mut registry = DeclarationRegistry::new();

    // Unknown format version
    let mut bad_fmt = sample_declaration(&key, "acme.fmt", 1, 1);
    bad_fmt.format_version = CURRENT_FORMAT_VERSION + 1;
    let signed_bad_fmt = SignedManifest::sign(bad_fmt, &key);
    assert_eq!(
        registry.file_signed(&signed_bad_fmt, 1_700_000_010),
        Err(DeclarationRefusal::UnknownFormatVersion)
    );

    // Wrong signing key -> BadSignature
    let decl = sample_declaration(&key, "acme.sig", 1, 1);
    let bad_sig = SignedManifest::sign(decl, &other_key);
    assert_eq!(
        registry.file_signed(&bad_sig, 1_700_000_010),
        Err(DeclarationRefusal::BadSignature)
    );

    // Client side outside CLIENT_PROVIDER_NAMESPACE -> ProhibitedContent
    let mut bad_client_ns = sample_declaration(&key, "host.only", 1, 1);
    bad_client_ns.side = ProviderSide::Client;
    let signed_bad_client_ns = SignedManifest::sign(bad_client_ns, &key);
    assert_eq!(
        registry.file_signed(&signed_bad_client_ns, 1_700_000_010),
        Err(DeclarationRefusal::ProhibitedContent)
    );

    // Client side with DefaultCeiling::Included -> ProhibitedContent
    let mut bad_client_ceiling =
        sample_declaration(&key, &format!("{CLIENT_PROVIDER_NAMESPACE}cam"), 1, 1);
    bad_client_ceiling.side = ProviderSide::Client;
    bad_client_ceiling.capabilities = vec![base_capability("cam.read", DefaultCeiling::Included)];
    let signed_bad_client_ceiling = SignedManifest::sign(bad_client_ceiling, &key);
    assert_eq!(
        registry.file_signed(&signed_bad_client_ceiling, 1_700_000_010),
        Err(DeclarationRefusal::ProhibitedContent)
    );

    // Host side inside CLIENT_PROVIDER_NAMESPACE -> ProhibitedContent
    let bad_host_ns = sample_declaration(&key, &format!("{CLIENT_PROVIDER_NAMESPACE}spoof"), 1, 1);
    let signed_bad_host_ns = SignedManifest::sign(bad_host_ns, &key);
    assert_eq!(
        registry.file_signed(&signed_bad_host_ns, 1_700_000_010),
        Err(DeclarationRefusal::ProhibitedContent)
    );

    // Prohibited extension root -> ProhibitedContent
    let mut prohibited_ext = sample_declaration(&key, "acme.ext1", 1, 1);
    prohibited_ext.extensions.push(ManifestExtension {
        namespace: "credentials.oauth".to_owned(),
        required: false,
        value: "tok".to_owned(),
    });
    let signed_prohibited = SignedManifest::sign(prohibited_ext, &key);
    assert_eq!(
        registry.file_signed(&signed_prohibited, 1_700_000_010),
        Err(DeclarationRefusal::ProhibitedContent)
    );

    // Unknown required extension -> UnknownRequiredExtension
    let mut unknown_req = sample_declaration(&key, "acme.ext2", 1, 1);
    unknown_req.extensions.push(ManifestExtension {
        namespace: "acme.future".to_owned(),
        required: true,
        value: "1".to_owned(),
    });
    let signed_unknown_req = SignedManifest::sign(unknown_req, &key);
    assert_eq!(
        registry.file_signed(&signed_unknown_req, 1_700_000_010),
        Err(DeclarationRefusal::UnknownRequiredExtension)
    );

    // Already expired at filing time -> ExpiredManifest
    let expired = sample_declaration(&key, "acme.exp", 1, 1);
    let signed_expired = SignedManifest::sign(expired, &key);
    assert_eq!(
        registry.file_signed(&signed_expired, 1_700_003_600),
        Err(DeclarationRefusal::ExpiredManifest)
    );

    // Known required extension + unknown optional extension -> accepted
    let mut valid_ext = sample_declaration(&key, "acme.valid", 1, 1);
    valid_ext.extensions.push(ManifestExtension {
        namespace: "id.display".to_owned(),
        required: true,
        value: "1.0.0".to_owned(),
    });
    valid_ext.extensions.push(ManifestExtension {
        namespace: "acme.optional".to_owned(),
        required: false,
        value: "note".to_owned(),
    });
    let signed_valid = SignedManifest::sign(valid_ext, &key);
    assert!(registry.file_signed(&signed_valid, 1_700_000_010).is_ok());
}

#[test]
fn federation_scope_requires_local_opt_in_and_rejects_blank_intent() {
    let key = test_key(21);
    let mut registry = DeclarationRegistry::new();
    assert_eq!(
        registry.allow_federation_scope("   "),
        Err(DeclarationRefusal::ProhibitedContent)
    );

    let mut decl = sample_declaration(&key, "acme.fed", 1, 1);
    decl.scope = DeclarationScope::Federation("mesh.sync".to_owned());
    let signed = SignedManifest::sign(decl, &key);
    let Ok(digest) = registry.file_signed(&signed, 1_700_000_010) else {
        assert!(registry.file_signed(&signed, 1_700_000_010).is_ok());
        return;
    };

    assert_eq!(
        registry.admit(&digest, "admin", 1_700_000_020),
        Err(DeclarationRefusal::FederationScopeNotConfigured)
    );
    assert!(registry.allow_federation_scope("mesh.sync").is_ok());
    let Ok(admission) = registry.admit(&digest, "admin", 1_700_000_021) else {
        assert!(registry.admit(&digest, "admin", 1_700_000_021).is_ok());
        return;
    };
    assert_eq!(admission.ceiling, DefaultCeiling::Excluded);
}

#[test]
fn lifecycle_supersede_suspend_resume_withdraw_and_resolve_tuple() {
    let key = test_key(31);
    let other_key = test_key(32);
    let provider = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let mut registry = DeclarationRegistry::new();

    // Name collision check across distinct keys
    let v1_decl = sample_declaration(&key, "acme.life", 1, 1);
    let d1_res = registry.file_signed(&SignedManifest::sign(v1_decl, &key), 1_700_000_010);
    assert!(d1_res.is_ok(), "v1 filing must succeed");
    let Ok(d1) = d1_res else {
        return;
    };
    let collide_decl = sample_declaration(&other_key, "acme.life", 1, 1);
    assert_eq!(
        registry.file_signed(
            &SignedManifest::sign(collide_decl, &other_key),
            1_700_000_011
        ),
        Err(DeclarationRefusal::NameCollision)
    );

    // Merely filed: not in discovery view and not resolvable for grants
    assert!(registry.declaration_view().is_empty());
    assert_eq!(registry.resolve_tuple(&provider, "echo", 1), None);
    assert_eq!(
        registry.mark_live(&d1),
        Err(DeclarationRefusal::WrongLifecycleState)
    );

    // Admit -> resolvable, still not in discovery view
    assert!(registry.admit(&d1, "admin", 1_700_000_020).is_ok());
    assert_eq!(
        registry.resolve_tuple(&provider, "echo", 1),
        Some(d1.clone())
    );
    assert!(registry.declaration_view().is_empty());

    // Live -> appears in discovery view; suspend/resume toggles view without losing binding
    assert!(registry.mark_live(&d1).is_ok());
    assert_eq!(registry.declaration_view().len(), 1);
    assert!(registry.suspend(&d1).is_ok());
    assert!(registry.declaration_view().is_empty());
    assert_eq!(
        registry.resolve_tuple(&provider, "echo", 1),
        Some(d1.clone())
    );
    assert!(registry.resume(&d1).is_ok());
    assert_eq!(registry.declaration_view().len(), 1);

    // Filing + activating v2 supersedes v1 while keeping v1 fetchable & resolvable
    let v2_decl = sample_declaration(&key, "acme.life", 1, 2);
    let d2_res = registry.file_signed(&SignedManifest::sign(v2_decl, &key), 1_700_000_030);
    assert!(d2_res.is_ok(), "v2 filing must succeed");
    let Ok(d2) = d2_res else {
        return;
    };
    assert!(registry.admit(&d2, "admin", 1_700_000_031).is_ok());
    assert!(registry.mark_live(&d2).is_ok());
    assert_eq!(
        registry.fetch_by_digest(&d1).map(|r| r.state),
        Some(LifecycleState::Superseded)
    );
    assert_eq!(registry.resolve_tuple(&provider, "echo", 1), Some(d1));
    assert_eq!(registry.declaration_view().len(), 1);

    // Signed withdrawal: wrong key rejected, right key tombstones, replay refused
    let forged = SignedWithdrawal::sign(provider, "primary".to_owned(), 1, 2, &other_key);
    assert_eq!(
        registry.withdraw(&forged),
        Err(DeclarationRefusal::BadSignature)
    );
    let valid_withdrawal = SignedWithdrawal::sign(provider, "primary".to_owned(), 1, 2, &key);
    assert!(registry.withdraw(&valid_withdrawal).is_ok());
    assert_eq!(
        registry.fetch_by_digest(&d2).map(|r| r.state),
        Some(LifecycleState::Tombstoned)
    );
    assert_eq!(
        registry.withdraw(&valid_withdrawal),
        Err(DeclarationRefusal::UnknownManifest)
    );
}

#[test]
fn heartbeat_and_session_liveness_and_tick_sweep_tombstones() {
    let key = test_key(41);
    let mut registry = DeclarationRegistry::new();

    // Heartbeat activation, clock regression, renewal, and expiry
    let hb_decl = sample_declaration(&key, "acme.hb", 1, 1);
    let hb_res = registry.file_signed(&SignedManifest::sign(hb_decl, &key), 1_700_000_010);
    assert!(hb_res.is_ok(), "heartbeat filing must succeed");
    let Ok(hb_digest) = hb_res else {
        return;
    };
    assert!(registry.admit(&hb_digest, "admin", 1_700_000_100).is_ok());
    assert_eq!(
        registry.mark_live_with_heartbeat_at(&hb_digest, 1_700_000_099),
        Err(HeartbeatRefusal::ClockRegressed)
    );
    assert!(
        registry
            .mark_live_with_heartbeat_at(&hb_digest, 1_700_000_100)
            .is_ok()
    );
    assert_eq!(
        registry.refresh_verified_heartbeat(&hb_digest, 1_700_000_099),
        Err(HeartbeatRefusal::ClockRegressed)
    );
    assert!(
        registry
            .refresh_verified_heartbeat(&hb_digest, 1_700_000_159)
            .is_ok()
    );
    assert_eq!(
        registry.refresh_verified_heartbeat(&hb_digest, 1_700_000_219),
        Err(HeartbeatRefusal::Expired)
    );

    registry.tick(1_700_000_219);
    assert_eq!(
        registry.fetch_by_digest(&hb_digest).map(|r| r.state),
        Some(LifecycleState::Stale)
    );
    registry.sweep_tombstones();
    assert_eq!(
        registry.fetch_by_digest(&hb_digest).map(|r| r.state),
        Some(LifecycleState::Tombstoned)
    );

    // Session-bound activation and idempotent session close
    let mut sess_decl = sample_declaration(&key, "acme.sess", 2, 1);
    sess_decl.ttl_class = TtlClass::Session;
    let sess_res = registry.file_signed(&SignedManifest::sign(sess_decl, &key), 1_700_000_010);
    assert!(sess_res.is_ok(), "session filing must succeed");
    let Ok(sess_digest) = sess_res else {
        return;
    };
    assert!(registry.admit(&sess_digest, "admin", 1_700_000_020).is_ok());
    assert_eq!(
        registry.mark_live_for_session(&sess_digest, "   "),
        Err(DeclarationRefusal::ProhibitedContent)
    );
    assert!(
        registry
            .mark_live_for_session(&sess_digest, "sess-1")
            .is_ok()
    );
    assert_eq!(registry.end_session("sess-1"), 1);
    assert_eq!(registry.end_session("sess-1"), 0);
    assert_eq!(
        registry.fetch_by_digest(&sess_digest).map(|r| r.state),
        Some(LifecycleState::Stale)
    );
}

proptest! {
    #[test]
    fn prop_canonical_bytes_and_digest_are_deterministic_and_sensitive(
        seed in any::<u8>(),
        e1 in 1u64..1000,
        v1 in 1u64..1000,
        delta in 1u64..100,
    ) {
        let key = test_key(seed);
        let d1 = sample_declaration(&key, "acme.prop", e1, v1);
        let d1_copy = sample_declaration(&key, "acme.prop", e1, v1);
        let d2 = sample_declaration(&key, "acme.prop", e1, v1.saturating_add(delta));

        prop_assert_eq!(d1.canonical_bytes(), d1_copy.canonical_bytes());
        prop_assert_eq!(d1.digest(), d1_copy.digest());
        prop_assert_eq!(d1.digest().len(), 64);
        prop_assert_ne!(d1.canonical_bytes(), d2.canonical_bytes());
        prop_assert_ne!(d1.digest(), d2.digest());
    }

    #[test]
    fn prop_contract_version_compatibility_is_major_equivalence(
        a_maj in 0u32..50,
        a_min in 0u32..50,
        b_maj in 0u32..50,
        b_min in 0u32..50,
    ) {
        let a = ContractVersion { major: a_maj, minor: a_min };
        let b = ContractVersion { major: b_maj, minor: b_min };
        prop_assert!(a.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), b.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), a_maj == b_maj);
    }

    #[test]
    fn prop_signed_manifest_roundtrip_and_single_bit_tamper_fails(
        seed in any::<u8>(),
        byte_idx in 0usize..64,
        bit_mask in 1u8..=255,
    ) {
        let key = test_key(seed);
        let decl = sample_declaration(&key, "acme.sigprop", 1, 1);
        let signed = SignedManifest::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());

        let mut tampered = signed;
        tampered.signature[byte_idx] ^= bit_mask;
        prop_assert_eq!(tampered.verify_signature(), Err(DeclarationRefusal::BadSignature));
    }

    #[test]
    fn prop_forward_only_epoch_and_version_monotonicity(
        seed in any::<u8>(),
        e1 in 1u64..100,
        v1 in 1u64..100,
        e2 in 1u64..100,
        v2 in 1u64..100,
    ) {
        let key = test_key(seed);
        let mut registry = DeclarationRegistry::new();
        let first = SignedManifest::sign(sample_declaration(&key, "acme.mono", e1, v1), &key);
        prop_assert!(registry.file_signed(&first, 1_700_000_010).is_ok());

        let second = SignedManifest::sign(sample_declaration(&key, "acme.mono", e2, v2), &key);
        let res = registry.file_signed(&second, 1_700_000_011);
        if e2 < e1 {
            prop_assert_eq!(res, Err(DeclarationRefusal::RollbackEpoch));
        } else if e2 == e1 && v2 <= v1 {
            prop_assert_eq!(res, Err(DeclarationRefusal::RollbackVersion));
        } else {
            prop_assert!(res.is_ok());
        }
    }
}
