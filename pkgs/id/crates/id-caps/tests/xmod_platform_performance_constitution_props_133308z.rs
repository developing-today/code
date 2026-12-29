//! Cross-module property-based tests for `platform_performance` and `constitution`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:33:08Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:33:08-06:00
//! - Randomization seed: Gemini|2026-12-27T13:33:08Z|2026-12-27T07:33:08-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::constitution::{
    Authority, Charter, ConstitutionError, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PerformanceLimitDimension, PerformanceSamplingFloor,
    PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_sampled_fixture_update_budget, assess_update_budget, classify_performance_evidence,
};
use proptest::prelude::*;

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_declaration(key: &SigningKey) -> SignedPlatformDeclaration {
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        key,
    )
}

fn make_evidence(
    decl: &SignedPlatformDeclaration,
    observed_ups: u64,
    sample_count: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-fixture-v1".to_owned(),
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
        minimum_updates_per_second: observed_ups,
        sample_count,
        measurement_window_ms: window_ms,
    }
}

proptest! {
    #[test]
    fn platform_performance_verification_budget_and_sampling_floor(
        key_seed in 1u8..=250u8,
        observed_ups in 1u64..=200_000u64,
        required_ups in 1u64..=200_000u64,
        sample_count in 1u32..=20u32,
        window_ms in 100u64..=5_000u64,
        min_samples in 1u32..=10u32,
        min_window_ms in 100u64..=2_500u64,
    ) {
        let key = test_key(key_seed);
        let decl = make_declaration(&key);

        // Absent evidence is always Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = make_evidence(&decl, observed_ups, sample_count, window_ms);
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));

        let status = assess_update_budget(&decl, Some(&signed), "runner-x86_64-a", required_ups);
        prop_assert_eq!(status.meets_budget(), observed_ups >= required_ups);
        if observed_ups < required_ups {
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        // Sampling floor rejects undersampled evidence cleanly.
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(min_samples).unwrap(),
            window_ms: NonZeroU64::new(min_window_ms).unwrap(),
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-x86_64-a",
            &"a".repeat(64),
            required_ups,
            floor,
        );
        let enough_sampling = sample_count >= min_samples && window_ms >= min_window_ms;
        prop_assert_eq!(sampled.is_ok(), enough_sampling);

        // Tampering invalidates the signature.
        let mut tampered = signed;
        tampered.evidence.minimum_updates_per_second =
            tampered.evidence.minimum_updates_per_second.saturating_add(1);
        prop_assert_eq!(
            tampered.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );
    }

    #[test]
    fn constitution_threshold_monotonicity_and_authority_bounds(
        quorum in 1u8..=100u8,
        approve_pct in 51u8..=100u8,
        eligible in 1u64..=1_000u64,
        approve in 0u64..=1_000u64,
        reject in 0u64..=1_000u64,
    ) {
        let thresh = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        let zero_eligible = Tally {
            eligible: 0,
            approve,
            reject,
        };
        prop_assert!(!thresh.met_by(zero_eligible));

        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        if approve.saturating_add(reject) > eligible {
            prop_assert!(!thresh.met_by(tally));
        } else if thresh.met_by(tally) && approve.saturating_add(reject) < eligible {
            // Adding an approve vote preserves passing.
            let higher = Tally {
                eligible,
                approve: approve + 1,
                reject,
            };
            prop_assert!(thresh.met_by(higher));
        }
    }

    #[test]
    fn constitution_ratify_protects_invariants_host_powers_and_amendment_delay(
        opened_at_ms in 1_000u64..=1_000_000_000u64,
        extra_ms in 0u64..=1_000_000_000u64,
        power_idx in 0usize..Power::ALL.len(),
    ) {
        let charter = Charter::default();
        prop_assert_eq!(charter.validate(), Ok(()));

        let power = Power::ALL[power_idx];
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let now_ms = opened_at_ms
            .saturating_add(charter.notice_ms)
            .saturating_add(extra_ms);

        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: if power == Power::AmendCharter {
                Some(charter.clone())
            } else {
                None
            },
        };
        let outcome = ratify(&charter, &proposal, unanimous, now_ms).unwrap();
        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin => prop_assert_eq!(outcome, Outcome::AwaitsAdmin),
            Authority::Community => {
                let expected_effective = if power == Power::AmendCharter {
                    now_ms.saturating_add(charter.amendment_delay_ms)
                } else {
                    now_ms
                };
                prop_assert_eq!(
                    outcome,
                    Outcome::Effective {
                        effective_at_ms: expected_effective
                    }
                );
            }
        }

        // Omitting amended charter on AmendCharter is rejected with AmendmentMismatch.
        let bad_amend = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &bad_amend, unanimous, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }
}
