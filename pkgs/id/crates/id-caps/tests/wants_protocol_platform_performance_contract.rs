//! Contract tests pinning `id_caps::platform_performance` against
//! `WANTS_PROTOCOL.md` drift (#20792, #20785, #28216).
//!
//! `pkgs/id/crates/id-caps/src/platform_performance.rs` implements separately
//! signed, measured performance evidence sidecars bound to a
//! `SignedPlatformDeclaration`, plus update-throughput, fixture-digest, and
//! sampling-floor budget assessment. `WANTS_PROTOCOL.md` currently contains
//! zero references to this module; this standalone, file-disjoint integration
//! suite pins its public contract.

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION,
    PerformanceBudgetStatus, PerformanceEvidenceRefusal, PerformanceEvidenceStatus,
    PerformanceLimitDimension, PerformanceSamplingFloor, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence, assess_fixture_update_budget,
    assess_sampled_fixture_update_budget, assess_update_budget, classify_performance_evidence,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_declaration(seed: u8) -> SignedPlatformDeclaration {
    let key = signing_key(seed);
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_750_000_000,
        ),
        &key,
    )
}

fn valid_evidence(declaration: &SignedPlatformDeclaration) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: declaration.declaration.digest(),
        guest: "roc-world-bench".to_owned(),
        guest_version: "sha256:guest-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-update-loop".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: "a".repeat(64),
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["pos.iter".to_owned(), "vel.get".to_owned()],
        component_access: vec!["pos:read".to_owned(), "vel:read".to_owned()],
        host_profile: "ci-x86_64-small".to_owned(),
        cpu_model: "Reference CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: 50_000,
        sample_count: 5,
        measurement_window_ms: 1_000,
    }
}

#[test]
fn format_version_limit_dimension_and_canonical_digest_are_stable() {
    assert_eq!(PERFORMANCE_EVIDENCE_FORMAT_VERSION, 1);
    assert_eq!(
        PerformanceLimitDimension::UpdateThroughput.as_str(),
        "update_throughput"
    );

    let decl = signed_declaration(11);
    let ev = valid_evidence(&decl);
    let bytes_a = ev.canonical_bytes();
    let bytes_b = ev.canonical_bytes();
    assert_eq!(bytes_a, bytes_b);

    let digest = ev.digest();
    assert_eq!(digest.len(), 64);
    assert!(
        digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
}

#[test]
fn classify_and_verify_enforce_trust_boundaries_and_all_shape_refusals() {
    let key = signing_key(12);
    let decl = signed_declaration(12);

    // Absent evidence remains explicitly Unknown.
    assert_eq!(
        classify_performance_evidence(&decl, None),
        Ok(PerformanceEvidenceStatus::Unknown)
    );

    // Valid signed evidence verifies cleanly.
    let ev = valid_evidence(&decl);
    let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
    assert_eq!(
        classify_performance_evidence(&decl, Some(&signed)),
        Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
    );

    // Unsupported format version.
    let mut bad_ver = ev.clone();
    bad_ver.format_version = 99;
    let bad_ver_signed = SignedPlatformPerformanceEvidence::sign(bad_ver, &key);
    assert_eq!(
        bad_ver_signed.verify_for(&decl),
        Err(PerformanceEvidenceRefusal::UnsupportedFormat(99))
    );

    // Base declaration digest mismatch.
    let mut wrong_base = ev.clone();
    wrong_base.base_declaration_digest = "b".repeat(64);
    let wrong_base_signed = SignedPlatformPerformanceEvidence::sign(wrong_base, &key);
    assert_eq!(
        wrong_base_signed.verify_for(&decl),
        Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
    );

    // Invalid base declaration.
    let mut broken_decl = decl.clone();
    broken_decl.declaration.platform.clear();
    assert_eq!(
        signed.verify_for(&broken_decl),
        Err(PerformanceEvidenceRefusal::InvalidBaseDeclaration)
    );

    // Tampered payload fails signature check.
    let mut tampered = signed.clone();
    tampered.evidence.update_count += 1;
    assert_eq!(
        tampered.verify_for(&decl),
        Err(PerformanceEvidenceRefusal::BadSignature)
    );

    // Wrong signer fails signature check.
    let wrong_key_signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &signing_key(99));
    assert_eq!(
        wrong_key_signed.verify_for(&decl),
        Err(PerformanceEvidenceRefusal::BadSignature)
    );

    // Invalid fixture_digest and empty string field.
    let mut bad_digest = ev.clone();
    bad_digest.fixture_digest = "NOT_HEX".to_owned();
    assert_eq!(
        SignedPlatformPerformanceEvidence::sign(bad_digest, &key).verify_for(&decl),
        Err(PerformanceEvidenceRefusal::InvalidField("fixture_digest"))
    );

    let mut empty_guest = ev.clone();
    empty_guest.guest = "   ".to_owned();
    assert_eq!(
        SignedPlatformPerformanceEvidence::sign(empty_guest, &key).verify_for(&decl),
        Err(PerformanceEvidenceRefusal::InvalidField("guest"))
    );

    // Unsorted / duplicate / empty profiles fail closed.
    let mut unsorted_query = ev.clone();
    unsorted_query.query_profile.reverse();
    assert_eq!(
        SignedPlatformPerformanceEvidence::sign(unsorted_query, &key).verify_for(&decl),
        Err(PerformanceEvidenceRefusal::InvalidProfile("query_profile"))
    );

    let mut dup_comp = ev.clone();
    dup_comp.component_access = vec!["pos:read".to_owned(), "pos:read".to_owned()];
    assert_eq!(
        SignedPlatformPerformanceEvidence::sign(dup_comp, &key).verify_for(&decl),
        Err(PerformanceEvidenceRefusal::InvalidProfile(
            "component_access"
        ))
    );

    // Zero measurements fail closed.
    let mut zero_samples = ev;
    zero_samples.sample_count = 0;
    assert_eq!(
        SignedPlatformPerformanceEvidence::sign(zero_samples, &key).verify_for(&decl),
        Err(PerformanceEvidenceRefusal::ZeroMeasurement("sample_count"))
    );
}

#[test]
fn assess_update_budget_covers_unknown_meets_below_and_refusals() {
    let key = signing_key(13);
    let decl = signed_declaration(13);
    let ev = valid_evidence(&decl);
    let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);

    // Invalid caller inputs fail closed before trusting evidence.
    assert_eq!(
        assess_update_budget(&decl, Some(&signed), "   ", 1_000),
        PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
            "expected_host_profile"
        ))
    );
    assert_eq!(
        assess_update_budget(&decl, Some(&signed), &ev.host_profile, 0),
        PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
    );

    // Missing evidence -> Unknown (meets_budget() == false).
    let unknown = assess_update_budget(&decl, None, &ev.host_profile, 1_000);
    assert_eq!(unknown, PerformanceBudgetStatus::Unknown);
    assert!(!unknown.meets_budget());

    // Host profile mismatch -> Refused(HostProfileMismatch).
    assert_eq!(
        assess_update_budget(&decl, Some(&signed), "other-host", 1_000),
        PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
            expected: "other-host".to_owned(),
            observed: ev.host_profile.clone(),
        })
    );

    // Exact threshold meets budget.
    let meets = assess_update_budget(&decl, Some(&signed), &ev.host_profile, 50_000);
    assert_eq!(
        meets,
        PerformanceBudgetStatus::MeetsBudget {
            required_updates_per_second: 50_000,
            observed_updates_per_second: 50_000,
        }
    );
    assert!(meets.meets_budget());

    // Above observed minimum -> BelowBudget with UpdateThroughput limiting dimension.
    let below = assess_update_budget(&decl, Some(&signed), &ev.host_profile, 50_001);
    assert_eq!(
        below,
        PerformanceBudgetStatus::BelowBudget {
            required_updates_per_second: 50_001,
            observed_updates_per_second: 50_000,
            limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
        }
    );
    assert!(!below.meets_budget());
}

#[test]
fn fixture_and_sampling_floor_checks_enforce_exact_precedence() -> Result<(), String> {
    let key = signing_key(14);
    let decl = signed_declaration(14);
    let ev = valid_evidence(&decl);
    let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
    let other_digest = "c".repeat(64);

    // Invalid expected_fixture_digest fails closed.
    assert_eq!(
        assess_fixture_update_budget(&decl, Some(&signed), &ev.host_profile, "short", 10_000),
        PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
            "expected_fixture_digest"
        ))
    );

    // Mismatched fixture digest fails closed with FixtureDigestMismatch.
    assert_eq!(
        assess_fixture_update_budget(
            &decl,
            Some(&signed),
            &ev.host_profile,
            &other_digest,
            10_000
        ),
        PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
            expected: other_digest.clone(),
            observed: ev.fixture_digest.clone(),
        })
    );

    // Sampling floor: exact match passes; stricter samples or window_ms returns Err.
    let exact_floor = PerformanceSamplingFloor {
        samples: NonZeroU32::new(5).ok_or_else(|| "non-zero samples".to_owned())?,
        window_ms: NonZeroU64::new(1_000).ok_or_else(|| "non-zero window".to_owned())?,
    };
    let ok_status = assess_sampled_fixture_update_budget(
        &decl,
        Some(&signed),
        &ev.host_profile,
        &ev.fixture_digest,
        50_000,
        exact_floor,
    )
    .map_err(|err| format!("expected Ok, got {err:?}"))?;
    assert!(ok_status.meets_budget());

    let strict_samples = PerformanceSamplingFloor {
        samples: NonZeroU32::new(6).ok_or_else(|| "non-zero samples".to_owned())?,
        window_ms: exact_floor.window_ms,
    };
    assert_eq!(
        assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &ev.host_profile,
            &ev.fixture_digest,
            50_000,
            strict_samples,
        ),
        Err(InsufficientPerformanceSampling {
            observed_samples: 5,
            observed_window_ms: 1_000,
        })
    );

    // Absent evidence stays Ok(Unknown) even under a strict sampling floor.
    assert_eq!(
        assess_sampled_fixture_update_budget(
            &decl,
            None,
            &ev.host_profile,
            &ev.fixture_digest,
            50_000,
            strict_samples,
        ),
        Ok(PerformanceBudgetStatus::Unknown)
    );

    // Context mismatch takes precedence over insufficient sampling.
    assert_eq!(
        assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &ev.host_profile,
            &other_digest,
            50_000,
            strict_samples,
        ),
        Ok(PerformanceBudgetStatus::Refused(
            PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: other_digest,
                observed: ev.fixture_digest,
            }
        ))
    );
    Ok(())
}
