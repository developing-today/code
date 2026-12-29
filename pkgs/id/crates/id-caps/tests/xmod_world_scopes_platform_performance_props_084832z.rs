//! Cross-module property-based tests for `world_scopes` and `platform_performance`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T08:48:32Z
//! - Run timestamp (America/Chicago): 2026-12-27T02:48:32-06:00
//! - Randomization seed: Gemini|2026-12-27T08:48:32Z|2026-12-27T02:48:32-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PerformanceLimitDimension, PerformanceSamplingFloor,
    PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence, assess_fixture_update_budget,
    assess_sampled_fixture_update_budget, assess_update_budget, classify_performance_evidence,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_declaration(seed: [u8; 32]) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&seed);
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        &key,
    );
    (key, decl)
}

fn make_evidence(
    decl: &SignedPlatformDeclaration,
    host_profile: &str,
    fixture_digest: String,
    minimum_updates_per_second: u64,
    sample_count: u32,
    measurement_window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-prop".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-query-bench".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["a.iter".to_owned(), "b.get".to_owned()],
        component_access: vec!["a:read".to_owned(), "b:read".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "PropCPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second,
        sample_count,
        measurement_window_ms,
    }
}

proptest! {
    #[test]
    fn world_scopes_boolean_algebra_attenuation_and_names_roundtrip(
        raw_a in any::<u8>(),
        raw_b in any::<u8>(),
    ) {
        let recognized = WorldScopes::all_recognized().bits();
        let opt_a = WorldScopes::from_bits(raw_a);
        prop_assert_eq!(opt_a.is_some(), (raw_a & !recognized) == 0);

        let a = WorldScopes::from_bits(raw_a & recognized).unwrap();
        let b = WorldScopes::from_bits(raw_b & recognized).unwrap();

        // Lattice and difference laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.difference(b).intersect(b), WorldScopes::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // `implied()` is idempotent and adds HISTORY iff CHAT is set.
        prop_assert_eq!(a.implied().implied(), a.implied());
        prop_assert_eq!(a.implied().contains(WorldScopes::HISTORY), a.reads_chat());

        // Attenuation requires DELEGATE on grantor, JOIN on requested, and implied containment.
        let expected_attenuate = a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b);
        prop_assert_eq!(a.attenuate(b).is_some(), expected_attenuate);

        // Names round-trip losslessly.
        let roundtrip = WorldScopes::from_names(a.names());
        prop_assert_eq!(roundtrip, Some(a));

        // Admin authority matches builder || moderator.
        prop_assert_eq!(a.has_admin_authority(), a.is_builder() || a.is_moderator());
    }

    #[test]
    fn world_scopes_all_roles_parse_and_reject_unknown_role(
        unknown in "unknown_[a-z]{3,10}",
    ) {
        for role in WorldScopes::ROLES {
            let parsed = WorldScopes::from_role(role);
            prop_assert!(parsed.is_some());
            if let Some(s) = parsed {
                prop_assert!(s.contains(WorldScopes::JOIN));
            }
        }
        prop_assert_eq!(WorldScopes::from_role(&unknown), None);
    }

    #[test]
    fn platform_performance_budget_and_sampling_floor_invariants(
        seed in any::<[u8; 32]>(),
        required in 1_u64..100_000_u64,
        observed in 1_u64..100_000_u64,
        samples in 1_u32..20_u32,
        floor_samples in 1_u32..20_u32,
        window_ms in 100_u64..5_000_u64,
        floor_window_ms in 100_u64..5_000_u64,
    ) {
        let (key, decl) = make_declaration(seed);
        let digest = "b".repeat(64);
        let host = "runner-prop-x86_64";

        // Absent evidence is Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            assess_update_budget(&decl, None, host, required),
            PerformanceBudgetStatus::Unknown
        );

        let ev = make_evidence(&decl, host, digest.clone(), observed, samples, window_ms);
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ), "expected Ok(PerformanceEvidenceStatus::Verified)");

        // Update budget threshold check.
        let status = assess_fixture_update_budget(&decl, Some(&signed), host, &digest, required);
        prop_assert_eq!(status.meets_budget(), observed >= required);
        if observed < required {
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required,
                    observed_updates_per_second: observed,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
            prop_assert_eq!(
                PerformanceLimitDimension::UpdateThroughput.as_str(),
                "update_throughput"
            );
        }

        // Mismatched host profile or fixture digest is refused.
        prop_assert!(matches!(
            assess_update_budget(&decl, Some(&signed), "other-host-profile", required),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
        ), "expected PerformanceBudgetStatus::Refused");
        let other_digest = "c".repeat(64);
        prop_assert!(matches!(
            assess_fixture_update_budget(&decl, Some(&signed), host, &other_digest, required),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch { .. })
        ), "expected PerformanceBudgetStatus::Refused");

        // Sampling floor enforcement.
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(floor_samples).unwrap(),
            window_ms: NonZeroU64::new(floor_window_ms).unwrap(),
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            host,
            &digest,
            required,
            floor,
        );
        let insufficient = samples < floor_samples || window_ms < floor_window_ms;
        prop_assert_eq!(sampled.is_err(), insufficient);
    }

    #[test]
    fn cross_module_scope_role_and_performance_digest_sensitivity(
        seed in any::<[u8; 32]>(),
        rate_a in 1_u64..50_000_u64,
        delta in 1_u64..10_000_u64,
    ) {
        let (_key, decl) = make_declaration(seed);
        let digest = "d".repeat(64);
        let ev_a = make_evidence(&decl, "runner-a", digest.clone(), rate_a, 5, 1_000);
        let ev_b = make_evidence(&decl, "runner-a", digest, rate_a + delta, 5, 1_000);

        let hex_a = ev_a.digest();
        let hex_b = ev_b.digest();
        prop_assert_eq!(hex_a.len(), 64);
        prop_assert_eq!(hex_a.clone(), ev_a.digest());
        prop_assert_ne!(hex_a, hex_b);

        // Builder/moderator roles carry admin authority while spectator/player/guest do not.
        prop_assert!(WorldScopes::from_role("builder").unwrap().has_admin_authority());
        prop_assert!(WorldScopes::from_role("moderator").unwrap().has_admin_authority());
        prop_assert!(!WorldScopes::from_role("guest").unwrap().has_admin_authority());
    }
}
