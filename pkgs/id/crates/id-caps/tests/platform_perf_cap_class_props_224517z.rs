//! Property-based tests for `platform_performance` and `cap_class`
//! (Refs #4403, Refs #25105).

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION,
    PerformanceBudgetStatus, PerformanceEvidenceRefusal, PerformanceEvidenceStatus,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use proptest::prelude::*;

fn make_signed_decl(seed: u8) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        &key,
    );
    (key, decl)
}

fn make_evidence(
    decl: &SignedPlatformDeclaration,
    fixture_hex_char: char,
    host_profile: String,
    min_rate: u64,
    samples: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "entity-iteration-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: std::iter::repeat_n(fixture_hex_char, 64).collect(),
        entity_count: 64,
        update_count: 256,
        query_profile: vec!["position.iter".to_owned()],
        component_access: vec!["position:write".to_owned()],
        host_profile,
        cpu_model: "ref-cpu".to_owned(),
        cpu_cores: 4,
        memory_bytes: 4 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second: min_rate,
        sample_count: samples,
        measurement_window_ms: window_ms,
    }
}

proptest! {
    #[test]
    fn classify_and_assess_update_budget_respect_threshold_and_host_match(
        seed in 1_u8..=250,
        min_rate in 1_u64..=1_000_000,
        required in 1_u64..=1_000_000,
        host_name in "[a-z0-9-]{1,20}",
        samples in 1_u32..=20,
        window_ms in 1_u64..=5_000,
    ) {
        let (key, decl) = make_signed_decl(seed);
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            assess_update_budget(&decl, None, &host_name, required),
            PerformanceBudgetStatus::Unknown
        );

        let ev = make_evidence(&decl, 'a', host_name.clone(), min_rate, samples, window_ms);
        let digest = ev.digest();
        prop_assert_eq!(digest.len(), 64);
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );

        let budget = assess_update_budget(&decl, Some(&signed), &host_name, required);
        prop_assert_eq!(budget.meets_budget(), min_rate >= required);

        // Wrong host profile must be refused with HostProfileMismatch.
        let other_host = format!("{host_name}-other");
        let mismatch = assess_update_budget(&decl, Some(&signed), &other_host, required);
        prop_assert_eq!(
            mismatch,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: other_host,
                observed: host_name,
            })
        );
    }

    #[test]
    fn sampled_fixture_budget_enforces_fixture_digest_and_sampling_floor(
        min_rate in 10_u64..=100_000,
        required in 10_u64..=100_000,
        obs_samples in 1_u32..=10,
        req_samples in 1_u32..=10,
        obs_window in 1_u64..=1_000,
        req_window in 1_u64..=1_000,
    ) {
        let (key, decl) = make_signed_decl(17);
        let ev = make_evidence(&decl, 'b', "runner-a".to_owned(), min_rate, obs_samples, obs_window);
        let expected_digest = ev.fixture_digest.clone();
        let wrong_digest: String = std::iter::repeat_n('c', 64).collect();
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        let wrong_fix = assess_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-a",
            &wrong_digest,
            required,
        );
        prop_assert_eq!(
            wrong_fix,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: wrong_digest,
                observed: expected_digest.clone(),
            })
        );

        let Some(nz_samples) = NonZeroU32::new(req_samples) else {
            return Err(TestCaseError::fail("req_samples is >= 1"));
        };
        let Some(nz_window) = NonZeroU64::new(req_window) else {
            return Err(TestCaseError::fail("req_window is >= 1"));
        };
        let floor = PerformanceSamplingFloor {
            samples: nz_samples,
            window_ms: nz_window,
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            "runner-a",
            &expected_digest,
            required,
            floor,
        );
        if obs_samples < req_samples || obs_window < req_window {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: obs_samples,
                    observed_window_ms: obs_window,
                })
            );
        } else {
            let Ok(status) = sampled else {
                return Err(TestCaseError::fail("sufficient sampling must return Ok"));
            };
            prop_assert_eq!(status.meets_budget(), min_rate >= required);
        }
    }

    #[test]
    fn cap_class_table_resolution_and_unknown_fallback(
        idx in 0_usize..CAP_CLASSES.len(),
        unknown_id in "custom\\.[a-z0-9]{1,16}",
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
        prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
        prop_assert_eq!(entry.disclosing(), entry.message.is_some());

        prop_assert!(!is_known_cap_class(&unknown_id));
        prop_assert_eq!(cap_class(&unknown_id), None);
        let resolved = resolve_cap_class(&unknown_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
    }
}
