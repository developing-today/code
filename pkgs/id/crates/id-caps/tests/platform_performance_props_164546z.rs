//! Property-based tests for `id_caps::platform_performance` signed performance
//! evidence verification, update throughput budget assessment, fixture digest
//! binding, and sampling floor enforcement (Refs #20785, #4403).

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

fn arb_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn make_evidence(
    base_digest: String,
    fixture_digest: String,
    host_profile: String,
    observed_ups: u64,
    sample_count: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: base_digest,
        guest: "demo-guest".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "28.0.0".to_owned(),
        fixture: "ecs-step".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 1_000,
        update_count: 10_000,
        query_profile: vec!["pos".to_owned(), "vel".to_owned()],
        component_access: vec!["pos:rw".to_owned(), "vel:r".to_owned()],
        host_profile,
        cpu_model: "x86_64-generic".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: observed_ups,
        sample_count,
        measurement_window_ms: window_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn classify_performance_evidence_binding_and_tamper_resistance(
        seed in 1u8..250u8,
        fixture_digest in arb_hex64(),
        host_profile in arb_label(),
        observed_ups in 1u64..1_000_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let key = key_from_seed(seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(identity, 1, 1_700_000_000),
            &key,
        );

        // Absent evidence remains explicitly Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = make_evidence(
            decl.declaration.digest(),
            fixture_digest,
            host_profile,
            observed_ups,
            5,
            1_000,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );
        prop_assert_eq!(ev.digest().len(), 64);

        // Single-byte signature tamper fails closed with BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&bad_sig)),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        // Mismatched base declaration digest fails closed.
        let mut bad_base = ev;
        bad_base.base_declaration_digest = "0".repeat(64);
        if bad_base.base_declaration_digest != decl.declaration.digest() {
            let signed_bad = SignedPlatformPerformanceEvidence::sign(bad_base, &key);
            prop_assert_eq!(
                classify_performance_evidence(&decl, Some(&signed_bad)),
                Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
            );
        }
    }

    #[test]
    fn budget_fixture_and_sampling_floor_decisions(
        fixture_digest in arb_hex64(),
        other_digest in arb_hex64(),
        host_profile in arb_label(),
        other_host in arb_label(),
        observed_ups in 1u64..500_000u64,
        required_ups in 1u64..500_000u64,
        sample_count in 1u32..50u32,
        floor_samples in 1u32..50u32,
        window_ms in 10u64..10_000u64,
        floor_window_ms in 10u64..10_000u64,
    ) {
        let key = key_from_seed(91);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(identity, 2, 1_700_000_000),
            &key,
        );
        let ev = make_evidence(
            decl.declaration.digest(),
            fixture_digest.clone(),
            host_profile.clone(),
            observed_ups,
            sample_count,
            window_ms,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        // Zero required throughput is refused.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), &host_profile, 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        // Matching host classifies exactly by observed >= required.
        let status = assess_update_budget(&decl, Some(&signed), &host_profile, required_ups);
        if observed_ups >= required_ups {
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status.clone(),
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status.clone(),
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        // Different host profile is refused with HostProfileMismatch.
        if other_host != host_profile {
            prop_assert_eq!(
                assess_update_budget(&decl, Some(&signed), &other_host, required_ups),
                PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                    expected: other_host,
                    observed: host_profile.clone(),
                })
            );
        }

        // Different fixture digest is refused with FixtureDigestMismatch.
        if other_digest != fixture_digest {
            prop_assert_eq!(
                assess_fixture_update_budget(
                    &decl,
                    Some(&signed),
                    &host_profile,
                    &other_digest,
                    required_ups,
                ),
                PerformanceBudgetStatus::Refused(
                    PerformanceEvidenceRefusal::FixtureDigestMismatch {
                        expected: other_digest,
                        observed: fixture_digest.clone(),
                    }
                )
            );
        }

        // Sampling floor check.
        let Some(min_samples) = NonZeroU32::new(floor_samples) else {
            return Err(TestCaseError::fail("non-zero samples"));
        };
        let Some(min_window) = NonZeroU64::new(floor_window_ms) else {
            return Err(TestCaseError::fail("non-zero window"));
        };
        let floor = PerformanceSamplingFloor {
            samples: min_samples,
            window_ms: min_window,
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_profile,
            &fixture_digest,
            required_ups,
            floor,
        );
        if sample_count < floor_samples || window_ms < floor_window_ms {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: sample_count,
                    observed_window_ms: window_ms,
                })
            );
        } else {
            prop_assert_eq!(sampled, Ok(status));
        }
    }
}
