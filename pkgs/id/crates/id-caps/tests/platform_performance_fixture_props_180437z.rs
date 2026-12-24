//! Property-based tests for `id_caps::platform_performance_fixture`.

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, classify_performance_evidence,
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

fn valid_guest() -> GuestRuntimeProfile {
    GuestRuntimeProfile {
        guest: "ecs-fixture-guest".to_string(),
        guest_version: "sha256:fixture-guest-v1".to_string(),
        runtime: "ecs-reference-runtime".to_string(),
        runtime_version: "1.0.0".to_string(),
    }
}

fn valid_host() -> HostProfile {
    HostProfile {
        name: "fleet-linux-fixture".to_string(),
        cpu_model: "reference-cpu".to_string(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_string(),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn zero_entity_or_update_count_is_always_rejected(
        other in 0_u64..=10_000_u64,
        zero_first in any::<bool>(),
    ) {
        let (entities, updates) = if zero_first { (0, other) } else { (other, 0) };
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
    }

    #[test]
    fn overflowing_counts_are_rejected_without_panicking(
        updates in ((i64::MAX as u64) / 17 + 1)..=u64::MAX,
        entities in 1_u64..=1024_u64,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, updates),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }

    #[test]
    fn digest_is_stable_hex_and_distinguishes_distinct_dimensions(
        e1 in 1_u64..=128_u64,
        u1 in 1_u64..=128_u64,
        e2 in 1_u64..=128_u64,
        u2 in 1_u64..=128_u64,
    ) {
        let f1 = EcsWorkloadFixture::new(e1, u1).map_err(|err| TestCaseError::fail(format!("expected: bounded counts are valid, got {err:?}")))?;
        let f1_dup = EcsWorkloadFixture::new(e1, u1).map_err(|err| TestCaseError::fail(format!("expected: bounded counts are valid, got {err:?}")))?;
        let f2 = EcsWorkloadFixture::new(e2, u2).map_err(|err| TestCaseError::fail(format!("expected: bounded counts are valid, got {err:?}")))?;

        let d1 = f1.digest();
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(&d1, &f1_dup.digest());
        if (e1, u1) == (e2, u2) {
            prop_assert_eq!(d1, f2.digest());
        } else {
            prop_assert_ne!(d1, f2.digest());
        }
    }

    #[test]
    fn run_batch_matches_closed_form_checksum_and_operation_count(
        entity_count in 1_u64..=64_u64,
        updates_per_batch in 1_u64..=32_u64,
    ) {
        let fixture = EcsWorkloadFixture::new(entity_count, updates_per_batch)
            .map_err(|err| TestCaseError::fail(format!("expected: small positive counts are valid, got {err:?}")))?;
        prop_assert_eq!(fixture.entity_count(), entity_count);
        prop_assert_eq!(fixture.updates_per_batch(), updates_per_batch);
        prop_assert_eq!(
            fixture.update_operations_per_batch(),
            entity_count * updates_per_batch
        );
        let checksum = fixture.run_batch().map_err(|err| TestCaseError::fail(format!("expected: small fixture runs cleanly, got {err:?}")))?;
        prop_assert_eq!(checksum, expected_checksum(entity_count, updates_per_batch));
    }

    #[test]
    fn measure_signed_evidence_rejects_invalid_window_samples_and_profiles(
        sub_ms_micros in 0_u64..1000_u64,
        blank_len in 0_usize..=4_usize,
        zero_cores in any::<bool>(),
    ) {
        let key = test_key(17);
        let decl = valid_declaration(&key);
        let fixture = EcsWorkloadFixture::new(4, 2).map_err(|err| TestCaseError::fail(format!("expected: valid fixture, got {err:?}")))?;
        let guest = valid_guest();
        let host = valid_host();

        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &host, 0, Duration::from_millis(1)),
            Err(PerformanceFixtureError::ZeroSamples)
        );
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &host,
                1,
                Duration::from_micros(sub_ms_micros),
            ),
            Err(PerformanceFixtureError::WindowTooShort)
        );

        let mut bad_host = host.clone();
        if zero_cores {
            bad_host.cpu_cores = 0;
        } else {
            bad_host.memory_bytes = 0;
        }
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &bad_host,
                1,
                Duration::from_millis(1),
            ),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );

        let mut bad_guest = guest;
        bad_guest.guest = " ".repeat(blank_len);
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &decl,
                &key,
                &bad_guest,
                &host,
                1,
                Duration::from_millis(1),
            ),
            Err(PerformanceFixtureError::InvalidEvidence(
                PerformanceEvidenceRefusal::InvalidField("guest")
            ))
        );
    }

    #[test]
    fn measure_signed_evidence_verifies_and_binds_fixture_metadata(
        entity_count in 1_u64..=8_u64,
        updates_per_batch in 1_u64..=4_u64,
        key_seed in 1_u8..=16_u8,
    ) {
        let key = test_key(key_seed);
        let decl = valid_declaration(&key);
        let fixture = EcsWorkloadFixture::new(entity_count, updates_per_batch)
            .map_err(|err| TestCaseError::fail(format!("expected: small fixture is valid, got {err:?}")))?;
        let signed = fixture
            .measure_signed_evidence(
                &decl,
                &key,
                &valid_guest(),
                &valid_host(),
                1,
                Duration::from_millis(1),
            )
            .map_err(|err| TestCaseError::fail(format!("expected: valid measurement produces verified signed evidence, got {err:?}")))?;

        prop_assert_eq!(signed.evidence.fixture.as_str(), ECS_WORKLOAD_FIXTURE_ID);
        prop_assert_eq!(
            signed.evidence.fixture_version.as_str(),
            ECS_WORKLOAD_FIXTURE_VERSION
        );
        prop_assert_eq!(signed.evidence.fixture_digest.clone(), fixture.digest());
        prop_assert_eq!(signed.evidence.entity_count, entity_count);
        prop_assert_eq!(
            signed.evidence.update_count,
            fixture.update_operations_per_batch()
        );
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );
    }
}
