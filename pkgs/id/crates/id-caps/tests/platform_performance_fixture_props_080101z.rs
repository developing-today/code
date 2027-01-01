//! Property-based tests for `id_caps::platform_performance_fixture` (Run 080101z).
//!
//! Covers `EcsWorkloadFixture::new` zero/overflow rejection bounds, deterministic
//! collision-resistant SHA-256 fixture digests, closed-form `run_batch` checksum
//! verification, and `measure_signed_evidence` input-validation refusal paths.

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::PerformanceEvidenceRefusal;
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use proptest::prelude::*;

fn test_key() -> SigningKey {
    SigningKey::from_bytes(&[17_u8; 32])
}

fn test_declaration(key: &SigningKey) -> SignedPlatformDeclaration {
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
        guest: String::from("ecs-prop-guest"),
        guest_version: String::from("sha256:prop-v1"),
        runtime: String::from("ecs-ref-runtime"),
        runtime_version: String::from("1.0.0"),
    }
}

fn valid_host() -> HostProfile {
    HostProfile {
        name: String::from("prop-linux-host"),
        cpu_model: String::from("prop-cpu"),
        cpu_cores: 4,
        memory_bytes: 4 * 1024 * 1024 * 1024,
        os_release: String::from("linux-6.1"),
    }
}

proptest! {
    #[test]
    fn fixture_new_rejects_zero_and_overflow_counts(
        nonzero in 1u64..=10_000,
        huge_updates in ((i64::MAX as u64) / 17 + 1)..=u64::MAX,
        huge_entities in ((i64::MAX as u64) + 1)..=u64::MAX,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, nonzero),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(nonzero, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, huge_updates),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(huge_entities, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }

    #[test]
    fn fixture_digest_is_64_lowercase_hex_and_distinguishes_counts(
        e1 in 1u64..=50_000,
        u1 in 1u64..=50_000,
        e2 in 1u64..=50_000,
        u2 in 1u64..=50_000,
    ) {
        let f1_res = EcsWorkloadFixture::new(e1, u1);
        let f2_res = EcsWorkloadFixture::new(e2, u2);
        prop_assert!(f1_res.is_ok());
        prop_assert!(f2_res.is_ok());

        if let (Ok(f1), Ok(f2)) = (f1_res, f2_res) {
            prop_assert_eq!(f1.entity_count(), e1);
            prop_assert_eq!(f1.updates_per_batch(), u1);
            prop_assert_eq!(f1.update_operations_per_batch(), e1 * u1);

            let d1 = f1.digest();
            let d2 = f2.digest();
            prop_assert_eq!(d1.len(), 64);
            prop_assert!(d1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
            prop_assert_eq!(d1 == d2, (e1, u1) == (e2, u2));
        }
    }

    #[test]
    fn run_batch_matches_closed_form_checksum_and_is_repeatable(
        entities in 1u64..=64,
        updates in 1u64..=64,
    ) {
        let fixture_res = EcsWorkloadFixture::new(entities, updates);
        prop_assert!(fixture_res.is_ok());
        if let Ok(fixture) = fixture_res {
            let run1 = fixture.run_batch();
            let run2 = fixture.run_batch();
            prop_assert_eq!(&run1, &run2);

            let mut expected = 0_u64;
            for id in 0..entities {
                let vel = (id % 17) + 1;
                let final_pos = id + updates * vel;
                expected = expected.wrapping_add(final_pos);
            }
            prop_assert_eq!(run1, Ok(expected));
        }
    }

    #[test]
    fn measure_signed_evidence_rejects_invalid_window_samples_and_profiles(
        sub_ms_micros in 0u64..1000,
        blank_spaces in "[ \t]{0,8}",
        bad_field_idx in 0usize..7,
    ) {
        let key = test_key();
        let decl = test_declaration(&key);
        let guest = valid_guest();
        let host = valid_host();

        let fixture_res = EcsWorkloadFixture::new(4, 4);
        prop_assert!(fixture_res.is_ok());
        if let Ok(fixture) = fixture_res {
            // Zero samples rejected.
            let zero_samples = fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &host,
                0,
                Duration::from_millis(1),
            );
            prop_assert_eq!(zero_samples, Err(PerformanceFixtureError::ZeroSamples));

            // Sub-millisecond window rejected.
            let short_win = fixture.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &host,
                1,
                Duration::from_micros(sub_ms_micros),
            );
            prop_assert_eq!(short_win, Err(PerformanceFixtureError::WindowTooShort));

            // Zero CPU cores or memory rejected.
            let mut zero_cores = host.clone();
            zero_cores.cpu_cores = 0;
            prop_assert_eq!(
                fixture.measure_signed_evidence(
                    &decl,
                    &key,
                    &guest,
                    &zero_cores,
                    1,
                    Duration::from_millis(1),
                ),
                Err(PerformanceFixtureError::InvalidHostProfile)
            );

            let mut zero_mem = host.clone();
            zero_mem.memory_bytes = 0;
            prop_assert_eq!(
                fixture.measure_signed_evidence(
                    &decl,
                    &key,
                    &guest,
                    &zero_mem,
                    1,
                    Duration::from_millis(1),
                ),
                Err(PerformanceFixtureError::InvalidHostProfile)
            );

            // Blank/whitespace required text field rejected with exact field name.
            let mut g = guest;
            let mut h = host;
            let expected_field = match bad_field_idx {
                0 => {
                    g.guest = blank_spaces;
                    "guest"
                }
                1 => {
                    g.guest_version = blank_spaces;
                    "guest_version"
                }
                2 => {
                    g.runtime = blank_spaces;
                    "runtime"
                }
                3 => {
                    g.runtime_version = blank_spaces;
                    "runtime_version"
                }
                4 => {
                    h.name = blank_spaces;
                    "host_profile"
                }
                5 => {
                    h.cpu_model = blank_spaces;
                    "cpu_model"
                }
                _ => {
                    h.os_release = blank_spaces;
                    "os_release"
                }
            };
            let text_res = fixture.measure_signed_evidence(
                &decl,
                &key,
                &g,
                &h,
                1,
                Duration::from_millis(1),
            );
            prop_assert_eq!(
                text_res,
                Err(PerformanceFixtureError::InvalidEvidence(
                    PerformanceEvidenceRefusal::InvalidField(expected_field)
                ))
            );
        }
    }
}
