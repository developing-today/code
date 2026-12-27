//! Cross-module property-based tests for `id_caps::platform_performance_fixture`
//! and `id_caps::platform_performance`.
//!
//! Verifies deterministic ECS workload fixture digests and checksums, end-to-end
//! signed evidence generation and verification, budget classification thresholds,
//! sampling-floor enforcement, and fail-closed refusal invariants.
//!
//! Refs #4403, #25105.

use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PerformanceLimitDimension, PerformanceSamplingFloor,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget,
    classify_performance_evidence,
};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture, GuestRuntimeProfile,
    HostProfile, PerformanceFixtureError,
};
use proptest::prelude::*;

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn valid_declaration(key: &SigningKey) -> SignedPlatformDeclaration {
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            2,
            1_700_000_001,
        ),
        key,
    )
}

fn valid_guest(suffix: &str) -> GuestRuntimeProfile {
    GuestRuntimeProfile {
        guest: format!("ecs-guest-{suffix}"),
        guest_version: "sha256:fixture-guest-v1".to_owned(),
        runtime: "ecs-reference-runtime".to_owned(),
        runtime_version: "1.0.0".to_owned(),
    }
}

fn valid_host(profile_name: &str) -> HostProfile {
    HostProfile {
        name: profile_name.to_owned(),
        cpu_model: "reference-cpu".to_owned(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
    }
}

fn expected_checksum(entity_count: u64, updates_per_batch: u64) -> u64 {
    let mut sum = 0_u64;
    for id in 0..entity_count {
        let velocity = (id % 17) + 1;
        let final_pos = id + updates_per_batch * velocity;
        sum = sum.wrapping_add(final_pos);
    }
    sum
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn fixture_digest_and_batch_checksum_are_deterministic_and_injective(
        entities in 1_u64..=64_u64,
        updates in 1_u64..=32_u64,
    ) {
        let Ok(fixture) = EcsWorkloadFixture::new(entities, updates) else {
            return Err(TestCaseError::fail("valid counts must construct EcsWorkloadFixture"));
        };
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        let digest_a = fixture.digest();
        let digest_b = fixture.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(digest_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Perturbing either dimension must produce a distinct fixture digest.
        let Ok(other) = EcsWorkloadFixture::new(entities + 1, updates) else {
            return Err(TestCaseError::fail("perturbed counts must construct EcsWorkloadFixture"));
        };
        prop_assert_ne!(digest_a, other.digest());

        let Ok(checksum) = fixture.run_batch() else {
            return Err(TestCaseError::fail("run_batch must succeed for small counts"));
        };
        prop_assert_eq!(checksum, expected_checksum(entities, updates));
    }

    #[test]
    fn measured_signed_evidence_verifies_and_classifies_budget_and_sampling_floor(
        key_seed in 1_u8..=250_u8,
        entities in 1_u64..=16_u64,
        updates in 1_u64..=8_u64,
        profile_suffix in "[a-z0-9]{1,8}",
    ) {
        let key = test_key(key_seed);
        let decl = valid_declaration(&key);
        let host_name = format!("host-{profile_suffix}");
        let guest = valid_guest(&profile_suffix);
        let host = valid_host(&host_name);

        let Ok(fixture) = EcsWorkloadFixture::new(entities, updates) else {
            return Err(TestCaseError::fail("fixture construction failed"));
        };
        let Ok(signed) = fixture.measure_signed_evidence(
            &decl,
            &key,
            &guest,
            &host,
            1,
            Duration::from_millis(1),
        ) else {
            return Err(TestCaseError::fail("measure_signed_evidence should succeed"));
        };

        prop_assert_eq!(signed.evidence.format_version, PERFORMANCE_EVIDENCE_FORMAT_VERSION);
        prop_assert_eq!(signed.evidence.fixture.as_str(), ECS_WORKLOAD_FIXTURE_ID);
        prop_assert_eq!(signed.evidence.fixture_version.as_str(), ECS_WORKLOAD_FIXTURE_VERSION);
        let fixture_digest = fixture.digest();
        prop_assert_eq!(signed.evidence.fixture_digest.as_str(), fixture_digest.as_str());
        prop_assert_eq!(signed.evidence.entity_count, entities);
        prop_assert_eq!(signed.evidence.update_count, entities * updates);
        prop_assert_eq!(signed.evidence.sample_count, 1);
        prop_assert_eq!(signed.evidence.measurement_window_ms, 1);

        prop_assert!(signed.verify_for(&decl).is_ok());
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );

        let observed = signed.evidence.minimum_updates_per_second;
        let digest = fixture.digest();

        // Exact observed throughput meets budget.
        let meets = assess_fixture_update_budget(&decl, Some(&signed), &host_name, &digest, observed);
        prop_assert!(meets.meets_budget());
        prop_assert_eq!(
            meets,
            PerformanceBudgetStatus::MeetsBudget {
                required_updates_per_second: observed,
                observed_updates_per_second: observed,
            }
        );

        // Above observed throughput is classified as BelowBudget on UpdateThroughput.
        if observed < u64::MAX {
            let below = assess_fixture_update_budget(
                &decl,
                Some(&signed),
                &host_name,
                &digest,
                observed + 1,
            );
            prop_assert!(!below.meets_budget());
            prop_assert_eq!(
                below,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: observed + 1,
                    observed_updates_per_second: observed,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        // Sampling floor satisfied at (1, 1ms) and refused when stricter.
        let Some(one_u32) = NonZeroU32::new(1) else {
            return Err(TestCaseError::fail("1 is non-zero"));
        };
        let Some(two_u32) = NonZeroU32::new(2) else {
            return Err(TestCaseError::fail("2 is non-zero"));
        };
        let Some(one_u64) = NonZeroU64::new(1) else {
            return Err(TestCaseError::fail("1 is non-zero"));
        };
        let Some(ten_u64) = NonZeroU64::new(10) else {
            return Err(TestCaseError::fail("10 is non-zero"));
        };

        let ok_floor = PerformanceSamplingFloor {
            samples: one_u32,
            window_ms: one_u64,
        };
        let sampled_ok = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_name,
            &digest,
            observed,
            ok_floor,
        );
        prop_assert!(matches!(sampled_ok, Ok(PerformanceBudgetStatus::MeetsBudget { .. })), "expected MeetsBudget");

        let strict_samples_floor = PerformanceSamplingFloor {
            samples: two_u32,
            window_ms: one_u64,
        };
        let sampled_err = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_name,
            &digest,
            observed,
            strict_samples_floor,
        );
        prop_assert!(sampled_err.is_err());

        let strict_window_floor = PerformanceSamplingFloor {
            samples: one_u32,
            window_ms: ten_u64,
        };
        let window_err = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_name,
            &digest,
            observed,
            strict_window_floor,
        );
        prop_assert!(window_err.is_err());
    }

    #[test]
    fn fixture_and_evidence_rejection_paths_fail_closed(
        key_seed in 1_u8..=250_u8,
        bad_digest in "[g-z]{8,32}",
    ) {
        let key = test_key(key_seed);
        let decl = valid_declaration(&key);
        let guest = valid_guest("rej");
        let host = valid_host("host-rej");

        prop_assert_eq!(EcsWorkloadFixture::new(0, 4), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(4, 0), Err(PerformanceFixtureError::ZeroWork));

        let Ok(fixture) = EcsWorkloadFixture::new(4, 2) else {
            return Err(TestCaseError::fail("valid fixture failed"));
        };
        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &host, 0, Duration::from_millis(1)),
            Err(PerformanceFixtureError::ZeroSamples)
        );
        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &host, 1, Duration::from_micros(500)),
            Err(PerformanceFixtureError::WindowTooShort)
        );

        let mut bad_host = host.clone();
        bad_host.cpu_cores = 0;
        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &bad_host, 1, Duration::from_millis(1)),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );

        let Ok(mut signed) = fixture.measure_signed_evidence(
            &decl,
            &key,
            &guest,
            &host,
            1,
            Duration::from_millis(1),
        ) else {
            return Err(TestCaseError::fail("valid measurement failed"));
        };
        let digest = fixture.digest();

        // Malformed expected_fixture_digest and zero required throughput fail closed.
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "host-rej", &bad_digest, 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
                "expected_fixture_digest"
            ))
        );
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "host-rej", &digest, 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        // Mismatched host profile fails closed.
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "other-host", &digest, 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: "other-host".to_owned(),
                observed: "host-rej".to_owned(),
            })
        );

        // Mismatched fixture digest fails closed.
        let Ok(other_fixture) = EcsWorkloadFixture::new(5, 2) else {
            return Err(TestCaseError::fail("other fixture failed"));
        };
        let other_digest = other_fixture.digest();
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "host-rej", &other_digest, 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: other_digest,
                observed: digest.clone(),
            })
        );

        // Tampering with signature bytes fails closed with BadSignature.
        signed.signature[0] ^= 0xff;
        prop_assert_eq!(
            signed.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "host-rej", &digest, 1),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BadSignature)
        );
    }
}
