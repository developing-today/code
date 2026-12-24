//! Cross-module property-based audit tests for `conformance_kit`,
//! `platform_performance`, and `platform_performance_fixture`.
//!
//! Covers:
//! 1. `run_core_conformance_kit` determinism, suite partition conservation, and
//!    `passes_exact_cases` permutation invariance.
//! 2. `EcsWorkloadFixture` zero-work/overflow guards, digest determinism, and
//!    deterministic batch checksums.
//! 3. `SignedPlatformPerformanceEvidence` signing/verification bound to
//!    `SignedPlatformDeclaration` and tamper rejection.
//! 4. `assess_update_budget` and `assess_fixture_update_budget` monotonicity
//!    and host/fixture mismatch refusals.
//! 5. `assess_sampled_fixture_update_budget` `PerformanceSamplingFloor` gating.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn signing_key_from_seed(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte.max(1); 32])
}

fn make_signed_decl(
    seed_byte: u8,
    use_roc_world: bool,
    epoch: u64,
    issued_at: u64,
) -> (SigningKey, SignedPlatformDeclaration) {
    let key = signing_key_from_seed(seed_byte);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = if use_roc_world {
        roc_world_platform_declaration(identity, epoch, issued_at)
    } else {
        gemini_platform_declaration(identity, epoch, issued_at)
    };
    let signed = SignedPlatformDeclaration::sign(decl, &key);
    (key, signed)
}

fn make_valid_evidence(
    signed_decl: &SignedPlatformDeclaration,
    fixture: &EcsWorkloadFixture,
    host_profile: &str,
    min_ups: u64,
    sample_count: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: signed_decl.declaration.digest(),
        guest: "xmod-guest".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "28.0.0".to_owned(),
        fixture: ECS_WORKLOAD_FIXTURE_ID.to_owned(),
        fixture_version: ECS_WORKLOAD_FIXTURE_VERSION.to_owned(),
        fixture_digest: fixture.digest(),
        entity_count: fixture.entity_count(),
        update_count: fixture.update_operations_per_batch(),
        query_profile: vec!["entity.position".to_owned(), "entity.velocity".to_owned()],
        component_access: vec!["position:rw".to_owned(), "velocity:r".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "xmod-cpu".to_owned(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count,
        measurement_window_ms: window_ms,
    }
}

proptest! {
    #[test]
    fn conformance_kit_deterministic_and_exact_case_partition(
        seed_byte in 1u8..=250u8,
        use_roc_world in any::<bool>(),
        epoch in 1u64..10_000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let (_key, signed) = make_signed_decl(seed_byte, use_roc_world, epoch, issued_at);
        let report_a = run_core_conformance_kit(&signed.declaration, &PROVIDER_REGISTRY);
        let report_b = run_core_conformance_kit(&signed.declaration, &PROVIDER_REGISTRY);

        prop_assert_eq!(&report_a, &report_b);
        prop_assert!(report_a.all_passed());
        prop_assert_eq!(report_a.failed, 0);
        prop_assert_eq!(report_a.passed, report_a.total);
        prop_assert_eq!(report_a.results.len(), report_a.total);

        let suite_sum = report_a.by_suite(ConformanceSuite::DeclarationMatrix).len()
            + report_a.by_suite(ConformanceSuite::C1CapabilityHonesty).len()
            + report_a.by_suite(ConformanceSuite::C3SpecializationHonesty).len()
            + report_a.by_suite(ConformanceSuite::C4PreflightExpressionOracle).len();
        prop_assert_eq!(suite_sum, report_a.total);

        let mut expected: Vec<(ConformanceSuite, &str)> = report_a
            .results
            .iter()
            .map(|r| (r.suite, r.id.as_str()))
            .collect();
        prop_assert!(report_a.passes_exact_cases(&expected));
        expected.reverse();
        prop_assert!(report_a.passes_exact_cases(&expected));
        expected.pop();
        prop_assert!(!report_a.passes_exact_cases(&expected));
    }

    #[test]
    fn ecs_fixture_bounds_digest_and_deterministic_batch(
        entities in 1u64..=64u64,
        updates in 1u64..=32u64,
    ) {
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entities, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = EcsWorkloadFixture::new(entities, updates).unwrap();
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit()));

        let c1 = fixture.run_batch().unwrap();
        let c2 = fixture.run_batch().unwrap();
        prop_assert_eq!(c1, c2);
        prop_assert!(c1 > 0);
    }

    #[test]
    fn signed_performance_evidence_binding_and_tamper_rejection(
        seed_byte in 1u8..=250u8,
        entities in 1u64..=16u64,
        updates in 1u64..=8u64,
        min_ups in 1u64..=1_000_000u64,
        tamper_byte in 0usize..64usize,
    ) {
        let (key, signed_decl) = make_signed_decl(seed_byte, false, 1, 1_750_000_000);
        let fixture = EcsWorkloadFixture::new(entities, updates).unwrap();

        prop_assert_eq!(
            classify_performance_evidence(&signed_decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = make_valid_evidence(&signed_decl, &fixture, "linux-x86_64-dev", min_ups, 5, 100);
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert_eq!(
            classify_performance_evidence(&signed_decl, Some(&signed_ev)),
            Ok(PerformanceEvidenceStatus::Verified(&signed_ev.evidence))
        );

        let mut bad_sig = signed_ev.clone();
        bad_sig.signature[tamper_byte] ^= 0x01;
        prop_assert_eq!(
            classify_performance_evidence(&signed_decl, Some(&bad_sig)),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        let mut bad_ups = signed_ev;
        bad_ups.evidence.minimum_updates_per_second = min_ups.wrapping_add(1).max(1);
        if bad_ups.evidence.minimum_updates_per_second != min_ups {
            prop_assert_eq!(
                classify_performance_evidence(&signed_decl, Some(&bad_ups)),
                Err(PerformanceEvidenceRefusal::BadSignature)
            );
        }
    }

    #[test]
    fn update_and_fixture_budget_monotonicity_and_refusals(
        seed_byte in 1u8..=250u8,
        observed_ups in 1u64..=100_000u64,
        required_ups in 1u64..=100_000u64,
    ) {
        let (key, signed_decl) = make_signed_decl(seed_byte, true, 2, 1_750_000_100);
        let fixture = EcsWorkloadFixture::new(8, 4).unwrap();
        let other_fixture = EcsWorkloadFixture::new(9, 4).unwrap();
        let host = "fleet-arm64-ci";

        let ev = make_valid_evidence(&signed_decl, &fixture, host, observed_ups, 3, 250);
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);

        // Zero required throughput is always refused.
        prop_assert_eq!(
            assess_update_budget(&signed_decl, Some(&signed_ev), host, 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        // Absent evidence remains Unknown.
        prop_assert_eq!(
            assess_fixture_update_budget(&signed_decl, None, host, &fixture.digest(), required_ups),
            PerformanceBudgetStatus::Unknown
        );

        // Matching host and fixture agrees with observed >= required.
        let status = assess_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            host,
            &fixture.digest(),
            required_ups,
        );
        if observed_ups >= required_ups {
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        // Different fixture digest is refused with FixtureDigestMismatch.
        prop_assert_eq!(
            assess_fixture_update_budget(
                &signed_decl,
                Some(&signed_ev),
                host,
                &other_fixture.digest(),
                required_ups,
            ),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: other_fixture.digest(),
                observed: fixture.digest(),
            })
        );
    }

    #[test]
    fn sampled_fixture_budget_enforces_sampling_floor(
        observed_samples in 1u32..=20u32,
        floor_samples in 1u32..=20u32,
        observed_window_ms in 1u64..=2_000u64,
        floor_window_ms in 1u64..=2_000u64,
    ) {
        let (key, signed_decl) = make_signed_decl(42, false, 3, 1_750_000_200);
        let fixture = EcsWorkloadFixture::new(4, 4).unwrap();
        let host = "workstation-x86_64";

        let ev = make_valid_evidence(
            &signed_decl,
            &fixture,
            host,
            10_000,
            observed_samples,
            observed_window_ms,
        );
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(floor_samples).unwrap(),
            window_ms: NonZeroU64::new(floor_window_ms).unwrap(),
        };

        let result = assess_sampled_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            host,
            &fixture.digest(),
            5_000,
            floor,
        );
        if observed_samples < floor_samples || observed_window_ms < floor_window_ms {
            prop_assert_eq!(
                result,
                Err(InsufficientPerformanceSampling {
                    observed_samples,
                    observed_window_ms,
                })
            );
        } else {
            prop_assert!(result.is_ok());
            prop_assert!(result.unwrap().meets_budget());
        }
    }
}
