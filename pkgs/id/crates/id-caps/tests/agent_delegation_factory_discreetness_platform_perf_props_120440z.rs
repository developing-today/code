//! Property-based tests for `agent_delegation`, `factory_discreetness`, and `platform_performance`.
//!
//! Covers `Role` / `RoleBinding` / `Delegation` / `EdgeScopes` signing, attenuation,
//! lifetime bounds, and expiry; `verify_factory_discreetness` and `sense_key_projection`
//! fail-closed impurity checks; and `SignedPlatformPerformanceEvidence` signature,
//! host/fixture matching, and sampling-floor budget verdicts.
//!
//! ABI drift audit (`2026-12-26T03:19:32Z`): Rust-only property test suite with no C FFI
//! exports or Roc host shims; verified free of drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role,
    RoleBinding, authorize_edge, verify_join,
};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PerformanceSamplingFloor, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence, assess_fixture_update_budget,
    assess_sampled_fixture_update_budget, classify_performance_evidence,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn agent_delegation_lifecycle_and_edge_authorization(
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        world in "[a-z][a-z0-9_-]{1,16}",
        role_name in "[a-z][a-z0-9_-]{1,12}",
        now in 1_000u64..1_000_000u64,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
    ) {
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        prop_assume!(owner_key.verifying_key() != other_key.verifying_key());

        let agent = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assert_eq!(agent.to_hex().len(), 64);
        prop_assert!(agent.verifying_key().is_ok());

        // Lifetime out-of-bounds is rejected.
        prop_assert_eq!(
            Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let role = Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], lifetime).unwrap();
        prop_assert!(role.applies_to(&world));
        prop_assert!(!role.applies_to("other-world-not-listed"));

        let binding = RoleBinding::bind(&owner_key, &world, &role, agent).unwrap();
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        // Non-owner or widened scope delegation is refused.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, WorldScopes::JOIN, now, lifetime),
            Err(DelegationRefusal::NotOwner)
        );
        prop_assert_eq!(
            Delegation::issue(&owner_key, &binding, WorldScopes::MODERATOR, now, lifetime),
            Err(DelegationRefusal::WidenedBeyondCeiling)
        );

        let deleg = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, lifetime).unwrap();
        prop_assert_eq!(deleg.proof_ref().len(), 64);

        // EdgeScopes parsing and hosted-edge authorization.
        let edge_str = format!("world:{world} role:{role_name}");
        let edge = EdgeScopes::parse(&edge_str).unwrap();
        prop_assert_eq!(&edge.world, &world);
        prop_assert_eq!(&edge.role, &role_name);
        prop_assert_eq!(EdgeScopes::parse("invalid-token"), Err(DelegationRefusal::BadEdgeScopes));

        // Missing binding always grants nothing.
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&deleg), now),
            Err(DelegationRefusal::NoRoleBinding)
        );

        // Valid join before expiry succeeds; after expiry is refused.
        let grant = authorize_edge(&edge, Some(&binding), Some(&deleg), now).unwrap();
        prop_assert_eq!(grant.scopes, WorldScopes::JOIN);
        prop_assert!(verify_join(&binding, Some(&deleg), &world, now + lifetime + 1).is_err());

        // Owner can renew; non-owner cannot.
        prop_assert_eq!(
            deleg.renew(&binding, &other_key, now + 10, lifetime),
            Err(DelegationRefusal::NotOwner)
        );
        let renewed = deleg.renew(&binding, &owner_key, now + 10, lifetime).unwrap();
        prop_assert!(verify_join(&binding, Some(&renewed), &world, now + 10).is_ok());
    }

    #[test]
    fn factory_discreetness_and_sense_key_projection_invariants(
        pure_cap in "[a-z]{3,10}\\.[a-z]{3,10}",
        ambient_cap in "[a-z]{3,10}\\.[a-z]{3,10}",
        bad_cap in "[a-z]{3,10}\\.[a-z]{3,10}",
        is_state_write in any::<bool>(),
    ) {
        // Uncertified UsedCaps built via public UsedCaps::new must always be refused by verify_factory_discreetness.
        let used = UsedCaps::new(
            BTreeSet::from(["kv.get".to_owned()]),
            false,
            BTreeSet::from(["main.wasm".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let declared = BTreeSet::from(["kv.get".to_owned()]);
        prop_assert_eq!(
            verify_factory_discreetness(&used, &declared),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        // Sense-key projection admits pure + AmbientRead capabilities.
        let p_name = format!("pure.{pure_cap}");
        let a_name = format!("ambient.{ambient_cap}");
        let ok_partition = PurityPartition {
            used_pure: BTreeSet::from([p_name.clone()]),
            used_impure: BTreeSet::from([a_name.clone()]),
            impurities: BTreeMap::from([(a_name.clone(), ImpurityKind::AmbientRead)]),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L1Pure,
        };
        let projected = sense_key_projection(&ok_partition).unwrap();
        prop_assert!(projected.read_only.contains(&p_name));
        prop_assert!(projected.read_only.contains(&a_name));

        // Any StateWrite or ExternalIo capability in impurities refuses the whole sense-key projection.
        let b_name = format!("bad.{bad_cap}");
        let bad_kind = if is_state_write {
            ImpurityKind::StateWrite
        } else {
            ImpurityKind::ExternalIo
        };
        let bad_partition = PurityPartition {
            used_pure: BTreeSet::from([p_name]),
            used_impure: BTreeSet::from([b_name.clone()]),
            impurities: BTreeMap::from([(b_name.clone(), bad_kind)]),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        let err = sense_key_projection(&bad_partition).unwrap_err();
        prop_assert_eq!(err.capability, b_name);
        prop_assert_eq!(err.kind, bad_kind);
    }

    #[test]
    fn platform_performance_verification_and_sampling_floor(
        key_seed in any::<[u8; 32]>(),
        min_ups in 1u64..1_000_000u64,
        req_ups in 1u64..1_000_000u64,
        samples in 1u32..=20u32,
        floor_samples in 1u32..=20u32,
        window_ms in 10u64..=5_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let base_decl = PlatformDeclaration {
            format_version: PLATFORM_FORMAT_VERSION,
            platform: "perf-test".to_owned(),
            identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch: 1,
            version: ContractVersion { major: 1, minor: 0 },
            issued_at: 100,
            expires_at: None,
            components: vec!["runtime".to_owned()],
            offered_capabilities: vec!["kv.get".to_owned()],
            reserved_extensions: RESERVED_EXTENSIONS.iter().map(|s| (*s).to_owned()).collect(),
        };
        let signed_decl = SignedPlatformDeclaration::sign(base_decl.clone(), &key);

        // Missing evidence stays Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&signed_decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let fixture_digest = "a".repeat(64);
        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: base_decl.digest(),
            guest: "app".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "wasmtime".to_owned(),
            runtime_version: "24.0.0".to_owned(),
            fixture: "entity-iteration-query".to_owned(),
            fixture_version: "1".to_owned(),
            fixture_digest: fixture_digest.clone(),
            entity_count: 100,
            update_count: 1000,
            query_profile: vec!["position.iter".to_owned()],
            component_access: vec!["position:write".to_owned()],
            host_profile: "ci-x86_64".to_owned(),
            cpu_model: "test-cpu".to_owned(),
            cpu_cores: 4,
            memory_bytes: 1024 * 1024 * 1024,
            os_release: "linux-6.12".to_owned(),
            minimum_updates_per_second: min_ups,
            sample_count: samples,
            measurement_window_ms: window_ms,
        };
        let signed_ev = SignedPlatformPerformanceEvidence::sign(evidence, &key);
        prop_assert!(signed_ev.verify_for(&signed_decl).is_ok());

        let status = assess_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "ci-x86_64",
            &fixture_digest,
            req_ups,
        );
        prop_assert_eq!(status.meets_budget(), min_ups >= req_ups);

        // Wrong host profile is refused.
        let wrong_host = assess_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "other-host",
            &fixture_digest,
            req_ups,
        );
        prop_assert!(matches!(
            wrong_host,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
        ), "expected PerformanceBudgetStatus");

        // Sampling floor rejects undersampled evidence with InsufficientPerformanceSampling.
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(floor_samples).unwrap(),
            window_ms: NonZeroU64::new(window_ms).unwrap(),
        };
        let sampled = assess_sampled_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "ci-x86_64",
            &fixture_digest,
            req_ups,
            floor,
        );
        if samples < floor_samples {
            prop_assert!(sampled.is_err());
        } else {
            prop_assert_eq!(sampled.unwrap().meets_budget(), min_ups >= req_ups);
        }
    }
}
