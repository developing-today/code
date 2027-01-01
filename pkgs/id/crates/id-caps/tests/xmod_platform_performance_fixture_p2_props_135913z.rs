//! Property-based tests for `id_caps::platform_performance_fixture`.
//!
//! Covers `EcsWorkloadFixture::new` zero-work and overflow boundaries,
//! `digest` determinism and input sensitivity, `run_batch` closed-form checksum
//! equivalence, and `measure_signed_evidence` refusal paths (invalid base
//! declaration, zero samples, short/overflowing window, blank guest/host text,
//! and zero host cores/memory).

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::PerformanceEvidenceRefusal;
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use proptest::prelude::*;

fn signed_declaration(key_seed: [u8; 32], epoch: u64) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&key_seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = gemini_platform_declaration(identity, epoch.max(1), 1_700_000_001);
    let signed = SignedPlatformDeclaration::sign(decl, &key);
    (key, signed)
}

fn valid_guest() -> GuestRuntimeProfile {
    GuestRuntimeProfile {
        guest: "ecs-fixture-guest".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "ecs-reference-runtime".to_owned(),
        runtime_version: "1.0.0".to_owned(),
    }
}

fn valid_host() -> HostProfile {
    HostProfile {
        name: "fleet-linux-fixture".to_owned(),
        cpu_model: "reference-cpu".to_owned(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
    }
}

proptest! {
    #[test]
    fn new_rejects_zero_work_and_state_or_product_overflow(
        a in 0_u64..=16,
        b in 0_u64..=16,
    ) {
        if a == 0 || b == 0 {
            prop_assert_eq!(EcsWorkloadFixture::new(a, b), Err(PerformanceFixtureError::ZeroWork));
        } else {
            let fx = match EcsWorkloadFixture::new(a, b) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
            };
            prop_assert_eq!(fx.entity_count(), a);
            prop_assert_eq!(fx.updates_per_batch(), b);
            prop_assert_eq!(fx.update_operations_per_batch(), a * b);
        }

        // State overflow: updates_per_batch * 17 exceeds i64::MAX.
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, (i64::MAX as u64 / 17) + 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        // Zero either side always fails with ZeroWork.
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, u64::MAX),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
    }

    #[test]
    fn digest_is_sha256_hex_deterministic_and_binds_counts(
        entities_a in 1_u64..=512,
        updates_a in 1_u64..=512,
        entities_b in 1_u64..=512,
        updates_b in 1_u64..=512,
    ) {
        let fx_a1 = match EcsWorkloadFixture::new(entities_a, updates_a) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };
        let fx_a2 = match EcsWorkloadFixture::new(entities_a, updates_a) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };
        let fx_b = match EcsWorkloadFixture::new(entities_b, updates_b) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };

        let digest_a1 = fx_a1.digest();
        let digest_a2 = fx_a2.digest();
        let digest_b = fx_b.digest();

        prop_assert_eq!(digest_a1.len(), 64);
        prop_assert!(
            digest_a1
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        prop_assert_eq!(&digest_a1, &digest_a2);
        if (entities_a, updates_a) != (entities_b, updates_b) {
            prop_assert_ne!(digest_a1, digest_b);
        } else {
            prop_assert_eq!(digest_a1, digest_b);
        }
    }

    #[test]
    fn run_batch_matches_closed_form_checksum(
        entities in 1_u64..=64,
        updates in 1_u64..=64,
    ) {
        let fx = match EcsWorkloadFixture::new(entities, updates) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };
        let expected = (0..entities).fold(0_u64, |acc, id| {
            let velocity = (id % 17) + 1;
            let final_pos = id.wrapping_add(velocity.wrapping_mul(updates));
            acc.wrapping_add(final_pos)
        });
        prop_assert_eq!(fx.run_batch(), Ok(expected));
    }

    #[test]
    fn measure_signed_evidence_refuses_invalid_base_samples_and_window(
        key_seed in any::<[u8; 32]>(),
        sub_ms_nanos in 0_u64..1_000_000,
    ) {
        let (key, decl) = signed_declaration(key_seed, 1);
        let fx = match EcsWorkloadFixture::new(4, 4) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };
        let guest = valid_guest();
        let host = valid_host();

        let mut bad_decl = decl.clone();
        bad_decl.signature[0] ^= 0xAA;
        prop_assert_eq!(
            fx.measure_signed_evidence(&bad_decl, &key, &guest, &host, 1, Duration::from_millis(1)),
            Err(PerformanceFixtureError::InvalidBaseDeclaration)
        );

        prop_assert_eq!(
            fx.measure_signed_evidence(&decl, &key, &guest, &host, 0, Duration::from_millis(1)),
            Err(PerformanceFixtureError::ZeroSamples)
        );

        prop_assert_eq!(
            fx.measure_signed_evidence(
                &decl,
                &key,
                &guest,
                &host,
                1,
                Duration::from_nanos(sub_ms_nanos),
            ),
            Err(PerformanceFixtureError::WindowTooShort)
        );

        prop_assert_eq!(
            fx.measure_signed_evidence(&decl, &key, &guest, &host, 1, Duration::MAX),
            Err(PerformanceFixtureError::WindowOverflow)
        );
    }

    #[test]
    fn measure_signed_evidence_refuses_blank_text_and_zero_host_resources(
        key_seed in any::<[u8; 32]>(),
        field_idx in 0_usize..7,
        zero_cores in any::<bool>(),
    ) {
        let (key, decl) = signed_declaration(key_seed, 1);
        let fx = match EcsWorkloadFixture::new(4, 4) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err:?}"))),
        };
        let mut guest = valid_guest();
        let mut host = valid_host();

        let expected_field = match field_idx {
            0 => {
                guest.guest = "   ".to_owned();
                "guest"
            }
            1 => {
                guest.guest_version = String::new();
                "guest_version"
            }
            2 => {
                guest.runtime = "\t".to_owned();
                "runtime"
            }
            3 => {
                guest.runtime_version = " ".to_owned();
                "runtime_version"
            }
            4 => {
                host.name = String::new();
                "host_profile"
            }
            5 => {
                host.cpu_model = "\n".to_owned();
                "cpu_model"
            }
            _ => {
                host.os_release = "  ".to_owned();
                "os_release"
            }
        };
        prop_assert_eq!(
            fx.measure_signed_evidence(&decl, &key, &guest, &host, 1, Duration::from_millis(1)),
            Err(PerformanceFixtureError::InvalidEvidence(
                PerformanceEvidenceRefusal::InvalidField(expected_field),
            ))
        );

        let guest_ok = valid_guest();
        let mut bad_host = valid_host();
        if zero_cores {
            bad_host.cpu_cores = 0;
        } else {
            bad_host.memory_bytes = 0;
        }
        prop_assert_eq!(
            fx.measure_signed_evidence(&decl, &key, &guest_ok, &bad_host, 1, Duration::from_millis(1)),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );
    }
}
