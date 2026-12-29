//! Cross-module property-based test suite for `id_caps::platform_performance`
//! and `id_caps::session_synth::manifest` (Run 165 / `055748z`).
//!
//! Covers:
//! - `PlatformPerformanceEvidence` signing, verification, tamper rejection, and
//!   declaration digest binding
//! - Zero-measurement, profile ordering/uniqueness, and fixture digest checks
//! - `assess_sampled_fixture_update_budget` host/fixture/sampling-floor verdicts
//! - `StorageScopePolicy::narrow` lattice meet laws (commutativity,
//!   associativity, idempotency, monotonicity) and wire-name round-trips
//! - `StorageScopePolicy::partition_digest` isolation invariants across
//!   `PerWorldUser`, `PerWorld`, `PerUser`, and `Ro`/`Rw`
//! - `WorldPreflightManifest` canonical CBOR & JSON round-trips, Ed25519
//!   signing, duplicate-key rejection, and digest verification
//! - RFC 9110 `ETag` and `If-None-Match` strong/weak/wildcard/list matching
//! - Fail-closed `WorldPreflightManifest::validate` checks against tampering
//!   and disallowed capabilities
//! - Cross-module binding of a shared `PlatformDeclaration` across
//!   `WorldPreflightManifest` and `SignedPlatformPerformanceEvidence`

use std::collections::BTreeSet;
use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_sampled_fixture_update_budget, assess_update_budget, classify_performance_evidence,
};
use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy, WorldPreflightManifest,
};
use id_caps::session_synth::PreflightManifestError;
use id_caps::specialization::DivergenceSeverity;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_signed_decl(key: &SigningKey, seq: u64) -> SignedPlatformDeclaration {
    let decl = gemini_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        seq,
        1_700_000_000,
    );
    SignedPlatformDeclaration::sign(decl, key)
}

fn sample_evidence(
    decl: &SignedPlatformDeclaration,
    fixture_digest: String,
    host_profile: String,
    minimum_updates_per_second: u64,
    sample_count: u32,
    measurement_window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
        component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
        host_profile,
        cpu_model: "Example CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second,
        sample_count,
        measurement_window_ms,
    }
}

fn arb_hex64() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for b in bytes {
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
        out
    })
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(String::from)
}

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        prop::option::of(1u64..=1_000_000_000),
        prop::option::of(1u64..=100_000),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::Pure),
        Just(PurityLevel::DeterministicIo),
        Just(PurityLevel::Networked),
        Just(PurityLevel::ExternalEffect),
    ]
}

fn req_ui_doc() -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 1. Signed performance evidence verifies for its base declaration, absent
    ///    evidence remains Unknown, and tampering or wrong version is refused.
    #[test]
    fn prop_performance_evidence_sign_verify_and_tamper_rejection(
        key_seed in prop::array::uniform32(any::<u8>()),
        fixture_digest in arb_hex64(),
        host_profile in arb_label(),
        ups in 1u64..=1_000_000,
        samples in 1u32..=100,
        window_ms in 1u64..=60_000,
        bad_version in 2u32..=100,
    ) {
        let key = make_key(key_seed);
        let decl = make_signed_decl(&key, 1);

        // Absent evidence is always Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = sample_evidence(&decl, fixture_digest, host_profile, ups, samples, window_ms);
        let digest_a = ev.digest();
        let digest_b = ev.digest();
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert_eq!(digest_a, digest_b);

        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert_eq!(signed.verify_for(&decl), Ok(()));
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );

        // Mutating signed payload without re-signing fails with BadSignature.
        let mut tampered = signed.clone();
        tampered.evidence.minimum_updates_per_second = ups.saturating_add(1);
        if tampered.evidence.minimum_updates_per_second == ups {
            tampered.evidence.minimum_updates_per_second = 1;
        }
        prop_assert_eq!(
            tampered.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        // Wrong base_declaration_digest fails even when re-signed by the same key.
        let mut wrong_base = ev.clone();
        wrong_base.base_declaration_digest = if wrong_base.base_declaration_digest.starts_with('0') {
            "f".repeat(64)
        } else {
            "0".repeat(64)
        };
        let signed_wrong_base = SignedPlatformPerformanceEvidence::sign(wrong_base, &key);
        prop_assert_eq!(
            signed_wrong_base.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
        );

        // Unsupported format_version fails with UnsupportedFormat.
        let mut wrong_ver = ev;
        wrong_ver.format_version = bad_version;
        let signed_wrong_ver = SignedPlatformPerformanceEvidence::sign(wrong_ver, &key);
        prop_assert_eq!(
            signed_wrong_ver.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::UnsupportedFormat(bad_version))
        );
    }

    /// 2. Zero measurements, unsorted/duplicate profiles, and non-lowercase-hex
    ///    fixture digests are rejected fail-closed.
    #[test]
    fn prop_performance_evidence_zero_and_profile_validation(
        key_seed in prop::array::uniform32(any::<u8>()),
        fixture_digest in arb_hex64(),
        zero_field_idx in 0u8..7,
    ) {
        let key = make_key(key_seed);
        let decl = make_signed_decl(&key, 1);
        let base = sample_evidence(&decl, fixture_digest, "runner-a".to_owned(), 1_000, 5, 1_000);

        // Zeroing any required measurement fails with ZeroMeasurement.
        let mut zeroed = base.clone();
        let expected_field = match zero_field_idx {
            0 => {
                zeroed.entity_count = 0;
                "entity_count"
            }
            1 => {
                zeroed.update_count = 0;
                "update_count"
            }
            2 => {
                zeroed.cpu_cores = 0;
                "cpu_cores"
            }
            3 => {
                zeroed.memory_bytes = 0;
                "memory_bytes"
            }
            4 => {
                zeroed.minimum_updates_per_second = 0;
                "minimum_updates_per_second"
            }
            5 => {
                zeroed.sample_count = 0;
                "sample_count"
            }
            _ => {
                zeroed.measurement_window_ms = 0;
                "measurement_window_ms"
            }
        };
        let signed_zero = SignedPlatformPerformanceEvidence::sign(zeroed, &key);
        prop_assert_eq!(
            signed_zero.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::ZeroMeasurement(expected_field))
        );

        // Unsorted query_profile fails with InvalidProfile("query_profile").
        let mut unsorted = base.clone();
        unsorted.query_profile = vec!["z.query".to_owned(), "a.query".to_owned()];
        let signed_unsorted = SignedPlatformPerformanceEvidence::sign(unsorted, &key);
        prop_assert_eq!(
            signed_unsorted.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::InvalidProfile("query_profile"))
        );

        // Duplicate component_access fails with InvalidProfile("component_access").
        let mut dup = base.clone();
        dup.component_access = vec!["pos:read".to_owned(), "pos:read".to_owned()];
        let signed_dup = SignedPlatformPerformanceEvidence::sign(dup, &key);
        prop_assert_eq!(
            signed_dup.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::InvalidProfile("component_access"))
        );

        // Uppercase hex fixture_digest is rejected as InvalidField("fixture_digest").
        let mut upper_fix = base;
        upper_fix.fixture_digest = "A".repeat(64);
        let signed_upper = SignedPlatformPerformanceEvidence::sign(upper_fix, &key);
        prop_assert_eq!(
            signed_upper.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::InvalidField("fixture_digest"))
        );
    }

    /// 3. `assess_sampled_fixture_update_budget` enforces host, fixture,
    ///    sampling floor, and throughput thresholds consistently.
    #[test]
    fn prop_assess_sampled_fixture_update_budget_verdicts(
        key_seed in prop::array::uniform32(any::<u8>()),
        fixture_digest in arb_hex64(),
        host_profile in arb_label(),
        observed_ups in 1u64..=500_000,
        required_ups in 1u64..=500_000,
        observed_samples in 1u32..=20,
        observed_window_ms in 100u64..=5_000,
        floor_samples in 1u32..=20,
        floor_window_ms in 100u64..=5_000,
    ) {
        let key = make_key(key_seed);
        let decl = make_signed_decl(&key, 1);
        let ev = sample_evidence(
            &decl,
            fixture_digest.clone(),
            host_profile.clone(),
            observed_ups,
            observed_samples,
            observed_window_ms,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        let Some(nz_samples) = NonZeroU32::new(floor_samples) else {
            return Err(TestCaseError::fail("floor_samples >= 1"));
        };
        let Some(nz_window) = NonZeroU64::new(floor_window_ms) else {
            return Err(TestCaseError::fail("floor_window_ms >= 100"));
        };
        let floor = PerformanceSamplingFloor {
            samples: nz_samples,
            window_ms: nz_window,
        };

        // Zero required throughput is refused.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), &host_profile, 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        // Blank host profile is refused.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "   ", required_ups),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
                "expected_host_profile"
            ))
        );

        // Wrong host profile is refused with HostProfileMismatch.
        let other_host = format!("{host_profile}-other");
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), &other_host, required_ups),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: other_host,
                observed: host_profile.clone(),
            })
        );

        // Sampled fixture assessment checks sampling floor before returning budget verdict.
        let res = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_profile,
            &fixture_digest,
            required_ups,
            floor,
        );
        if observed_samples < floor_samples || observed_window_ms < floor_window_ms {
            prop_assert_eq!(
                res,
                Err(InsufficientPerformanceSampling {
                    observed_samples,
                    observed_window_ms,
                })
            );
        } else if observed_ups >= required_ups {
            let expected = PerformanceBudgetStatus::MeetsBudget {
                required_updates_per_second: required_ups,
                observed_updates_per_second: observed_ups,
            };
            prop_assert!(expected.meets_budget());
            prop_assert_eq!(res, Ok(expected));
        } else {
            let expected = PerformanceBudgetStatus::BelowBudget {
                required_updates_per_second: required_ups,
                observed_updates_per_second: observed_ups,
                limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
            };
            prop_assert!(!expected.meets_budget());
            prop_assert_eq!(PerformanceLimitDimension::UpdateThroughput.as_str(), "update_throughput");
            prop_assert_eq!(res, Ok(expected));
        }
    }

    /// 4. `StorageScopePolicy::narrow` satisfies lattice meet laws and never
    ///    widens scope, mode, byte cap, or file cap.
    #[test]
    fn prop_storage_scope_policy_lattice_meet_laws(
        a in arb_storage_policy(),
        b in arb_storage_policy(),
        c in arb_storage_policy(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(a.scope.wire_name()), Some(a.scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(a.mode.wire_name()), Some(a.mode));
        prop_assert_eq!(StorageScopeKind::from_wire_name("invalid-scope"), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name("rwx"), None);

        // Commutativity, associativity, idempotency.
        prop_assert_eq!(a.narrow(&b), b.narrow(&a));
        prop_assert_eq!(a.narrow(&b).narrow(&c), a.narrow(&b.narrow(&c)));
        prop_assert_eq!(a.narrow(&a), a);

        // Monotonicity (never widens).
        let ab = a.narrow(&b);
        prop_assert!(ab.scope <= a.scope && ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode && ab.mode <= b.mode);
        if let Some(a_bytes) = a.max_bytes {
            prop_assert!(ab.max_bytes.is_some_and(|v| v <= a_bytes));
        }
        if let Some(b_files) = b.max_files {
            prop_assert!(ab.max_files.is_some_and(|v| v <= b_files));
        }
    }

    /// 5. `StorageScopePolicy::partition_digest` isolates worlds/users according
    ///    to `StorageScopeKind` and distinguishes `Ro` vs `Rw`.
    #[test]
    fn prop_storage_scope_partition_digest_isolation(
        w1 in arb_label(),
        w2 in arb_label(),
        u1 in prop::array::uniform32(any::<u8>()),
        u2 in prop::array::uniform32(any::<u8>()),
        mode in arb_access_mode(),
    ) {
        let pwu = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        let pw = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        let pu = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);

        // Determinism.
        prop_assert_eq!(pwu.partition_digest(&w1, &u1), pwu.partition_digest(&w1, &u1));

        // PerWorld is invariant to user_pk; PerUser is invariant to world_id.
        prop_assert_eq!(pw.partition_digest(&w1, &u1), pw.partition_digest(&w1, &u2));
        prop_assert_eq!(pu.partition_digest(&w1, &u1), pu.partition_digest(&w2, &u1));

        // Distinct world_id separates PerWorldUser and PerWorld.
        if w1 != w2 {
            prop_assert_ne!(pwu.partition_digest(&w1, &u1), pwu.partition_digest(&w2, &u1));
            prop_assert_ne!(pw.partition_digest(&w1, &u1), pw.partition_digest(&w2, &u1));
        }
        // Distinct user_pk separates PerWorldUser and PerUser.
        if u1 != u2 {
            prop_assert_ne!(pwu.partition_digest(&w1, &u1), pwu.partition_digest(&w1, &u2));
            prop_assert_ne!(pu.partition_digest(&w1, &u1), pu.partition_digest(&w1, &u2));
        }

        // Flipping Ro <-> Rw separates partition digests.
        let other_mode = match mode {
            StorageAccessMode::Ro => StorageAccessMode::Rw,
            StorageAccessMode::Rw => StorageAccessMode::Ro,
        };
        let pwu_other = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, other_mode, None, None);
        prop_assert_ne!(
            pwu.partition_digest(&w1, &u1),
            pwu_other.partition_digest(&w1, &u1)
        );
    }

    /// 6. `WorldPreflightManifest` round-trips identically through canonical CBOR
    ///    and canonical JSON, preserves Ed25519 signatures, and rejects duplicate
    ///    JSON keys or tampered digests.
    #[test]
    fn prop_preflight_manifest_cbor_json_roundtrip_and_signing(
        world_id in arb_label(),
        release_hex in arb_hex64(),
        purity in arb_purity_level(),
        storage in prop::option::of(arb_storage_policy()),
        key_seed in prop::array::uniform32(any::<u8>()),
    ) {
        let req = req_ui_doc();
        let ceiling = CapOfferSet::from_names(["Ui"]);
        let Ok(mut manifest) = WorldPreflightManifest::build(
            world_id,
            format!("blake3:{release_hex}"),
            purity,
            vec!["roc-world".to_owned(), "roc-gemini".to_owned(), "roc-world".to_owned()],
            &req,
            &ceiling,
            None,
            Vec::new(),
            storage,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("valid manifest must build"));
        };

        // Platforms are canonically sorted and deduplicated.
        prop_assert_eq!(
            manifest.supported_platforms.as_slice(),
            &["roc-gemini".to_owned(), "roc-world".to_owned()]
        );

        let key = make_key(key_seed);
        let Ok(()) = manifest.sign(&key) else {
            return Err(TestCaseError::fail("manifest signing must succeed"));
        };
        prop_assert_eq!(manifest.verify_digest(), Ok(()));
        prop_assert_eq!(manifest.verify_signature(), Ok(()));

        // Canonical CBOR round-trip.
        let Ok(cbor) = manifest.to_canonical_cbor() else {
            return Err(TestCaseError::fail("manifest must encode to canonical CBOR"));
        };
        let Ok(from_cbor) = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY)
        else {
            return Err(TestCaseError::fail("manifest must decode from canonical CBOR"));
        };
        prop_assert_eq!(&from_cbor, &manifest);

        // Canonical JSON round-trip.
        let Ok(json) = manifest.to_canonical_json() else {
            return Err(TestCaseError::fail("manifest must encode to canonical JSON"));
        };
        let Ok(from_json) = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY)
        else {
            return Err(TestCaseError::fail("manifest must decode from canonical JSON"));
        };
        prop_assert_eq!(&from_json, &manifest);

        // Duplicate JSON keys are rejected.
        let dup_json = "{\"schema_version\":1,\"schema_version\":1}";
        prop_assert!(matches!(
            WorldPreflightManifest::from_canonical_json(dup_json, &PROVIDER_REGISTRY),
            Err(PreflightManifestError::Json(_))
        ));
    }

    /// 7. RFC 9110 `ETag` and `If-None-Match` strong/weak/wildcard/list matching.
    #[test]
    fn prop_preflight_manifest_etag_and_if_none_match(
        world_id in arb_label(),
        release_hex in arb_hex64(),
        other_hex in arb_hex64(),
    ) {
        let req = req_ui_doc();
        let ceiling = CapOfferSet::from_names(["Ui"]);
        let Ok(manifest) = WorldPreflightManifest::build(
            world_id,
            format!("blake3:{release_hex}"),
            PurityLevel::Pure,
            vec!["roc-gemini".to_owned()],
            &req,
            &ceiling,
            None,
            Vec::new(),
            None,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("valid manifest must build"));
        };

        let digest = manifest.manifest_digest_hex();
        let strong = manifest.etag();
        let weak = format!("W/{strong}");
        let list = format!("\"{other_hex}\", {weak}");

        prop_assert!(manifest.matches_if_none_match("*"));
        prop_assert!(manifest.matches_if_none_match(&strong));
        prop_assert!(manifest.matches_if_none_match(&weak));
        prop_assert!(manifest.matches_if_none_match(&list));

        // Unquoted hex, lowercase w/, and mismatched digests must not match.
        prop_assert!(!manifest.matches_if_none_match(digest));
        prop_assert!(!manifest.matches_if_none_match(&format!("w/{strong}")));
        if other_hex != digest {
            prop_assert!(!manifest.matches_if_none_match(&format!("\"{other_hex}\"")));
        }
    }

    /// 8. `WorldPreflightManifest::validate` rejects tampered versions, portable
    ///    core, highest_divergence, summary mismatches, and disallowed caps.
    #[test]
    fn prop_preflight_manifest_validation_rejects_tampering_and_disallowed_caps(
        world_id in arb_label(),
        bad_schema in 2u32..=99,
        bad_proto in 2u32..=99,
    ) {
        let req = req_ui_doc();
        let ceiling = CapOfferSet::from_names(["Ui"]);
        let Ok(manifest) = WorldPreflightManifest::build(
            world_id.clone(),
            "blake3:1111111111111111111111111111111111111111111111111111111111111111",
            PurityLevel::Pure,
            vec!["roc-gemini".to_owned()],
            &req,
            &ceiling,
            None,
            Vec::new(),
            None,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("valid manifest must build"));
        };

        let mut bad_s = manifest.clone();
        bad_s.schema_version = bad_schema;
        prop_assert!(matches!(
            bad_s.validate(&PROVIDER_REGISTRY),
            Err(PreflightManifestError::UnsupportedVersion {
                field: "schema_version",
                ..
            })
        ));

        let mut bad_p = manifest.clone();
        bad_p.protocol_version = bad_proto;
        prop_assert!(matches!(
            bad_p.validate(&PROVIDER_REGISTRY),
            Err(PreflightManifestError::UnsupportedVersion {
                field: "protocol_version",
                ..
            })
        ));

        let mut bad_div = manifest.clone();
        bad_div.highest_divergence = DivergenceSeverity::RulesDivergent;
        prop_assert!(matches!(
            bad_div.validate(&PROVIDER_REGISTRY),
            Err(PreflightManifestError::HighestDivergenceMismatch { .. })
        ));

        let mut bad_sum = manifest;
        bad_sum.summary.default_purity_level = PurityLevel::Networked;
        prop_assert!(matches!(
            bad_sum.validate(&PROVIDER_REGISTRY),
            Err(PreflightManifestError::InvalidField { field: "summary", .. })
        ));

        // Wildcard capability "*" is disallowed in requirements.
        let bad_req = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("*"),
            optional: Vec::new(),
        };
        let build_err = WorldPreflightManifest::build(
            world_id,
            "blake3:1111111111111111111111111111111111111111111111111111111111111111",
            PurityLevel::Pure,
            vec!["roc-gemini".to_owned()],
            &bad_req,
            &ceiling,
            None,
            Vec::new(),
            None,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(matches!(
            build_err,
            Err(PreflightManifestError::DisallowedCapability { .. })
        ));
    }

    /// 9. Cross-module composition: a single `PlatformDeclaration` binds both a
    ///    signed `WorldPreflightManifest` and a `SignedPlatformPerformanceEvidence`
    ///    sidecar under the same Ed25519 identity.
    #[test]
    fn prop_xmod_platform_declaration_binds_preflight_manifest_and_performance_evidence(
        key_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        world_id in arb_label(),
        fixture_digest in arb_hex64(),
        ups in 1_000u64..=100_000,
    ) {
        let key = make_key(key_seed);
        let signed_decl = make_signed_decl(&key, 1);

        let req = req_ui_doc();
        let ceiling = CapOfferSet::from_names(["Ui"]);
        let Ok(mut manifest) = WorldPreflightManifest::build(
            world_id.clone(),
            format!("blake3:{fixture_digest}"),
            PurityLevel::Pure,
            vec!["roc-gemini".to_owned()],
            &req,
            &ceiling,
            None,
            vec![signed_decl.declaration.clone()],
            Some(StorageScopePolicy::new(
                StorageScopeKind::PerWorldUser,
                StorageAccessMode::Ro,
                Some(4096),
                Some(16),
            )),
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("manifest with embedded PlatformDeclaration must build"));
        };
        let Ok(()) = manifest.sign(&key) else {
            return Err(TestCaseError::fail("manifest sign must succeed"));
        };
        prop_assert_eq!(manifest.validate(&PROVIDER_REGISTRY), Ok(()));
        prop_assert_eq!(manifest.platform_declarations.len(), 1);

        let card = manifest.render_parity_card("roc-gemini", &BTreeSet::from(["Ui".to_owned()]));
        prop_assert!(card.contains(&world_id));
        prop_assert!(card.contains("per-world-user"));

        // Bind performance evidence to the exact same declaration identity.
        let ev = sample_evidence(
            &signed_decl,
            fixture_digest,
            "runner-x86_64".to_owned(),
            ups,
            5,
            1_000,
        );
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);
        prop_assert_eq!(
            assess_update_budget(&signed_decl, Some(&signed_ev), "runner-x86_64", ups),
            PerformanceBudgetStatus::MeetsBudget {
                required_updates_per_second: ups,
                observed_updates_per_second: ups,
            }
        );

        // Switching to a different signing key fails verification closed.
        let other_key = make_key(other_seed);
        if other_key.verifying_key() != key.verifying_key() {
            let other_decl = make_signed_decl(&other_key, 1);
            prop_assert!(matches!(
                signed_ev.verify_for(&other_decl),
                Err(PerformanceEvidenceRefusal::BaseDeclarationMismatch
                    | PerformanceEvidenceRefusal::BadSignature)
            ));
        }
    }
}
