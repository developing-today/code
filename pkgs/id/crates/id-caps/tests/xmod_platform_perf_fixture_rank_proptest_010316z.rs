//! Cross-module property-based tests for `platform_performance`,
//! `platform_performance_fixture`, and `performance_rank`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T01:03:16Z` (`2026-12-23T19:03:16-06:00`).
//!
//! Covers:
//! - `EcsWorkloadFixture::new` validation, `update_operations_per_batch` exact multiplication,
//!   deterministic `digest()` and `run_batch()` execution.
//! - `PlatformPerformanceEvidence` canonical bytes and digest determinism across signing.
//! - `performance_rank::classify` componentwise monotonicity across all four resource dimensions,
//!   and `shield_action` / `shield_decision` trust-tier table invariants.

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
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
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
        0u64..=512_000_000u64,
        0u64..=50_000_000u64,
        0u64..=256_000_000u64,
        0u64..=10_000u64,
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `classify` is monotonically non-improving as any resource dimension increases:
    /// higher resource usage can never earn a strictly better `PerformanceRank`.
    #[test]
    fn performance_rank_classify_is_monotone_in_every_dimension(
        base in arb_measurement(),
        d_mem in 0u64..=64_000_000u64,
        d_fuel in 0u64..=10_000_000u64,
        d_blob in 0u64..=64_000_000u64,
        d_media in 0u64..=1_000u64,
    ) {
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: base.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: base.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: base.blob_download_bytes.saturating_add(d_blob),
            media_complexity: base.media_complexity.saturating_add(d_media),
        };
        let r_base = classify(&base);
        let r_heavy = classify(&heavier);
        prop_assert!(r_base <= r_heavy);
    }

    /// `shield_action` and `shield_decision` obey the exact trust-tier policy table:
    /// `rank <= minimum` always `Show`s; worse ranks degrade/fallback/block by `PetnameTrust`.
    #[test]
    fn shield_decision_matches_exact_trust_policy_table(
        measurement in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&measurement, minimum, trust);
        let expected_rank = classify(&measurement);
        prop_assert_eq!(decision.rank, expected_rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(expected_rank, minimum, trust));

        if expected_rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected_action = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected_action);
        }
    }

    /// `EcsWorkloadFixture` rejects zero counts, computes exact operation products,
    /// and yields deterministic `digest()` and `run_batch()` outputs.
    #[test]
    fn ecs_workload_fixture_validation_and_determinism(
        entity_count in 1u64..=64u64,
        updates_per_batch in 1u64..=16u64,
    ) {
        prop_assert!(EcsWorkloadFixture::new(0, updates_per_batch).is_err());
        prop_assert!(EcsWorkloadFixture::new(entity_count, 0).is_err());

        let Ok(fixture) = EcsWorkloadFixture::new(entity_count, updates_per_batch) else {
            prop_assert!(false, "positive entity/update counts must construct EcsWorkloadFixture");
            return Ok(());
        };
        prop_assert_eq!(fixture.entity_count(), entity_count);
        prop_assert_eq!(fixture.updates_per_batch(), updates_per_batch);
        prop_assert_eq!(
            fixture.update_operations_per_batch(),
            entity_count.saturating_mul(updates_per_batch)
        );
        prop_assert_eq!(fixture.digest(), fixture.digest());

        let Ok(out_a) = fixture.run_batch() else {
            prop_assert!(false, "valid EcsWorkloadFixture::run_batch must succeed");
            return Ok(());
        };
        let Ok(out_b) = fixture.run_batch() else {
            prop_assert!(false, "repeated EcsWorkloadFixture::run_batch must succeed");
            return Ok(());
        };
        prop_assert_eq!(out_a, out_b);
    }

    /// `PlatformPerformanceEvidence` canonical bytes and digest are deterministic and
    /// preserved across `SignedPlatformPerformanceEvidence::sign`.
    #[test]
    fn platform_performance_evidence_canonical_bytes_and_digest_deterministic(
        entity_count in 1u64..=128u64,
        update_count in 1u64..=512u64,
        min_ups in 1u64..=1_000_000u64,
        sample_count in 1u32..=32u32,
        seed in prop::array::uniform32(any::<u8>()),
    ) {
        let Ok(fixture) = EcsWorkloadFixture::new(entity_count, 1) else {
            prop_assert!(false, "positive entity_count must build fixture");
            return Ok(());
        };
        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: "sha256:0000000000000000000000000000000000000000000000000000000000000000".to_owned(),
            guest: "demo-world".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "wasmtime".to_owned(),
            runtime_version: "24.0.0".to_owned(),
            fixture: ECS_WORKLOAD_FIXTURE_ID.to_owned(),
            fixture_version: ECS_WORKLOAD_FIXTURE_VERSION.to_owned(),
            fixture_digest: fixture.digest(),
            entity_count,
            update_count,
            query_profile: vec!["position".to_owned(), "velocity".to_owned()],
            component_access: vec!["position:rw".to_owned(), "velocity:r".to_owned()],
            host_profile: "ci-linux-x86_64".to_owned(),
            cpu_model: "generic-x86_64".to_owned(),
            cpu_cores: 4,
            memory_bytes: 8 * 1024 * 1024 * 1024,
            os_release: "linux-6.x".to_owned(),
            minimum_updates_per_second: min_ups,
            sample_count,
            measurement_window_ms: 1000,
        };

        let bytes_a = evidence.canonical_bytes();
        let bytes_b = evidence.canonical_bytes();
        prop_assert_eq!(bytes_a, bytes_b);

        let digest_a = evidence.digest();
        let digest_b = evidence.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert!(!digest_a.is_empty());

        let key = SigningKey::from_bytes(&seed);
        let signed = SignedPlatformPerformanceEvidence::sign(evidence, &key);
        prop_assert_eq!(signed.evidence.digest(), digest_a);
    }
}

#[test]
fn performance_rank_all_is_strictly_sorted_best_to_worst() {
    for pair in PerformanceRank::ALL.windows(2) {
        assert!(pair[0] < pair[1]);
        assert!(!pair[0].as_str().is_empty());
        assert!(!pair[1].as_str().is_empty());
    }
}
