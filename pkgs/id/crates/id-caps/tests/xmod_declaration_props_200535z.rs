#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_caps::declaration`].
//!
//! Covers canonical encoding determinism and signature binding (D2/D3/I2),
//! F13.7 side-contract and prohibited-extension validation, forward-only
//! version/epoch monotonicity and supersession (D4/I3/I4/I8/I10), heartbeat
//! and session liveness bookkeeping (D5/D6), local federation-scope gating
//! and signed withdrawal authenticity, and `ContractVersion` / static-catalog
//! projection invariants (D1).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, DeclaredBound, EffectClass, HeartbeatRefusal,
    KNOWN_EXTENSION_NAMESPACES, LifecycleState, ManifestExtension, Provenance, ProviderDeclaration,
    ProviderIdentity, SensitivityClass, SignedManifest, SignedWithdrawal, TtlClass,
    host_attested_identity,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide,
    RequiredScope,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn base_capability(cap_id: &str, ceiling: DefaultCeiling) -> CapabilityEntry {
    CapabilityEntry {
        capability_id: cap_id.to_owned(),
        contract_version: ContractVersion { major: 1, minor: 0 },
        argument_schema: "record { payload: string }".to_owned(),
        bounds: vec![DeclaredBound::ArgsBytes(1024)],
        required_scope: RequiredScope::Join,
        sensitivity_class: SensitivityClass::S1,
        effect_class: EffectClass::Observation,
        default_ceiling: ceiling,
        store_and_forward: false,
        deprecated: false,
    }
}

fn base_host_declaration(
    key: &SigningKey,
    instance: &str,
    name: &str,
    epoch: u64,
    manifest_version: u64,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        instance: instance.to_owned(),
        name: name.to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-alpha".to_owned()),
        ttl_class: TtlClass::Heartbeat(120),
        issued_at: 1_000,
        expires_at: Some(10_000),
        capabilities: vec![base_capability("cap.primary", DefaultCeiling::Excluded)],
        extensions: Vec::new(),
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #[test]
    fn canonical_encoding_and_digest_sensitivity_and_signature_binding(
        seed_a in 1u8..=120,
        seed_b in 121u8..=250,
        instance in ident_strategy(),
        name_stem in ident_strategy(),
        cap_id in ident_strategy(),
        manifest_version in 1u64..10_000,
        epoch in 1u64..1_000,
        hb_secs in 1u64..3_600,
        issued_at in 1u64..100_000,
        ttl_delta in 1u64..100_000,
        tamper_idx in 0usize..64,
    ) {
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);
        let provider_name = format!("host.{name_stem}");

        let mut decl = base_host_declaration(&key_a, &instance, &provider_name, epoch, manifest_version);
        decl.ttl_class = TtlClass::Heartbeat(hb_secs);
        decl.issued_at = issued_at;
        decl.expires_at = Some(issued_at.saturating_add(ttl_delta));
        decl.capabilities[0].capability_id = cap_id;

        // Canonical bytes and digest are deterministic and 64-char lowercase hex.
        let bytes_1 = decl.canonical_bytes();
        let bytes_2 = decl.canonical_bytes();
        prop_assert_eq!(&bytes_1, &bytes_2);
        let digest_1 = decl.digest();
        let digest_2 = decl.digest();
        prop_assert_eq!(&digest_1, &digest_2);
        prop_assert_eq!(digest_1.len(), 64);
        prop_assert!(digest_1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        // Mutating fields changes canonical bytes and digest.
        let mut mutated_ver = decl.clone();
        mutated_ver.manifest_version = manifest_version.wrapping_add(1);
        prop_assert_ne!(mutated_ver.canonical_bytes(), bytes_1);
        prop_assert_ne!(&mutated_ver.digest(), &digest_1);

        let mut mutated_scope = decl.clone();
        mutated_scope.scope = DeclarationScope::Server("srv-1".to_owned());
        prop_assert_ne!(&mutated_scope.digest(), &digest_1);

        let mut mutated_flag = decl.clone();
        mutated_flag.capabilities[0].deprecated = true;
        prop_assert_ne!(&mutated_flag.digest(), &digest_1);

        // Valid signature verifies; wrong key, flipped signature bit, and post-sign mutation fail.
        let signed = SignedManifest::sign(decl.clone(), &key_a);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        let wrong_key_signed = SignedManifest::sign(decl, &key_b);
        prop_assert_eq!(
            wrong_key_signed.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );

        let mut flipped_sig = signed.clone();
        flipped_sig.signature[tamper_idx] ^= 0x01;
        prop_assert_eq!(
            flipped_sig.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );

        let mut post_sign_tampered = signed;
        post_sign_tampered.declaration.capabilities[0].store_and_forward = true;
        prop_assert_eq!(
            post_sign_tampered.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );
    }

    #[test]
    fn side_contract_and_extension_prohibition_invariants(
        seed in 1u8..=250,
        stem in ident_strategy(),
        prohibited_idx in 0usize..9,
        bad_format in 2u32..100,
        issued_at in 100u64..10_000,
        now_offset in 1u64..500,
    ) {
        let key = signing_key_from_seed(seed);
        let prohibited_roots = [
            "credential",
            "credentials",
            "secret",
            "secrets",
            "grant",
            "grants",
            "code",
            "endpoint",
            "endpoints",
        ];
        let prohibited_root = prohibited_roots[prohibited_idx];

        // 1. Client provider without client namespace is refused.
        let mut reg = DeclarationRegistry::new();
        let mut bad_client_ns = base_host_declaration(&key, "inst", &format!("host.{stem}"), 1, 1);
        bad_client_ns.side = ProviderSide::Client;
        let signed = SignedManifest::sign(bad_client_ns, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // 2. Client provider with Included ceiling is refused.
        let mut bad_client_ceil = base_host_declaration(
            &key,
            "inst",
            &format!("{CLIENT_PROVIDER_NAMESPACE}{stem}"),
            1,
            1,
        );
        bad_client_ceil.side = ProviderSide::Client;
        bad_client_ceil.capabilities[0].default_ceiling = DefaultCeiling::Included;
        let signed = SignedManifest::sign(bad_client_ceil, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // 3. Host provider in client namespace is refused.
        let bad_host_ns = base_host_declaration(
            &key,
            "inst",
            &format!("{CLIENT_PROVIDER_NAMESPACE}{stem}"),
            1,
            1,
        );
        let signed = SignedManifest::sign(bad_host_ns, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // 4. Prohibited extension root (even optional) is refused.
        let mut prohibited_ext = base_host_declaration(&key, "inst", &format!("host.{stem}"), 1, 1);
        prohibited_ext.extensions.push(ManifestExtension {
            namespace: format!("{prohibited_root}.payload"),
            required: false,
            value: "opaque".to_owned(),
        });
        let signed = SignedManifest::sign(prohibited_ext, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // 5. Unknown required extension is refused with UnknownRequiredExtension.
        let mut unknown_req_ext = base_host_declaration(&key, "inst", &format!("host.{stem}"), 1, 1);
        unknown_req_ext.extensions.push(ManifestExtension {
            namespace: format!("vendor.{stem}"),
            required: true,
            value: "v1".to_owned(),
        });
        let signed = SignedManifest::sign(unknown_req_ext, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::UnknownRequiredExtension)
        );

        // 6. Unknown format version is refused with UnknownFormatVersion.
        let mut wrong_fmt = base_host_declaration(&key, "inst", &format!("host.{stem}"), 1, 1);
        wrong_fmt.format_version = bad_format;
        let signed = SignedManifest::sign(wrong_fmt, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, 2_000),
            Err(DeclarationRefusal::UnknownFormatVersion)
        );

        // 7. Already-expired manifest (issued_at < expires_at <= now) is refused with ExpiredManifest.
        let mut expired = base_host_declaration(&key, "inst", &format!("host.{stem}"), 1, 1);
        expired.issued_at = issued_at;
        expired.expires_at = Some(issued_at + 10);
        let signed = SignedManifest::sign(expired, &key);
        prop_assert_eq!(
            reg.file_signed(&signed, issued_at + 10 + now_offset),
            Err(DeclarationRefusal::ExpiredManifest)
        );

        // 8. Valid client declaration with known required extension and unknown optional extension files cleanly.
        let mut valid_client = base_host_declaration(
            &key,
            "inst",
            &format!("{CLIENT_PROVIDER_NAMESPACE}{stem}"),
            1,
            1,
        );
        valid_client.side = ProviderSide::Client;
        valid_client.extensions.push(ManifestExtension {
            namespace: KNOWN_EXTENSION_NAMESPACES[0].to_owned(),
            required: true,
            value: "1.0.0".to_owned(),
        });
        valid_client.extensions.push(ManifestExtension {
            namespace: format!("vendor.{stem}"),
            required: false,
            value: "extra".to_owned(),
        });
        let signed = SignedManifest::sign(valid_client, &key);
        let digest = reg.file_signed(&signed, 2_000);
        prop_assert!(digest.is_ok());
    }

    #[test]
    fn monotonic_version_epoch_name_collision_and_supersession_invariants(
        seed_a in 1u8..=120,
        seed_b in 121u8..=250,
        stem in ident_strategy(),
        v1 in 2u64..100,
        v_step in 1u64..50,
        epoch1 in 2u64..100,
        epoch_step in 1u64..50,
    ) {
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);
        let name = format!("svc.{stem}");
        let v2 = v1 + v_step;
        let epoch2 = epoch1 + epoch_step;

        let mut reg = DeclarationRegistry::new();

        // File, admit, and mark v1 live.
        let d1 = base_host_declaration(&key_a, "main", &name, epoch1, v1);
        let id_a = d1.provider;
        let s1 = SignedManifest::sign(d1, &key_a);
        let dig1 = reg.file_signed(&s1, 2_000).unwrap();

        // Filed is neither discoverable nor grant-bindable.
        prop_assert!(reg.declaration_view().is_empty());
        prop_assert!(reg.resolve_tuple(&id_a, "cap.primary", v1).is_none());

        let adm1 = reg.admit(&dig1, "op", 2_010).unwrap();
        prop_assert_eq!(adm1.ceiling, DefaultCeiling::Excluded);
        reg.mark_live(&dig1).unwrap();
        prop_assert_eq!(reg.declaration_view().len(), 1);
        prop_assert_eq!(reg.resolve_tuple(&id_a, "cap.primary", v1), Some(dig1.clone()));

        // Same or lower version in same epoch is RollbackVersion.
        let s_same = SignedManifest::sign(
            base_host_declaration(&key_a, "main", &name, epoch1, v1),
            &key_a,
        );
        prop_assert_eq!(reg.file_signed(&s_same, 2_020), Err(DeclarationRefusal::RollbackVersion));

        let s_lower = SignedManifest::sign(
            base_host_declaration(&key_a, "main", &name, epoch1, v1 - 1),
            &key_a,
        );
        prop_assert_eq!(reg.file_signed(&s_lower, 2_020), Err(DeclarationRefusal::RollbackVersion));

        // Lower epoch is RollbackEpoch.
        let s_old_epoch = SignedManifest::sign(
            base_host_declaration(&key_a, "main", &name, epoch1 - 1, v2),
            &key_a,
        );
        prop_assert_eq!(reg.file_signed(&s_old_epoch, 2_020), Err(DeclarationRefusal::RollbackEpoch));

        // Different key claiming the same name is NameCollision.
        let s_other = SignedManifest::sign(
            base_host_declaration(&key_b, "main", &name, epoch2, v2),
            &key_b,
        );
        prop_assert_eq!(reg.file_signed(&s_other, 2_020), Err(DeclarationRefusal::NameCollision));

        // Higher version in same epoch supersedes v1 upon mark_live while preserving audit & tuple resolution.
        let s2 = SignedManifest::sign(
            base_host_declaration(&key_a, "main", &name, epoch1, v2),
            &key_a,
        );
        let dig2 = reg.file_signed(&s2, 2_030).unwrap();
        reg.admit(&dig2, "op", 2_035).unwrap();
        reg.mark_live(&dig2).unwrap();

        prop_assert_eq!(reg.fetch_by_digest(&dig1).unwrap().state, LifecycleState::Superseded);
        prop_assert_eq!(reg.fetch_by_digest(&dig2).unwrap().state, LifecycleState::Live);
        let view = reg.declaration_view();
        prop_assert_eq!(view.len(), 1);
        prop_assert_eq!(&view[0].digest, &dig2);
        prop_assert_eq!(reg.resolve_tuple(&id_a, "cap.primary", v1), Some(dig1));
        prop_assert_eq!(reg.resolve_tuple(&id_a, "cap.primary", v2), Some(dig2));

        // Advancing to a higher epoch allows filing a fresh version.
        let s_e2 = SignedManifest::sign(
            base_host_declaration(&key_a, "main", &name, epoch2, 1),
            &key_a,
        );
        prop_assert!(reg.file_signed(&s_e2, 2_040).is_ok());
    }

    #[test]
    fn heartbeat_and_session_liveness_and_clock_monotonicity_invariants(
        seed in 1u8..=250,
        stem in ident_strategy(),
        interval in 10u64..500,
        half_step in 1u64..9,
        session_id in ident_strategy(),
    ) {
        let key = signing_key_from_seed(seed);
        let mut reg = DeclarationRegistry::new();

        // Heartbeat lifecycle: clock regression, renewal before deadline, expiry at deadline, tick + sweep.
        let mut hb_decl = base_host_declaration(&key, "hb", &format!("hb.{stem}"), 1, 1);
        hb_decl.ttl_class = TtlClass::Heartbeat(interval);
        hb_decl.issued_at = 1_000;
        hb_decl.expires_at = Some(100_000);
        let hb_signed = SignedManifest::sign(hb_decl, &key);
        let hb_dig = reg.file_signed(&hb_signed, 2_000).unwrap();
        reg.admit(&hb_dig, "op", 2_050).unwrap();

        prop_assert_eq!(
            reg.mark_live_with_heartbeat_at(&hb_dig, 2_049),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        prop_assert_eq!(reg.mark_live_with_heartbeat_at(&hb_dig, 2_050), Ok(()));

        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&hb_dig, 2_049),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        let refresh_at = 2_050 + half_step;
        prop_assert_eq!(reg.refresh_verified_heartbeat(&hb_dig, refresh_at), Ok(()));
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&hb_dig, refresh_at + interval),
            Err(HeartbeatRefusal::Expired)
        );

        reg.tick(refresh_at + interval);
        prop_assert_eq!(reg.fetch_by_digest(&hb_dig).unwrap().state, LifecycleState::Stale);
        reg.sweep_tombstones();
        prop_assert_eq!(
            reg.fetch_by_digest(&hb_dig).unwrap().state,
            LifecycleState::Tombstoned
        );

        // Session lifecycle: bind, suspend/resume, end_session count & idempotency, closed session refusal.
        let mut sess_decl = base_host_declaration(&key, "sess", &format!("sess.{stem}"), 1, 1);
        sess_decl.ttl_class = TtlClass::Session;
        let sess_signed = SignedManifest::sign(sess_decl, &key);
        let sess_dig = reg.file_signed(&sess_signed, 2_000).unwrap();
        reg.admit(&sess_dig, "op", 2_050).unwrap();

        prop_assert_eq!(
            reg.mark_live_with_heartbeat_at(&sess_dig, 2_050),
            Err(HeartbeatRefusal::NotTracked)
        );
        prop_assert_eq!(
            reg.mark_live_for_session(&sess_dig, "   "),
            Err(DeclarationRefusal::ProhibitedContent)
        );
        prop_assert_eq!(reg.mark_live_for_session(&sess_dig, &session_id), Ok(()));

        prop_assert_eq!(reg.suspend(&sess_dig), Ok(()));
        prop_assert_eq!(reg.fetch_by_digest(&sess_dig).unwrap().state, LifecycleState::Suspended);
        prop_assert_eq!(reg.resume(&sess_dig), Ok(()));
        prop_assert_eq!(reg.fetch_by_digest(&sess_dig).unwrap().state, LifecycleState::Live);

        prop_assert_eq!(reg.end_session(&session_id), 1);
        prop_assert_eq!(reg.fetch_by_digest(&sess_dig).unwrap().state, LifecycleState::Stale);
        prop_assert_eq!(reg.end_session(&session_id), 0);

        // Closed session cannot be reused by a new declaration.
        let mut sess_decl_2 = base_host_declaration(&key, "sess", &format!("sess.{stem}"), 1, 2);
        sess_decl_2.ttl_class = TtlClass::Session;
        let sess_dig_2 = reg
            .file_signed(&SignedManifest::sign(sess_decl_2, &key), 2_100)
            .unwrap();
        reg.admit(&sess_dig_2, "op", 2_110).unwrap();
        prop_assert_eq!(
            reg.mark_live_for_session(&sess_dig_2, &session_id),
            Err(DeclarationRefusal::ProhibitedContent)
        );
    }

    #[test]
    fn federation_scope_local_policy_and_withdrawal_authenticity_invariants(
        seed_a in 1u8..=120,
        seed_b in 121u8..=250,
        stem in ident_strategy(),
        intent in ident_strategy(),
    ) {
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);
        let mut reg = DeclarationRegistry::new();

        prop_assert_eq!(
            reg.allow_federation_scope("  "),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        let mut fed_decl = base_host_declaration(&key_a, "fed", &format!("fed.{stem}"), 1, 1);
        let id_a = fed_decl.provider;
        fed_decl.scope = DeclarationScope::Federation(intent.clone());
        let dig = reg
            .file_signed(&SignedManifest::sign(fed_decl, &key_a), 2_000)
            .unwrap();

        prop_assert_eq!(
            reg.admit(&dig, "op", 2_010),
            Err(DeclarationRefusal::FederationScopeNotConfigured)
        );
        prop_assert_eq!(reg.allow_federation_scope(intent), Ok(()));
        let adm = reg.admit(&dig, "op", 2_015).unwrap();
        prop_assert_eq!(adm.ceiling, DefaultCeiling::Excluded);
        reg.mark_live(&dig).unwrap();

        // Forged withdrawal by wrong key fails and leaves record live.
        let forged = SignedWithdrawal::sign(id_a, "fed".to_owned(), 1, 1, &key_b);
        prop_assert_eq!(reg.withdraw(&forged), Err(DeclarationRefusal::BadSignature));
        prop_assert_eq!(reg.fetch_by_digest(&dig).unwrap().state, LifecycleState::Live);

        // Authentic withdrawal tombstones record, removes from discovery and tuple resolution.
        let genuine = SignedWithdrawal::sign(id_a, "fed".to_owned(), 1, 1, &key_a);
        prop_assert_eq!(reg.withdraw(&genuine), Ok(()));
        prop_assert_eq!(reg.fetch_by_digest(&dig).unwrap().state, LifecycleState::Tombstoned);
        prop_assert!(reg.declaration_view().is_empty());
        prop_assert!(reg.resolve_tuple(&id_a, "cap.primary", 1).is_none());

        // Replaying withdrawal on an already-tombstoned record returns UnknownManifest.
        prop_assert_eq!(reg.withdraw(&genuine), Err(DeclarationRefusal::UnknownManifest));
    }

    #[test]
    fn contract_version_compatibility_and_host_attested_identity_invariants(
        maj_a in 0u32..20,
        min_a in 0u32..50,
        maj_b in 0u32..20,
        min_b in 0u32..50,
        name_a in ident_strategy(),
        name_b in ident_strategy(),
    ) {
        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);

        let id_a1 = host_attested_identity(&name_a);
        let id_a2 = host_attested_identity(&name_a);
        prop_assert_eq!(id_a1, id_a2);
        prop_assert_eq!(id_a1.to_hex().len(), 64);
        if name_a != name_b {
            prop_assert_ne!(id_a1, host_attested_identity(&name_b));
        }
    }
}

#[test]
fn static_catalog_projection_matches_provider_registry_downstream() {
    let mut reg = DeclarationRegistry::new();
    let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
    assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());

    let view_names: BTreeSet<String> = reg
        .declaration_view()
        .into_iter()
        .map(|card| card.name)
        .collect();
    assert_eq!(view_names, PROVIDER_REGISTRY.catalog_names());
    assert_eq!(
        reg.default_ceiling_names(),
        PROVIDER_REGISTRY.default_ceiling_names()
    );

    for digest in &digests {
        let record = reg.fetch_by_digest(digest).unwrap();
        assert_eq!(record.provenance, Provenance::HostAttested);
        assert_eq!(record.declaration.ttl_class, TtlClass::Static);
        assert_eq!(record.state, LifecycleState::Live);
    }
}
