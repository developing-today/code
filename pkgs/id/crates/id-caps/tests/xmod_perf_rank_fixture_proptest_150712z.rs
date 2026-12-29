//! Cross-module property-based tests for `performance_rank`,
//! `platform_performance`, and `platform_performance_fixture`
//! (`20261224-150712z`, Refs #4403, Refs #25105).

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceStatus, PerformanceLimitDimension, PerformanceSamplingFloor,
    PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence, assess_fixture_update_budget,
    assess_sampled_fixture_update_budget, classify_performance_evidence,
};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_performance_rank_monotonicity_and_shield_action_table(
        mem_a in 0u64..=(5u64 << 30),
        fuel_a in 0u64..=6_000_000u64,
        blob_a in 0u64..=(600u64 << 20),
        media_a in 0u64..=30_000u64,
        mem_delta in 0u64..=(1u64 << 30),
        fuel_delta in 0u64..=500_000u64,
        blob_delta in 0u64..=(64u64 << 20),
        media_delta in 0u64..=5_000u64,
        min_idx in 0usize..5usize,
        trust_idx in 0usize..4usize,
    ) {
        let m_a = PerformanceMeasurement {
            wasm_memory_bytes: mem_a,
            per_tick_fuel: fuel_a,
            blob_download_bytes: blob_a,
            media_complexity: media_a,
        };
        let m_b = PerformanceMeasurement {
            wasm_memory_bytes: mem_a.saturating_add(mem_delta),
            per_tick_fuel: fuel_a.saturating_add(fuel_delta),
            blob_download_bytes: blob_a.saturating_add(blob_delta),
            media_complexity: media_a.saturating_add(media_delta),
        };
        let rank_a = classify(&m_a);
        let rank_b = classify(&m_b);
        // Heavier measurements never improve (lower) the rank.
        prop_assert!(rank_b >= rank_a);

        let minimum = PerformanceRank::ALL[min_idx];
        let trusts = [
            PetnameTrust::Trusted,
            PetnameTrust::Known,
            PetnameTrust::Stranger,
            PetnameTrust::Untrusted,
        ];
        let trust = trusts[trust_idx];
        let decision = shield_decision(&m_a, minimum, trust);
        prop_assert_eq!(decision.rank, rank_a);
        prop_assert_eq!(decision.action, shield_action(rank_a, minimum, trust));

        if rank_a <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }
    }

    #[test]
    fn prop_ecs_fixture_determinism_and_overflow_guards(
        entities in 1u64..=64u64,
        updates in 1u64..=32u64,
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates);
        prop_assert!(fixture.is_ok());
        if let Ok(f) = fixture {
            prop_assert_eq!(f.entity_count(), entities);
            prop_assert_eq!(f.updates_per_batch(), updates);
            prop_assert_eq!(f.update_operations_per_batch(), entities * updates);

            let d1 = f.digest();
            let d2 = f.digest();
            prop_assert_eq!(d1.len(), 64);
            prop_assert_eq!(d1, d2);

            let run1 = f.run_batch();
            let run2 = f.run_batch();
            prop_assert!(run1.is_ok());
            prop_assert_eq!(run1, run2);
        }

        // Zero work and i64::MAX overflow are always refused.
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }

    #[test]
    fn prop_platform_performance_evidence_and_sampling_floor_coherence(
        seed in 1u8..=250u8,
        entities in 1u64..=32u64,
        updates in 1u64..=16u64,
        observed_ups in 1u64..=500_000u64,
        required_ups in 1u64..=500_000u64,
        sample_count in 1u32..=20u32,
        window_ms in 10u64..=5_000u64,
        min_samples in 1u32..=15u32,
        min_window_ms in 10u64..=4_000u64,
    ) {
        let key = key_from_seed(seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(identity, 1, 1_700_000_000),
            &key,
        );
        let fixture_res = EcsWorkloadFixture::new(entities, updates);
        prop_assert!(fixture_res.is_ok());
        let Ok(fixture) = fixture_res else {
            return Ok(());
        };
        let fixture_digest = fixture.digest();

        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: decl.declaration.digest(),
            guest: "ecs-guest".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "wasmtime".to_owned(),
            runtime_version: "28.0.0".to_owned(),
            fixture: ECS_WORKLOAD_FIXTURE_ID.to_owned(),
            fixture_version: ECS_WORKLOAD_FIXTURE_VERSION.to_owned(),
            fixture_digest: fixture_digest.clone(),
            entity_count: entities,
            update_count: fixture.update_operations_per_batch(),
            query_profile: vec!["position".to_owned(), "velocity".to_owned()],
            component_access: vec!["position:rw".to_owned(), "velocity:r".to_owned()],
            host_profile: "ci-x86-64".to_owned(),
            cpu_model: "x86_64-generic".to_owned(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.12".to_owned(),
            minimum_updates_per_second: observed_ups,
            sample_count,
            measurement_window_ms: window_ms,
        };
        let signed = SignedPlatformPerformanceEvidence::sign(evidence, &key);

        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));

        let budget = assess_fixture_update_budget(
            &decl,
            Some(&signed),
            "ci-x86-64",
            &fixture_digest,
            required_ups,
        );
        if observed_ups >= required_ups {
            prop_assert!(budget.meets_budget());
            prop_assert_eq!(
                budget.clone(),
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            prop_assert!(!budget.meets_budget());
            prop_assert_eq!(
                budget.clone(),
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        if let (Some(s_floor), Some(w_floor)) = (
            NonZeroU32::new(min_samples),
            NonZeroU64::new(min_window_ms),
        ) {
            let floor = PerformanceSamplingFloor {
                samples: s_floor,
                window_ms: w_floor,
            };
            let sampled = assess_sampled_fixture_update_budget(
                &decl,
                Some(&signed),
                "ci-x86-64",
                &fixture_digest,
                required_ups,
                floor,
            );
            if sample_count < min_samples || window_ms < min_window_ms {
                prop_assert_eq!(
                    sampled,
                    Err(InsufficientPerformanceSampling {
                        observed_samples: sample_count,
                        observed_window_ms: window_ms,
                    })
                );
            } else {
                prop_assert_eq!(sampled, Ok(budget));
            }
        }
    }
}
