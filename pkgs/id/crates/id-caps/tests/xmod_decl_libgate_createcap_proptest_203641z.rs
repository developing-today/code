//! Property-based tests for `declaration`, `library_gate`, and `creation_cap`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T20:36:41Z
//! - Run (America/Chicago): 2026-12-24T14:36:41-06:00
//! - Seed: Gemini|2026-12-24T20:36:41Z|2026-12-24T14:36:41-06:00
//! - Slice: declaration × library_gate × creation_cap

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    NameError, Namespace, ObjectKind, SourceEvent,
};
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRegistry, ProviderIdentity, SignedManifest,
    host_attested_identity, project_static,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn valid_namespace() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._:-]{0,12}(/[a-zA-Z0-9][a-zA-Z0-9._:-]{0,12}){0,2}"
}

fn valid_kind() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn declaration_contract_version_is_equivalence_on_major(
        a_maj in 0u32..=10,
        a_min in 0u32..=100,
        b_maj in 0u32..=10,
        b_min in 0u32..=100,
        c_maj in 0u32..=10,
        c_min in 0u32..=100,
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
    fn declaration_host_attested_identity_and_static_projection_deterministic(
        idx in 0usize..1024usize,
        seed in prop::array::uniform32(any::<u8>()),
    ) {
        let manifests = PROVIDER_REGISTRY.entries();
        if manifests.is_empty() {
            return Ok(());
        }
        let entry = &manifests[idx % manifests.len()];
        let id1 = host_attested_identity(entry.name);
        let id2 = host_attested_identity(entry.name);
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(id1.to_hex().len(), 64);

        let projected = project_static(entry);
        prop_assert_eq!(projected.format_version, CURRENT_FORMAT_VERSION);
        prop_assert_eq!(projected.canonical_bytes(), project_static(entry).canonical_bytes());
        prop_assert_eq!(projected.digest(), project_static(entry).digest());

        // Sign a dynamic copy with a fresh ed25519 key and verify round-trip signature.
        let signing_key = SigningKey::from_bytes(&seed);
        let mut dyn_decl = projected.clone();
        dyn_decl.provider = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        let signed = SignedManifest::sign(dyn_decl.clone(), &signing_key);
        prop_assert!(signed.verify_signature().is_ok());

        // Tampering with manifest_version invalidates the signature.
        let mut tampered = signed;
        tampered.declaration.manifest_version = tampered.declaration.manifest_version.wrapping_add(1);
        prop_assert!(tampered.verify_signature().is_err());

        // Static catalog loads deterministically into DeclarationRegistry.
        let mut reg = DeclarationRegistry::new();
        let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(digests.len(), manifests.len());
        if let Some(first_digest) = digests.first() {
            prop_assert!(reg.fetch_by_digest(first_digest).is_some());
        }
    }

    #[test]
    fn library_gate_uncertified_and_unknown_always_fail_closed(
        unknown_req in "unknown_cap_[a-z]{3,8}_[0-9]{1,3}",
        certified in any::<bool>(),
        require_checked in any::<bool>(),
    ) {
        let record = ResolutionRecord {
            importing_world: "world-test".to_owned(),
            library_name: "lib-test".to_owned(),
            library_version: "0.1.0".to_owned(),
            manifest_hash: "abc123".to_owned(),
            source: ImportSource::Registry,
            declared_only: false,
            closure: vec![ClosureEntry {
                name: "lib-test".to_owned(),
                hash: "abc123".to_owned(),
            }],
            transitive_requirements: vec![PlatformRequirement {
                name: unknown_req.clone(),
                version_pin: None,
            }],
            checked_surface: Some(CheckedSurface {
                platform: "test-platform".to_owned(),
                catalog_version: "1".to_owned(),
            }),
            outcome: ResolutionOutcome::Resolved,
        };
        let inputs = GateInputs {
            platform_surface: BTreeSet::from([unknown_req.clone()]),
            world_requested: BTreeSet::from([unknown_req]),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: certified,
            require_checked,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(failures) = &verdict.outcome else {
            return Err(TestCaseError::fail("unknown requirement must be refused"));
        };
        prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UnknownRequirement));
        if !certified {
            prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
        }
        let Some(diag) = &verdict.diagnostic else {
            return Err(TestCaseError::fail("refused verdict must include diagnostic"));
        };
        prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    }

    #[test]
    fn library_gate_accepts_known_requirement_when_all_subsets_hold(
        idx in 0usize..1024usize,
    ) {
        let manifests = PROVIDER_REGISTRY.entries();
        if manifests.is_empty() {
            return Ok(());
        }
        let cap_name = manifests[idx % manifests.len()].name.to_owned();
        let record = ResolutionRecord {
            importing_world: "world-ok".to_owned(),
            library_name: "lib-ok".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "def456".to_owned(),
            source: ImportSource::Registry,
            declared_only: false,
            closure: vec![ClosureEntry {
                name: "lib-ok".to_owned(),
                hash: "def456".to_owned(),
            }],
            transitive_requirements: vec![PlatformRequirement {
                name: cap_name.clone(),
                version_pin: None,
            }],
            checked_surface: Some(CheckedSurface {
                platform: "plat".to_owned(),
                catalog_version: "1".to_owned(),
            }),
            outcome: ResolutionOutcome::Resolved,
        };
        let inputs = GateInputs {
            platform_surface: BTreeSet::from([cap_name.clone()]),
            world_requested: BTreeSet::from([cap_name.clone()]),
            discovered_used: BTreeSet::from([cap_name]),
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());
    }

    #[test]
    fn creation_cap_name_validation_bounds(
        ns in valid_namespace(),
        kind in valid_kind(),
        bits in 0u8..=u8::MAX,
    ) {
        prop_assert!(Namespace::new(&ns).is_ok());
        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        let too_long_ns = "a".repeat(MAX_NAMESPACE_LEN + 1);
        prop_assert!(matches!(Namespace::new(&too_long_ns), Err(NameError::TooLong { .. })), "expected Err(NameError::TooLong)");

        prop_assert!(ObjectKind::new(&kind).is_ok());
        prop_assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
        let too_long_kind = "k".repeat(MAX_KIND_LEN + 1);
        prop_assert!(matches!(ObjectKind::new(&too_long_kind), Err(NameError::TooLong { .. })), "expected Err(NameError::TooLong)");

        let parsed = CreationRights::from_bits(bits);
        prop_assert_eq!(parsed.is_some(), bits <= CreationRights::ALL.bits());
        if let Some(r) = parsed {
            prop_assert_eq!(r.bits(), bits);
            prop_assert!(CreationRights::ALL.contains(r));
            prop_assert_eq!(r.union(CreationRights::NONE), r);
        }
    }

    #[test]
    fn creation_cap_attenuation_monotonicity_and_shared_grant_quota(
        ns_str in valid_namespace(),
        k1_str in valid_kind(),
        k2_str in valid_kind(),
        quota in 1u64..=8u64,
        expires_at in 100u64..=10_000u64,
        nonce in any::<u64>(),
    ) {
        let Ok(ns) = Namespace::new(&ns_str) else {
            return Err(TestCaseError::fail("valid namespace must parse"));
        };
        let Ok(k1) = ObjectKind::new(&k1_str) else {
            return Err(TestCaseError::fail("valid kind 1 must parse"));
        };
        let Ok(k2) = ObjectKind::new(&k2_str) else {
            return Err(TestCaseError::fail("valid kind 2 must parse"));
        };

        // Empty holder refused.
        let bad_grant = CreationGrant {
            holder: String::new(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([k1.clone()]),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        };
        prop_assert_eq!(CreationCap::issue(bad_grant), Err(IssueError::EmptyHolder));

        let grant = CreationGrant {
            holder: "curator-app".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([k1.clone(), k2]),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        };
        let Ok(cap) = CreationCap::issue(grant) else {
            return Err(TestCaseError::fail("valid grant must issue"));
        };
        prop_assert!(!cap.is_expired(expires_at - 1));
        prop_assert!(cap.is_expired(expires_at));

        // Widening quota or expiry must be refused.
        let wider_quota = Attenuation {
            quota: Some(quota.saturating_add(1)),
            ..Attenuation::default()
        };
        prop_assert!(matches!(
            cap.attenuate(&wider_quota),
            Err(AttenuateError::LargerQuota { .. })
        ), "expected Err(AttenuateError::LargerQuota)");
        let later_expiry = Attenuation {
            expires_at: Some(expires_at.saturating_add(1)),
            ..Attenuation::default()
        };
        prop_assert!(matches!(
            cap.attenuate(&later_expiry),
            Err(AttenuateError::LaterExpiry { .. })
        ), "expected Err(AttenuateError::LaterExpiry)");

        // Narrowing preserves grant id and shares quota in CreationLedger.
        let narrow = Attenuation {
            kinds: Some(BTreeSet::from([k1.clone()])),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(quota),
            expires_at: Some(expires_at),
        };
        let Ok(child) = cap.attenuate(&narrow) else {
            return Err(TestCaseError::fail("valid attenuation must succeed"));
        };
        prop_assert_eq!(child.grant, cap.grant);

        let mut ledger = CreationLedger::new();
        let req = CreationRequest {
            namespace: ns,
            kind: k1,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "m1".to_owned(),
            },
        };
        for seq in 1..=quota {
            let Ok(prov) = ledger.authorize(&child, &req, expires_at - 1) else {
                return Err(TestCaseError::fail("within-quota creation must succeed"));
            };
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(prov.digest(), prov.digest());
        }
        prop_assert_eq!(ledger.used(&cap.grant), quota);
        // Next creation using parent cap is also denied because grant quota is shared.
        let denied = ledger.authorize(&cap, &req, expires_at - 1);
        prop_assert!(matches!(denied, Err(CreationDenial::QuotaExhausted(_))), "expected Err(CreationDenial::QuotaExhausted)");
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
