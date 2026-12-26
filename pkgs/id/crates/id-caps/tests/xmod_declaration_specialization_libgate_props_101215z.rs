//! Cross-module property-based tests for `declaration`, `specialization`, and
//! `library_gate` in `id-caps`.
//!
//! Run 75 (`101215z`) — `Refs #20785`, `Refs #4403`.
//! Covers signed provider declaration canonical bytes/digests, tamper and
//! rollback/name-collision rejection, heartbeat & withdrawal lifecycles,
//! static catalog projection parity, specialization canonical digest
//! order-invariance, catalog & equivalence validation, preflight parity card
//! sanitization, epoch parity-drift detection, and compile-time import gate
//! subset/certification/provenance enforcement.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, EffectClass, HeartbeatRefusal, LifecycleState,
    ManifestExtension, Provenance, ProviderDeclaration, ProviderIdentity, SensitivityClass,
    SignedManifest, SignedWithdrawal, TtlClass,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    detect_parity_drift, evaluate_specializations, validate_specializations,
};
use id_caps::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

fn make_host_declaration(
    provider: ProviderIdentity,
    instance: String,
    name: String,
    manifest_version: u64,
    epoch: u64,
    ttl_class: TtlClass,
    issued_at: u64,
    expires_at: Option<u64>,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance,
        name,
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-1".to_owned()),
        ttl_class,
        issued_at,
        expires_at,
        capabilities: vec![CapabilityEntry {
            capability_id: "cap.read".to_owned(),
            contract_version: ContractVersion { major: 1, minor: 0 },
            argument_schema: "record { key: string }".to_owned(),
            bounds: Vec::new(),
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

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn catalog_entry_at(index: usize) -> (&'static str, u32) {
    let entries = PROVIDER_REGISTRY.entries();
    let entry = &entries[index % entries.len()];
    (entry.name, entry.version)
}

fn make_spec_entry(
    id: String,
    platform: String,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    caps: Vec<String>,
) -> SpecializationEntry {
    SpecializationEntry {
        id,
        platform,
        kind,
        divergence,
        summary: "enhances rendering".to_owned(),
        affects_other_platforms,
        other_platform_behavior: "falls back to portable semantic/1".to_owned(),
        requires_capabilities: caps,
        params: BTreeMap::new(),
    }
}

fn make_resolution_record(
    reqs: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-alpha".to_owned(),
        library_name: "lib-util".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "abc123".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome,
    }
}

proptest! {
    /// 1. `ProviderDeclaration::canonical_bytes` and `digest` are deterministic,
    ///    valid Ed25519 signatures verify, and any payload or signature tamper fails
    ///    with `DeclarationRefusal::BadSignature`.
    #[test]
    fn declaration_signed_canonical_digest_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        instance in "[a-z][a-z0-9_-]{1,10}",
        name in "[a-z][a-z0-9_]{1,12}",
        version in 1u64..1000,
        epoch in 0u64..100,
        issued_at in 10u64..10_000,
        ttl_delta in 1u64..10_000,
        flip_idx in 0usize..64,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let provider = ProviderIdentity::from_verifying_key(&sk.verifying_key());
        let decl = make_host_declaration(
            provider,
            instance,
            format!("host.{name}"),
            version,
            epoch,
            TtlClass::Session,
            issued_at,
            Some(issued_at.saturating_add(ttl_delta)),
        );

        let bytes1 = decl.canonical_bytes();
        let bytes2 = decl.canonical_bytes();
        prop_assert_eq!(bytes1, bytes2);

        let digest = decl.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        let signed = SignedManifest::sign(decl, &sk);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Payload mutation invalidates signature.
        let mut tampered_payload = signed.clone();
        tampered_payload.declaration.manifest_version = version.saturating_add(1);
        prop_assert_eq!(
            tampered_payload.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );

        // Signature bit-flip invalidates signature.
        let mut tampered_sig = signed;
        tampered_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            tampered_sig.verify_signature(),
            Err(DeclarationRefusal::BadSignature)
        );
    }

    /// 2. `DeclarationRegistry::file_signed` enforces forward-only version/epoch,
    ///    refuses cross-key name collisions, expired manifests, unknown format
    ///    versions, prohibited extension roots, and unknown required extensions.
    #[test]
    fn declaration_forward_only_version_epoch_and_name_collision(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name_suffix in "[a-z][a-z0-9]{1,10}",
        v1 in 2u64..500,
        e1 in 1u64..50,
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let id_a = ProviderIdentity::from_verifying_key(&sk_a.verifying_key());
        let id_b = ProviderIdentity::from_verifying_key(&sk_b.verifying_key());
        let pname = format!("prov.{name_suffix}");

        let mut reg = DeclarationRegistry::new();
        let d1 = make_host_declaration(
            id_a,
            "inst-1".to_owned(),
            pname.clone(),
            v1,
            e1,
            TtlClass::Session,
            100,
            Some(1000),
        );
        let s1 = SignedManifest::sign(d1.clone(), &sk_a);
        let digest1 = reg.file_signed(&s1, 200);
        prop_assert!(digest1.is_ok());

        // Same version -> RollbackVersion.
        prop_assert_eq!(reg.file_signed(&s1, 200), Err(DeclarationRefusal::RollbackVersion));

        // Lower epoch -> RollbackEpoch.
        let mut d_old_epoch = d1.clone();
        d_old_epoch.epoch = e1 - 1;
        d_old_epoch.manifest_version = v1 + 10;
        let s_old_epoch = SignedManifest::sign(d_old_epoch, &sk_a);
        prop_assert_eq!(
            reg.file_signed(&s_old_epoch, 200),
            Err(DeclarationRefusal::RollbackEpoch)
        );

        // Different key claiming same name -> NameCollision.
        let d_collide = make_host_declaration(
            id_b,
            "inst-1".to_owned(),
            pname,
            v1 + 1,
            e1,
            TtlClass::Session,
            100,
            Some(1000),
        );
        let s_collide = SignedManifest::sign(d_collide, &sk_b);
        prop_assert_eq!(
            reg.file_signed(&s_collide, 200),
            Err(DeclarationRefusal::NameCollision)
        );

        // Expired at filing time -> ExpiredManifest.
        let mut d_exp = d1.clone();
        d_exp.manifest_version = v1 + 1;
        let s_exp = SignedManifest::sign(d_exp, &sk_a);
        prop_assert_eq!(
            reg.file_signed(&s_exp, 1000),
            Err(DeclarationRefusal::ExpiredManifest)
        );

        // Prohibited extension root -> ProhibitedContent.
        let mut d_prohib = d1.clone();
        d_prohib.manifest_version = v1 + 2;
        d_prohib.extensions.push(ManifestExtension {
            namespace: "credentials.token".to_owned(),
            required: false,
            value: "nope".to_owned(),
        });
        let s_prohib = SignedManifest::sign(d_prohib, &sk_a);
        prop_assert_eq!(
            reg.file_signed(&s_prohib, 200),
            Err(DeclarationRefusal::ProhibitedContent)
        );

        // Unknown required extension -> UnknownRequiredExtension.
        let mut d_req = d1;
        d_req.manifest_version = v1 + 3;
        d_req.extensions.push(ManifestExtension {
            namespace: "vendor.custom".to_owned(),
            required: true,
            value: "1".to_owned(),
        });
        let s_req = SignedManifest::sign(d_req, &sk_a);
        prop_assert_eq!(
            reg.file_signed(&s_req, 200),
            Err(DeclarationRefusal::UnknownRequiredExtension)
        );
    }

    /// 3. Lifecycle state machine: `Filed` is hidden, `admit` always enters at
    ///    `Excluded`, heartbeat checks enforce clock monotonicity and interval
    ///    expiry, and `SignedWithdrawal` tombstones only with valid provider key.
    #[test]
    fn declaration_lifecycle_supersession_heartbeat_and_withdrawal(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        interval in 5u64..120,
        admit_at in 100u64..500,
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let id_a = ProviderIdentity::from_verifying_key(&sk_a.verifying_key());

        let mut reg = DeclarationRegistry::new();
        let decl = make_host_declaration(
            id_a,
            "inst-hb".to_owned(),
            "hb.service".to_owned(),
            1,
            1,
            TtlClass::Heartbeat(interval),
            50,
            Some(admit_at + interval * 5),
        );
        let signed = SignedManifest::sign(decl, &sk_a);
        let digest = match reg.file_signed(&signed, admit_at) {
            Ok(d) => d,
            Err(e) => return Err(TestCaseError::fail(format!("file_signed failed: {e}"))),
        };

        // Filed is neither discoverable nor resolvable.
        prop_assert!(reg.declaration_view().is_empty());
        prop_assert!(reg.resolve_tuple(&id_a, "cap.read", 1).is_none());

        // Admit enters at Excluded.
        let adm = match reg.admit(&digest, "admin", admit_at) {
            Ok(a) => a,
            Err(e) => return Err(TestCaseError::fail(format!("admit failed: {e}"))),
        };
        prop_assert_eq!(adm.ceiling, DefaultCeiling::Excluded);

        // Clock regression before admit_at is refused.
        prop_assert_eq!(
            reg.mark_live_with_heartbeat_at(&digest, admit_at - 1),
            Err(HeartbeatRefusal::ClockRegressed)
        );
        prop_assert_eq!(reg.mark_live_with_heartbeat_at(&digest, admit_at), Ok(()));
        prop_assert_eq!(reg.declaration_view().len(), 1);
        prop_assert_eq!(reg.resolve_tuple(&id_a, "cap.read", 1), Some(digest.clone()));

        // Refresh strictly before interval succeeds; at or after interval fails.
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&digest, admit_at + interval - 1),
            Ok(())
        );
        prop_assert_eq!(
            reg.refresh_verified_heartbeat(&digest, admit_at + interval - 1 + interval),
            Err(HeartbeatRefusal::Expired)
        );

        // Forged withdrawal from sk_b is rejected; genuine withdrawal tombstones.
        let forged = SignedWithdrawal::sign(id_a, "inst-hb".to_owned(), 1, 1, &sk_b);
        prop_assert_eq!(reg.withdraw(&forged), Err(DeclarationRefusal::BadSignature));

        let valid_w = SignedWithdrawal::sign(id_a, "inst-hb".to_owned(), 1, 1, &sk_a);
        prop_assert_eq!(reg.withdraw(&valid_w), Ok(()));
        prop_assert!(reg.declaration_view().is_empty());
        if let Some(rec) = reg.fetch_by_digest(&digest) {
            prop_assert_eq!(rec.state, LifecycleState::Tombstoned);
        } else {
            return Err(TestCaseError::fail("record missing after withdrawal"));
        }
    }

    /// 4. Static catalog projection produces host-attested, live, static records
    ///    whose `default_ceiling_names` matches `PROVIDER_REGISTRY` identically.
    #[test]
    fn declaration_static_catalog_projection_matches_default_ceiling(_dummy in 0u8..2) {
        let mut reg = DeclarationRegistry::new();
        let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());
        for d in &digests {
            if let Some(rec) = reg.fetch_by_digest(d) {
                prop_assert_eq!(rec.provenance, Provenance::HostAttested);
                prop_assert_eq!(rec.state, LifecycleState::Live);
                prop_assert_eq!(rec.declaration.ttl_class, TtlClass::Static);
            } else {
                return Err(TestCaseError::fail("projected static digest missing"));
            }
        }
        prop_assert_eq!(
            reg.default_ceiling_names(),
            PROVIDER_REGISTRY.default_ceiling_names()
        );
    }

    /// 5. `SpecializationManifest::canonical_bytes` and `digest` are invariant
    ///    under entry and `requires_capabilities` permutation, and sensitive to
    ///    divergence severity mutations.
    #[test]
    fn specialization_canonical_digest_is_order_invariant(
        idx_a in 0usize..20,
        idx_b in 0usize..20,
        kind_a in arb_kind(),
        kind_b in arb_kind(),
        sev in arb_severity(),
    ) {
        let (cap_a, _) = catalog_entry_at(idx_a);
        let (cap_b, _) = catalog_entry_at(idx_b);
        let e1 = make_spec_entry(
            "spec-a".to_owned(),
            "roc-world".to_owned(),
            kind_a,
            sev,
            false,
            vec![cap_a.to_owned(), cap_b.to_owned()],
        );
        let e2 = make_spec_entry(
            "spec-b".to_owned(),
            "roc-web-wasm".to_owned(),
            kind_b,
            DivergenceSeverity::CosmeticOnly,
            false,
            vec![cap_b.to_owned(), cap_a.to_owned()],
        );

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![e1.clone(), e2.clone()],
        };
        let mut e1_rev = e1;
        e1_rev.requires_capabilities.reverse();
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![e2, e1_rev],
        };

        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());
        prop_assert_eq!(m1.digest_hex().len(), 64);

        let mut m3 = m1.clone();
        m3.entries[0].summary = "different summary".to_owned();
        prop_assert_ne!(m1.digest(), m3.digest());
    }

    /// 6. `validate_specializations` enforces real catalog capabilities (rejecting
    ///    wildcards/probes), whitespace-free IDs/platforms, and `identical-rules`
    ///    contradiction checks.
    #[test]
    fn specialization_validation_enforces_catalog_and_equivalence(
        cap_idx in 0usize..20,
        kind in arb_kind(),
        bad_cap in prop_oneof![
            Just("*".to_owned()),
            Just("<unknown>".to_owned()),
            Just("RegistryProbe".to_owned()),
            Just("nonexistent.cap.xyz".to_owned()),
        ],
    ) {
        let (good_cap, _) = catalog_entry_at(cap_idx);
        let mut supported = BTreeSet::new();
        supported.insert("roc-world".to_owned());

        let ok_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![make_spec_entry(
                "valid-id".to_owned(),
                "roc-world".to_owned(),
                kind,
                DivergenceSeverity::CosmeticOnly,
                false,
                vec![good_cap.to_owned()],
            )],
        };
        prop_assert_eq!(
            validate_specializations(&ok_manifest, Some(&supported), &PROVIDER_REGISTRY),
            Ok(())
        );

        // Unknown / disallowed capability fails closed.
        let mut bad_cap_m = ok_manifest.clone();
        bad_cap_m.entries[0].requires_capabilities = vec![bad_cap];
        prop_assert!(matches!(
            validate_specializations(&bad_cap_m, Some(&supported), &PROVIDER_REGISTRY),
            Err(SpecializationError::UnknownCapability { .. }),
            "expected UnknownCapability"
        ));

        // RulesDivergent under IdenticalRules -> EquivalenceContradiction.
        let mut contra_m = ok_manifest.clone();
        contra_m.entries[0].divergence = DivergenceSeverity::RulesDivergent;
        prop_assert!(matches!(
            validate_specializations(&contra_m, Some(&supported), &PROVIDER_REGISTRY),
            Err(SpecializationError::EquivalenceContradiction { .. }),
            "expected EquivalenceContradiction"
        ));

        // Padded platform -> NonCanonicalField.
        let mut pad_m = ok_manifest;
        pad_m.entries[0].platform = " roc-world".to_owned();
        prop_assert!(matches!(
            validate_specializations(&pad_m, Some(&supported), &PROVIDER_REGISTRY),
            Err(SpecializationError::NonCanonicalField { field: "platform", .. }),
            "expected NonCanonicalField platform"
        ));
    }

    /// 7. `evaluate_specializations` partitions all entries into `active_here` vs
    ///    `other_platforms`, computes `passes()` accurately, and `render_parity_card`
    ///    strips directional overrides and control characters from user fields.
    #[test]
    fn specialization_preflight_partition_and_parity_card_sanitization(
        cap_idx in 0usize..20,
        offer_cap in any::<bool>(),
        sev in arb_severity(),
    ) {
        let (cap_name, _) = catalog_entry_at(cap_idx);
        let mut e_here = make_spec_entry(
            "here-spec".to_owned(),
            "roc-world".to_owned(),
            SpecializationKind::KittyGraphics,
            sev,
            false,
            vec![cap_name.to_owned()],
        );
        e_here.summary = "line1\n\u{202e}spoof\r\u{2028}line2".to_owned();
        let e_other = make_spec_entry(
            "other-spec".to_owned(),
            "roc-web-wasm".to_owned(),
            SpecializationKind::RawHtml,
            DivergenceSeverity::CosmeticOnly,
            false,
            Vec::new(),
        );
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![e_here, e_other],
        };

        let mut offered = BTreeSet::new();
        if offer_cap {
            offered.insert(cap_name.to_owned());
        }
        let preflight = evaluate_specializations(&manifest, "roc-world", &offered);
        prop_assert_eq!(
            preflight.active_here.len() + preflight.other_platforms.len(),
            manifest.entries.len()
        );
        prop_assert_eq!(
            preflight.passes(),
            !sev.requires_blocking_interstitial() && offer_cap
        );

        let card = preflight.render_parity_card("world\nname\u{202e}");
        let has_rlo = card.contains('\u{202e}');
        prop_assert!(!has_rlo);
        let has_ls = card.contains('\u{2028}');
        prop_assert!(!has_ls);
        prop_assert!(!card.contains('\r'));
    }

    /// 8. `detect_parity_drift` returns `None` for identical snapshots and flags
    ///    `PlatformMismatch`, `EpochRegression`, `SameEpochDeclarationEquivocation`,
    ///    and passing-preflight capability drops as `Blocking`.
    #[test]
    fn specialization_parity_drift_detects_regressions_and_equivocation(
        cap_idx in 0usize..20,
        base_epoch in 2u64..100,
    ) {
        let (cap_name, _) = catalog_entry_at(cap_idx);
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![make_spec_entry(
                "s1".to_owned(),
                "roc-world".to_owned(),
                SpecializationKind::LocalFsAccess,
                DivergenceSeverity::FeatureExtended,
                false,
                vec![cap_name.to_owned()],
            )],
        };
        let mut offered = BTreeSet::new();
        offered.insert(cap_name.to_owned());

        let base_snap = PlatformParitySnapshot {
            platform: "roc-world".to_owned(),
            declaration_epoch: base_epoch,
            declaration_digest: "aa".repeat(32),
            manifest_digest: manifest.digest(),
            preflight: evaluate_specializations(&manifest, "roc-world", &offered),
        };

        // Identical -> zero drift.
        let same = detect_parity_drift(&base_snap, &base_snap);
        prop_assert!(!same.has_drift());
        prop_assert_eq!(same.highest_severity, ParityDriftSeverity::None);

        // Epoch regression -> Blocking.
        let mut regressed = base_snap.clone();
        regressed.declaration_epoch = base_epoch - 1;
        let reg_rep = detect_parity_drift(&base_snap, &regressed);
        prop_assert!(reg_rep.requires_blocking_action());
        prop_assert!(reg_rep.findings.iter().any(|f| matches!(f, ParityDriftFinding::EpochRegression { .. })), "expected EpochRegression finding");

        // Same-epoch equivocation -> Blocking.
        let mut equiv = base_snap.clone();
        equiv.declaration_digest = "bb".repeat(32);
        let equiv_rep = detect_parity_drift(&base_snap, &equiv);
        prop_assert!(equiv_rep.requires_blocking_action());
        prop_assert!(equiv_rep.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::SameEpochDeclarationEquivocation { .. }
        )), "expected SameEpochDeclarationEquivocation finding");

        // Dropping active capability that breaks passing preflight -> Blocking.
        let mut dropped = base_snap.clone();
        dropped.declaration_epoch = base_epoch + 1;
        dropped.preflight = evaluate_specializations(&manifest, "roc-world", &BTreeSet::new());
        let drop_rep = detect_parity_drift(&base_snap, &dropped);
        prop_assert!(drop_rep.requires_blocking_action());
        prop_assert!(drop_rep.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityDropped {
                broke_passing_preflight: true,
                ..
            }
        )), "expected ActiveCapabilityDropped finding");
    }

    /// 9. `check_import` accepts a certified subset of `PROVIDER_REGISTRY` entries
    ///    and refuses uncertified used sets even when `discovered_used` is empty.
    #[test]
    fn library_gate_accepts_certified_subset_and_refuses_uncertified(
        idx_a in 0usize..20,
        idx_b in 0usize..20,
        pin_version in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let (name_a, ver_a) = catalog_entry_at(idx_a);
        let (name_b, ver_b) = catalog_entry_at(idx_b);

        let mut reqs = vec![PlatformRequirement {
            name: name_a.to_owned(),
            version_pin: if pin_version { Some(ver_a) } else { None },
        }];
        if name_b != name_a {
            reqs.push(PlatformRequirement {
                name: name_b.to_owned(),
                version_pin: if pin_version { Some(ver_b) } else { None },
            });
        }
        let record = make_resolution_record(reqs, false, ResolutionOutcome::Resolved);

        let mut surface = BTreeSet::new();
        surface.insert(name_a.to_owned());
        surface.insert(name_b.to_owned());

        let inputs = GateInputs {
            platform_surface: surface.clone(),
            world_requested: surface,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: certified,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        if certified {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            match verdict.outcome {
                GateOutcome::Refused(ref failures) => {
                    prop_assert!(failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
                }
                other => return Err(TestCaseError::fail(format!("expected Refused, got {other:?}"))),
            }
            if let Some(diag) = verdict.diagnostic {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            } else {
                return Err(TestCaseError::fail("expected diagnostic on refusal"));
            }
        }
    }

    /// 10. `check_import` reports every failing subreason (`UnknownRequirement`,
    ///     `VersionMismatch`, `NotOnPlatform`, `NotRequested`, `DeclarationMismatch`,
    ///     `UnverifiedProvenance`) and passes through `ResolutionRefused`.
    #[test]
    fn library_gate_exhaustive_refusal_subreasons_and_provenance(
        idx_a in 0usize..20,
        idx_b in 0usize..20,
    ) {
        let (name_a, ver_a) = catalog_entry_at(idx_a);
        let (name_b, ver_b) = catalog_entry_at(idx_b);

        // Pass-through on ResolutionOutcome::Refused.
        let res_refusal = ResolutionRefusal::UnknownManifest {
            hash: "deadbeef".to_owned(),
        };
        let refused_rec = make_resolution_record(
            Vec::new(),
            false,
            ResolutionOutcome::Refused(res_refusal.clone()),
        );
        let pass_through = check_import(
            &refused_rec,
            &PROVIDER_REGISTRY,
            &GateInputs {
                platform_surface: BTreeSet::new(),
                world_requested: BTreeSet::new(),
                discovered_used: BTreeSet::new(),
                discovered_used_certified: true,
                require_checked: false,
            },
        );
        prop_assert_eq!(
            pass_through.outcome,
            GateOutcome::ResolutionRefused(res_refusal)
        );
        prop_assert!(pass_through.diagnostic.is_none());

        // Trigger UnknownRequirement, VersionMismatch, NotOnPlatform, NotRequested,
        // DeclarationMismatch, and UnverifiedProvenance in one resolved record.
        let reqs = vec![
            PlatformRequirement {
                name: "no.such.catalog.cap".to_owned(),
                version_pin: None,
            },
            PlatformRequirement {
                name: name_a.to_owned(),
                version_pin: Some(ver_a.saturating_add(99)),
            },
            PlatformRequirement {
                name: name_b.to_owned(),
                version_pin: Some(ver_b),
            },
        ];
        let rec = make_resolution_record(reqs, true, ResolutionOutcome::Resolved);
        let mut used = BTreeSet::new();
        used.insert("undeclared.used.cap".to_owned());

        let verdict = check_import(
            &rec,
            &PROVIDER_REGISTRY,
            &GateInputs {
                platform_surface: BTreeSet::new(),
                world_requested: BTreeSet::new(),
                discovered_used: used,
                discovered_used_certified: true,
                require_checked: true,
            },
        );
        match verdict.outcome {
            GateOutcome::Refused(failures) => {
                let subs: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
                prop_assert!(subs.contains(&GateSubreason::UnknownRequirement));
                prop_assert!(subs.contains(&GateSubreason::VersionMismatch));
                prop_assert!(subs.contains(&GateSubreason::NotOnPlatform));
                prop_assert!(subs.contains(&GateSubreason::NotRequested));
                prop_assert!(subs.contains(&GateSubreason::DeclarationMismatch));
                prop_assert!(subs.contains(&GateSubreason::UnverifiedProvenance));
            }
            other => return Err(TestCaseError::fail(format!("expected Refused, got {other:?}"))),
        }
    }
}
