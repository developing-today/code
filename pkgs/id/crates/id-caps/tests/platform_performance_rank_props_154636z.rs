//! Property-based tests for `id_caps::platform_performance` and `id_caps::performance_rank` (Run 154636z).
//!
//! Refs #4403, Refs #25105.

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
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use proptest::prelude::*;

fn test_key() -> SigningKey {
    SigningKey::from_bytes(&[11_u8; 32])
}

fn test_declaration() -> SignedPlatformDeclaration {
    let key = test_key();
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        &key,
    )
}

fn make_evidence(
    declaration: &SignedPlatformDeclaration,
    throughput: u64,
    samples: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: declaration.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: "a".repeat(64),
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
        component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
        host_profile: "runner-x86_64-a".to_owned(),
        cpu_model: "Example CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second: throughput,
        sample_count: samples,
        measurement_window_ms: window_ms,
    }
}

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

proptest! {
    #[test]
    fn performance_evidence_digest_and_budget_boundaries(
        observed in 1_u64..=1_000_000,
        required in 1_u64..=1_000_000,
        samples in 1_u32..=20,
        window_ms in 1_u64..=10_000,
        floor_samples in 1_u32..=20,
        floor_window_ms in 1_u64..=10_000,
    ) {
        let decl = test_declaration();
        let ev = make_evidence(&decl, observed, samples, window_ms);
        let d1 = ev.digest();
        let d2 = ev.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let signed = SignedPlatformPerformanceEvidence::sign(ev, &test_key());
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let status = assess_update_budget(&decl, Some(&signed), "runner-x86_64-a", required);
        if observed >= required {
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required,
                    observed_updates_per_second: observed,
                }
            );
        } else {
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required,
                    observed_updates_per_second: observed,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        let Some(nz_samples) = NonZeroU32::new(floor_samples) else {
            return Err(TestCaseError::fail("non-zero floor_samples expected"));
        };
        let Some(nz_window) = NonZeroU64::new(floor_window_ms) else {
            return Err(TestCaseError::fail("non-zero floor_window_ms expected"));
        };
        let floor = PerformanceSamplingFloor {
            samples: nz_samples,
            window_ms: nz_window,
        };
        let fixture_digest = "a".repeat(64);
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-x86_64-a",
            &fixture_digest,
            required,
            floor,
        );
        if samples < floor_samples || window_ms < floor_window_ms {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: samples,
                    observed_window_ms: window_ms,
                })
            );
        } else {
            prop_assert!(sampled.is_ok());
        }
    }

    #[test]
    fn performance_evidence_refuses_tampering_and_invalid_requests(
        bad_version in 2_u32..=100,
    ) {
        let decl = test_declaration();
        let ev = make_evidence(&decl, 50_000, 5, 1_000);
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &test_key());

        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "   ", 100),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField("expected_host_profile"))
        );
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "runner-x86_64-a", 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "runner-x86_64-a", "not-hex", 100),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField("expected_fixture_digest"))
        );

        let mut wrong_ver = signed.evidence.clone();
        wrong_ver.format_version = bad_version;
        let wrong_ver_signed = SignedPlatformPerformanceEvidence::sign(wrong_ver, &test_key());
        prop_assert_eq!(
            wrong_ver_signed.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::UnsupportedFormat(bad_version))
        );

        let mut tampered = signed;
        tampered.evidence.minimum_updates_per_second =
            tampered.evidence.minimum_updates_per_second.saturating_add(1);
        prop_assert_eq!(
            tampered.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );
    }

    #[test]
    fn performance_rank_classify_is_monotone_and_worst_dimension_wins(
        mem in 0_u64..=(6_u64 << 30),
        fuel in 0_u64..=8_000_000,
        blob in 0_u64..=(700_u64 << 20),
        media in 0_u64..=40_000,
        d_mem in 0_u64..=(1_u64 << 30),
        d_fuel in 0_u64..=500_000,
    ) {
        let base = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(d_mem),
            per_tick_fuel: fuel.saturating_add(d_fuel),
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let r_base = classify(&base);
        let r_heavier = classify(&heavier);
        prop_assert!(r_heavier >= r_base);

        let single_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let single_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let single_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: blob,
            media_complexity: 0,
        });
        let single_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: media,
        });
        let expected_max = single_mem.max(single_fuel).max(single_blob).max(single_media);
        prop_assert_eq!(r_base, expected_max);
    }

    #[test]
    fn shield_action_and_decision_respect_minimum_and_trust(
        rank in arb_rank(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let action = shield_action(rank, minimum, trust);
        if rank <= minimum {
            prop_assert_eq!(action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(action, expected);
        }
        prop_assert_eq!(rank.to_string(), rank.as_str());

        let max_meas = PerformanceMeasurement {
            wasm_memory_bytes: u64::MAX,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let dec = shield_decision(&max_meas, minimum, trust);
        prop_assert_eq!(dec.rank, PerformanceRank::VeryPoor);
        prop_assert_eq!(dec.action, shield_action(PerformanceRank::VeryPoor, minimum, trust));
    }
}
