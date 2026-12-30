//! Cross-module property-based tests for `platform_performance`, `performance_rank`,
//! and `platform_performance_fixture`.
//!
//! Run 53 (`20261224-095852z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence,
};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop::sample::select(PerformanceRank::ALL.to_vec())
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        0u64..=(6u64 << 30),
        0u64..=8_000_000u64,
        0u64..=(700u64 << 20),
        0u64..=40_000u64,
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

fn sample_evidence(
    fixture: &EcsWorkloadFixture,
    host_profile: String,
    min_ups: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: "a".repeat(64),
        guest: "ecs-bench".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "30.0.0".to_owned(),
        fixture: ECS_WORKLOAD_FIXTURE_ID.to_owned(),
        fixture_version: ECS_WORKLOAD_FIXTURE_VERSION.to_owned(),
        fixture_digest: fixture.digest(),
        entity_count: fixture.entity_count(),
        update_count: fixture.update_operations_per_batch(),
        query_profile: vec!["position+velocity".to_owned()],
        component_access: vec!["position:rw".to_owned(), "velocity:r".to_owned()],
        host_profile,
        cpu_model: "generic-x86_64".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 << 30,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count: 5,
        measurement_window_ms: 250,
    }
}

proptest! {
    #[test]
    fn prop_performance_rank_monotone_and_worst_dimension_dominates(
        m in arb_measurement(),
        d_mem in 0u64..=(1u64 << 28),
        d_fuel in 0u64..=500_000u64,
        d_blob in 0u64..=(32u64 << 20),
        d_media in 0u64..=4_000u64,
    ) {
        // PerformanceRank::ALL is strictly ascending.
        for pair in PerformanceRank::ALL.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let base_rank = classify(&m);

        // Worst single dimension equals full classification.
        let r_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: m.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: m.blob_download_bytes,
            media_complexity: 0,
        });
        let r_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: m.media_complexity,
        });
        let worst = [r_mem, r_fuel, r_blob, r_media]
            .into_iter()
            .max()
            .unwrap_or(PerformanceRank::Excellent);
        prop_assert_eq!(base_rank, worst);

        // Increasing any dimension never improves (lowers) the rank.
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: m.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: m.blob_download_bytes.saturating_add(d_blob),
            media_complexity: m.media_complexity.saturating_add(d_media),
        };
        prop_assert!(classify(&heavier) >= base_rank);
    }

    #[test]
    fn prop_shield_action_and_decision_trust_ladder(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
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
    fn prop_ecs_workload_fixture_bounds_digest_and_deterministic_batch(
        entities in 1u64..=64u64,
        updates in 1u64..=32u64,
    ) {
        // Zero counts are always refused.
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entities, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let f1 = EcsWorkloadFixture::new(entities, updates).expect("valid fixture");
        prop_assert_eq!(f1.entity_count(), entities);
        prop_assert_eq!(f1.updates_per_batch(), updates);
        prop_assert_eq!(f1.update_operations_per_batch(), entities * updates);

        let d1 = f1.digest();
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert_eq!(&d1, &f1.digest());

        let f2 = EcsWorkloadFixture::new(entities + 1, updates).expect("neighbor fixture");
        prop_assert_ne!(d1, f2.digest());

        let r1 = f1.run_batch().expect("small batch runs");
        let r2 = f1.run_batch().expect("repeat batch runs");
        prop_assert_eq!(r1, r2);
    }

    #[test]
    fn prop_platform_performance_evidence_canonical_bytes_and_digest_sensitive(
        entities in 1u64..=32u64,
        updates in 1u64..=16u64,
        min_ups in 1u64..=10_000_000u64,
        host_suffix in "[a-z0-9]{1,8}",
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates).expect("valid fixture");
        let e1 = sample_evidence(&fixture, format!("host-{host_suffix}"), min_ups);
        let e2 = sample_evidence(&fixture, format!("host-{host_suffix}"), min_ups.saturating_add(1));

        prop_assert_eq!(e1.canonical_bytes(), e1.canonical_bytes());
        prop_assert_eq!(e1.digest().len(), 64);
        if min_ups < u64::MAX {
            prop_assert_ne!(e1.canonical_bytes(), e2.canonical_bytes());
            prop_assert_ne!(e1.digest(), e2.digest());
        }
    }

    #[test]
    fn prop_xmod_signed_evidence_and_shield_rank_alignment(
        entities in 1u64..=32u64,
        updates in 1u64..=16u64,
        min_ups in 1u64..=1_000_000u64,
        secret_seed in prop::array::uniform32(any::<u8>()),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates).expect("valid fixture");
        let evidence = sample_evidence(&fixture, "laptop-dev".to_owned(), min_ups);
        let key = SigningKey::from_bytes(&secret_seed);
        let signed1 = SignedPlatformPerformanceEvidence::sign(evidence.clone(), &key);
        let signed2 = SignedPlatformPerformanceEvidence::sign(evidence.clone(), &key);
        prop_assert_eq!(signed1.evidence.digest(), evidence.digest());
        prop_assert_eq!(signed1.signature, signed2.signature);

        // Map fixture workload size to a static PerformanceMeasurement and verify shield determinism.
        let m = PerformanceMeasurement {
            wasm_memory_bytes: entities * 1024,
            per_tick_fuel: fixture.update_operations_per_batch() * 100,
            blob_download_bytes: 512 * 1024,
            media_complexity: updates * 10,
        };
        let d1 = shield_decision(&m, minimum, trust);
        let d2 = shield_decision(&m, minimum, trust);
        prop_assert_eq!(d1, d2);
    }
}
