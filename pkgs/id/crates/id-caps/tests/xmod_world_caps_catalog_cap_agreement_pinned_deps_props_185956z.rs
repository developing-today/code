//! Cross-module property-based tests for `world_caps/catalog.rs`,
//! `cap_agreement.rs`, and `pinned_deps.rs` (Run 132 / `185956z`).
//!
//! Covers:
//! - `world_caps/catalog.rs`: `CATALOG`, `PRODUCTION_CATALOG_ENTRIES`,
//!   `CATALOG_ENTRIES`, `ProviderRegistry`, default ceiling invariants,
//!   and unknown-capability rejection.
//! - `cap_agreement.rs`: `SessionCapabilityAgreement`, `SessionCapInspection`,
//!   `verify_integrity`, `matches_peer`, `diff_agreements`, and
//!   `evaluate_approval_policy` under `SilentNarrowingPolicy`.
//! - `pinned_deps.rs`: `PinnedDeps`, `VerifiedClosure`, `DepRead`,
//!   `UrlImport`, `RequirementStatus`, early-cutoff `closure_key`, and
//!   fail-closed digest verification.

use std::collections::BTreeMap;

use id_caps::cap_agreement::{
    AgreementVerificationError, ApprovalDecision, ConsentTrigger, InspectionError,
    SESSION_AGREEMENT_SCHEMA_VERSION, SessionAgreementError, SessionCapInspection,
    SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant};
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, DefaultCeiling, MAX_NAME_BYTES, PRODUCTION_CATALOG_ENTRIES,
    ProviderRegistry, ProviderSide,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn content_id(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|err| TestCaseError::fail(format!("ContentId::of_bytes failed: {err}")))
}

fn make_agreement(
    world_id: &str,
    caps: &[&str],
    specs: Vec<String>,
    server_bundle_hash: Option<[u8; 32]>,
    agreed_at_seq: u64,
    outcome_digest: [u8; 32],
) -> Result<SessionCapabilityAgreement, TestCaseError> {
    let mut granted = BTreeMap::new();
    for cap in caps {
        granted.insert(
            (*cap).to_owned(),
            NarrowedCapGrant {
                cap: (*cap).to_owned(),
                params: BTreeMap::new(),
            },
        );
    }
    let outcome = EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: outcome_digest,
    };
    SessionCapabilityAgreement::from_outcome(
        world_id,
        "sha256:release-185956z",
        "linux-x86_64",
        &outcome,
        specs,
        server_bundle_hash,
        agreed_at_seq,
    )
    .map_err(|err| TestCaseError::fail(format!("from_outcome failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Suite 1 (`world_caps/catalog.rs`): Every catalog entry obeys name-length,
    /// version, uniqueness, ordering, and registry-lookup invariants, and
    /// outward-facing providers remain `DefaultCeiling::Excluded`.
    #[test]
    fn prop_world_caps_catalog_invariants_and_registry_lookup(
        idx_raw in any::<usize>(),
    ) {
        let registry = ProviderRegistry::new(CATALOG_ENTRIES);
        prop_assert!(!CATALOG_ENTRIES.is_empty());
        prop_assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), CATALOG.len());

        let idx = idx_raw % CATALOG_ENTRIES.len();
        let entry = &CATALOG_ENTRIES[idx];
        prop_assert!(!entry.name.is_empty());
        prop_assert!(entry.name.len() <= MAX_NAME_BYTES);
        prop_assert!(entry.version >= 1);
        prop_assert_eq!(registry.get(entry.name), Some(entry));

        let prod_idx = idx_raw % PRODUCTION_CATALOG_ENTRIES.len();
        prop_assert_eq!(PRODUCTION_CATALOG_ENTRIES[prod_idx].name, CATALOG[prod_idx]);

        // Uniqueness across all assembled entries.
        let names = registry.catalog_names();
        prop_assert_eq!(names.len(), CATALOG_ENTRIES.len());

        // Sensitive outward-facing providers must stay excluded from default ceilings.
        for excluded_name in ["http.fetch", "notify"] {
            if let Some(manifest) = registry.get(excluded_name) {
                prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
            }
        }
    }

    /// Suite 2 (`world_caps/catalog.rs`): Unknown capability names never resolve
    /// in `ProviderRegistry` and every production catalog entry is host-side.
    #[test]
    fn prop_world_caps_catalog_unknown_names_never_resolve_and_host_client_partition(
        suffix in "[a-z0-9_-]{1,24}",
        prod_idx_raw in any::<usize>(),
    ) {
        let registry = ProviderRegistry::new(CATALOG_ENTRIES);
        let unknown = format!("xmod-nonexistent-185956z.{suffix}");
        prop_assert_eq!(registry.get(&unknown), None);

        let prod_idx = prod_idx_raw % PRODUCTION_CATALOG_ENTRIES.len();
        prop_assert_eq!(PRODUCTION_CATALOG_ENTRIES[prod_idx].side, ProviderSide::Host);
    }

    /// Suite 3 (`cap_agreement.rs`): `SessionCapabilityAgreement` canonically
    /// sorts/dedups specializations, verifies integrity and peer match, and fails
    /// closed on schema version or digest tampering.
    #[test]
    fn prop_cap_agreement_integrity_and_peer_confirmation(
        agreed_seq in 0_u64..100_000_u64,
        digest_byte in any::<u8>(),
        spec_a in "[a-z]{2,8}",
        spec_b in "[a-z]{2,8}",
    ) {
        let specs = vec![spec_b.clone(), spec_a.clone(), spec_b];
        let agreement = make_agreement(
            "world-agree-1",
            &["time.now", "chat.say"],
            specs,
            Some([digest_byte; 32]),
            agreed_seq,
            [digest_byte.wrapping_add(1); 32],
        )?;

        prop_assert_eq!(agreement.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
        prop_assert_eq!(agreement.agreement_hash_hex().len(), 64);
        prop_assert!(agreement.verify_integrity().is_ok());
        prop_assert!(agreement.matches_peer(&agreement.clone()).is_ok());

        // Active specializations must be strictly sorted with no duplicates.
        prop_assert!(
            !agreement
                .active_specializations
                .windows(2)
                .any(|w| w[0] >= w[1])
        );

        // Tampering schema_version fails closed.
        let mut bad_ver = agreement.clone();
        bad_ver.schema_version = SESSION_AGREEMENT_SCHEMA_VERSION.saturating_add(1);
        prop_assert_eq!(
            bad_ver.verify_integrity(),
            Err(AgreementVerificationError::UnsupportedSchemaVersion {
                found: SESSION_AGREEMENT_SCHEMA_VERSION.saturating_add(1),
            })
        );

        // Tampering agreed_at_seq without recomputing hash fails closed with DigestMismatch.
        let mut tampered = agreement.clone();
        tampered.agreed_at_seq = agreed_seq.wrapping_add(1);
        prop_assert!(matches!(
            tampered.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ), "expected Err(AgreementVerificationError::DigestMismatch)");
        prop_assert!(matches!(
            agreement.matches_peer(&tampered),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ), "expected Err(AgreementVerificationError::DigestMismatch)");
    }

    /// Suite 4 (`cap_agreement.rs`): `from_outcome` rejects empty/whitespace
    /// identifiers and `SessionCapInspection::verify` rejects ungranted invocations.
    #[test]
    fn prop_cap_agreement_from_outcome_rejects_empty_identifiers_and_inspection_drift(
        spaces in 0_usize..6_usize,
        invocations in 0_u64..1_000_u64,
        ungranted_suffix in "[a-z0-9_]{1,12}",
    ) {
        let blank = " ".repeat(spaces);
        let outcome = EvalOutcome::Satisfied {
            granted: BTreeMap::new(),
            optional_status: Vec::new(),
            agreement_digest: [9_u8; 32],
        };
        prop_assert_eq!(
            SessionCapabilityAgreement::from_outcome(
                blank.clone(),
                "sha256:rel",
                "linux",
                &outcome,
                Vec::new(),
                None,
                1,
            ),
            Err(SessionAgreementError::EmptyField { field: "world_id" })
        );
        prop_assert_eq!(
            SessionCapabilityAgreement::from_outcome(
                "world-1",
                blank.clone(),
                "linux",
                &outcome,
                Vec::new(),
                None,
                1,
            ),
            Err(SessionAgreementError::EmptyField {
                field: "release_digest",
            })
        );
        prop_assert_eq!(
            SessionCapabilityAgreement::from_outcome(
                "world-1",
                "sha256:rel",
                blank,
                &outcome,
                Vec::new(),
                None,
                1,
            ),
            Err(SessionAgreementError::EmptyField {
                field: "client_platform",
            })
        );

        let agreement = make_agreement("world-inspect", &["time.now"], Vec::new(), None, 5, [3; 32])?;
        let mut ok_counts = BTreeMap::new();
        ok_counts.insert(String::from("time.now"), invocations);
        let ok_inspection = SessionCapInspection {
            agreement: agreement.clone(),
            invocation_counts: ok_counts,
        };
        prop_assert!(ok_inspection.verify().is_ok());

        let ungranted = format!("ungranted.{ungranted_suffix}");
        let mut bad_counts = BTreeMap::new();
        bad_counts.insert(ungranted.clone(), 1);
        let bad_inspection = SessionCapInspection {
            agreement,
            invocation_counts: bad_counts,
        };
        prop_assert_eq!(
            bad_inspection.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked { cap: ungranted })
        );
    }

    /// Suite 5 (`cap_agreement.rs`): `evaluate_approval_policy` auto-approves
    /// equivalence and strict narrowing (`must_rebaseline: true`), while requiring
    /// explicit consent on added capabilities or tampered integrity.
    #[test]
    fn prop_cap_agreement_diff_and_silent_narrowing_policy_fail_closed(
        seq in 1_u64..10_000_u64,
        digest_byte in any::<u8>(),
    ) {
        let policy = SilentNarrowingPolicy::default();
        let base = make_agreement(
            "world-diff",
            &["time.now", "chat.say"],
            Vec::new(),
            None,
            seq,
            [digest_byte; 32],
        )?;
        let narrowed = make_agreement(
            "world-diff",
            &["time.now"],
            Vec::new(),
            None,
            seq.saturating_add(1),
            [digest_byte; 32],
        )?;
        let widened = make_agreement(
            "world-diff",
            &["time.now", "chat.say", "http.fetch"],
            Vec::new(),
            None,
            seq.saturating_add(2),
            [digest_byte; 32],
        )?;

        // Equivalence auto-approves.
        let eq_decision = evaluate_approval_policy(&base, &base, None, None, None, &policy);
        prop_assert!(matches!(eq_decision, ApprovalDecision::AutoApproveEquivalent { .. }), "expected ApprovalDecision::AutoApproveEquivalent");
        prop_assert!(eq_decision.is_auto_approved());

        // Strict narrowing auto-approves with must_rebaseline = true.
        let narrow_decision = evaluate_approval_policy(&base, &narrowed, None, None, None, &policy);
        prop_assert!(matches!(
            narrow_decision,
            ApprovalDecision::AutoApproveSilentNarrowing {
                must_rebaseline: true,
                ..
            }
        ), "expected ApprovalDecision::AutoApproveSilentNarrowing");
        prop_assert!(narrow_decision.is_auto_approved());

        // Widening (adding http.fetch) requires explicit consent.
        let widen_decision = evaluate_approval_policy(&base, &widened, None, None, None, &policy);
        prop_assert!(!widen_decision.is_auto_approved());
        if let ApprovalDecision::RequireExplicitConsent { triggers, .. } = widen_decision {
            prop_assert!(triggers.contains(&ConsentTrigger::CapabilityAdded {
                cap: String::from("http.fetch"),
            }), "expected CapabilityAdded trigger for http.fetch");
        } else {
            return Err(TestCaseError::fail("expected RequireExplicitConsent on widening"));
        }

        // Tampered candidate agreement fails closed with IntegrityInvalid.
        let mut tampered = base.clone();
        tampered.agreement_hash[0] ^= 0xFF;
        let bad_decision = evaluate_approval_policy(&base, &tampered, None, None, None, &policy);
        prop_assert!(!bad_decision.is_auto_approved());
        if let ApprovalDecision::RequireExplicitConsent { triggers, .. } = bad_decision {
            prop_assert!(triggers.contains(&ConsentTrigger::IntegrityInvalid { side: "candidate" }), "expected IntegrityInvalid trigger for candidate");
        } else {
            return Err(TestCaseError::fail("expected RequireExplicitConsent on tampered candidate"));
        }
    }

    /// Suite 6 (`pinned_deps.rs`): `PinnedDeps` enforces name bounds, rejects
    /// control characters and non-digest TOML pins, and round-trips valid manifests.
    #[test]
    fn prop_pinned_deps_name_bounds_and_toml_rejection(
        dep_name in "[a-z][a-z0-9_-]{0,20}",
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let cid = content_id(&payload)?;

        // Empty name, control-char name, and oversized name fail closed.
        prop_assert_eq!(
            PinnedDeps::new([(String::new(), cid)]),
            Err(PinnedDepError::BadName)
        );
        prop_assert_eq!(
            PinnedDeps::new([(String::from("bad\nname"), cid)]),
            Err(PinnedDepError::BadName)
        );
        let too_long = "a".repeat(MAX_DEP_NAME_BYTES + 1);
        prop_assert_eq!(
            PinnedDeps::new([(too_long, cid)]),
            Err(PinnedDepError::BadName)
        );

        // Manifest without [dependencies.pinned] yields empty set.
        let empty = PinnedDeps::from_toml("[package]\nname = \"demo\"\n")
            .map_err(|err| TestCaseError::fail(format!("empty toml: {err}")))?;
        prop_assert!(empty.pins().is_empty());

        // Non-digest pin string in TOML is refused with NotADigest.
        let bad_toml = format!("[dependencies.pinned]\n{dep_name} = \"not-a-content-id\"\n");
        prop_assert_eq!(
            PinnedDeps::from_toml(&bad_toml),
            Err(PinnedDepError::NotADigest {
                name: dep_name.clone(),
            })
        );

        // Valid full ContentId TOML parses cleanly.
        let good_toml = format!("[dependencies.pinned]\n{dep_name} = \"{cid}\"\n");
        let parsed = PinnedDeps::from_toml(&good_toml)
            .map_err(|err| TestCaseError::fail(format!("good toml: {err}")))?;
        prop_assert_eq!(parsed.pins().get(&dep_name), Some(&cid));
    }

    /// Suite 7 (`pinned_deps.rs`): `PinnedDeps::verify` enforces complete byte
    /// verification, isolates `DepRead` to pinned deps, and produces an
    /// early-cutoff `closure_key` sensitive to program and dependency digests.
    #[test]
    fn prop_pinned_deps_verify_closure_isolation_and_early_cutoff_key(
        prog_a in prop::collection::vec(any::<u8>(), 1..32),
        prog_b in prop::collection::vec(any::<u8>(), 1..32),
        dep_bytes in prop::collection::vec(any::<u8>(), 1..64),
        other_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let prog_id_a = content_id(&prog_a)?;
        let prog_id_b = content_id(&prog_b)?;
        let dep_id = content_id(&dep_bytes)?;
        let other_id = content_id(&other_bytes)?;
        let dispatch = ProfileDispatch::default();

        let deps = PinnedDeps::new([(String::from("corelib"), dep_id)])
            .map_err(|err| TestCaseError::fail(format!("PinnedDeps::new: {err}")))?;

        // Missing bytes fail closed.
        prop_assert_eq!(
            deps.verify(&prog_id_a, &dispatch, |_| None),
            Err(PinnedDepError::Missing {
                name: String::from("corelib"),
            })
        );

        // Corrupted bytes fail closed with Mismatch.
        let mut corrupted = dep_bytes.clone();
        corrupted[0] ^= 0xFF;
        prop_assert_eq!(
            deps.verify(&prog_id_a, &dispatch, |_| Some(corrupted.clone())),
            Err(PinnedDepError::Mismatch {
                name: String::from("corelib"),
            })
        );

        // Valid bytes verify and DepRead serves only pinned entries.
        let closure_a = deps
            .verify(&prog_id_a, &dispatch, |want| {
                if *want == dep_id {
                    Some(dep_bytes.clone())
                } else {
                    None
                }
            })
            .map_err(|err| TestCaseError::fail(format!("verify a: {err}")))?;
        let read = closure_a.dep_read();
        prop_assert_eq!(read.by_name("corelib"), Some(dep_bytes.as_slice()));
        prop_assert_eq!(read.by_digest(&dep_id), Some(dep_bytes.as_slice()));
        prop_assert_eq!(read.by_name("ambient"), None);
        if other_id != dep_id {
            prop_assert_eq!(read.by_digest(&other_id), None);
        }

        // Early-cutoff key determinism and program sensitivity.
        let closure_b = deps
            .verify(&prog_id_b, &dispatch, |want| {
                if *want == dep_id {
                    Some(dep_bytes.clone())
                } else {
                    None
                }
            })
            .map_err(|err| TestCaseError::fail(format!("verify b: {err}")))?;
        if prog_id_a == prog_id_b {
            prop_assert_eq!(closure_a.closure_key(), closure_b.closure_key());
        } else {
            prop_assert_ne!(closure_a.closure_key(), closure_b.closure_key());
        }
    }

    /// Suite 8 (`pinned_deps.rs`): `UrlImport` starts `DeclaredNotChecked`,
    /// stays unchecked on byte mismatch, and transitions to `Verified` only on
    /// matching bytes.
    #[test]
    fn prop_url_import_starts_unchecked_and_transitions_only_on_matching_bytes(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        path_seg in "[a-z0-9]{1,12}",
    ) {
        let url = format!("https://example.org/libs/{path_seg}.roc");
        let cid = content_id(&payload)?;
        let cid_text = cid.to_string();
        let dispatch = ProfileDispatch::default();

        prop_assert_eq!(
            UrlImport::new(&url, "main-branch"),
            Err(PinnedDepError::NotADigest { name: url.clone() })
        );

        let mut import = UrlImport::new(&url, &cid_text)
            .map_err(|err| TestCaseError::fail(format!("UrlImport::new: {err}")))?;
        prop_assert_eq!(import.url(), url.as_str());
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        let mut wrong = payload.clone();
        wrong[0] ^= 0xAA;
        prop_assert_eq!(
            import.verify(&dispatch, &wrong),
            Err(PinnedDepError::Mismatch { name: url })
        );
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        import
            .verify(&dispatch, &payload)
            .map_err(|err| TestCaseError::fail(format!("UrlImport::verify: {err}")))?;
        prop_assert_eq!(import.status(), RequirementStatus::Verified);
    }

    /// Suite 9 (Cross-module bridge): Binds a `VerifiedClosure::closure_key()`
    /// from `pinned_deps.rs` and a real catalog capability from
    /// `world_caps/catalog.rs` into `SessionCapabilityAgreement` (`cap_agreement.rs`)
    /// and verifies disclosure diffing and peer-mismatch detection on dep mutation.
    #[test]
    fn prop_xmod_catalog_agreement_and_pinned_deps_disclosure_and_closure_binding(
        cat_idx_raw in any::<usize>(),
        dep_bytes in prop::collection::vec(any::<u8>(), 1..48),
        seq in 1_u64..1_000_u64,
    ) {
        let registry = ProviderRegistry::new(CATALOG_ENTRIES);
        let prod_entry = &PRODUCTION_CATALOG_ENTRIES[cat_idx_raw % PRODUCTION_CATALOG_ENTRIES.len()];
        let dispatch = ProfileDispatch::default();
        let prog_id = content_id(b"xmod-program-185956z")?;

        let dep_id_a = content_id(&dep_bytes)?;
        let deps_a = PinnedDeps::new([(String::from("pkg"), dep_id_a)])
            .map_err(|err| TestCaseError::fail(format!("deps_a: {err}")))?;
        let closure_a = deps_a
            .verify(&prog_id, &dispatch, |_| Some(dep_bytes.clone()))
            .map_err(|err| TestCaseError::fail(format!("closure_a: {err}")))?;

        let mut dep_bytes_b = dep_bytes;
        dep_bytes_b[0] ^= 0x55;
        let dep_id_b = content_id(&dep_bytes_b)?;
        let deps_b = PinnedDeps::new([(String::from("pkg"), dep_id_b)])
            .map_err(|err| TestCaseError::fail(format!("deps_b: {err}")))?;
        let closure_b = deps_b
            .verify(&prog_id, &dispatch, |_| Some(dep_bytes_b.clone()))
            .map_err(|err| TestCaseError::fail(format!("closure_b: {err}")))?;

        let agree_a = make_agreement(
            "world-xmod-185956z",
            &[prod_entry.name],
            Vec::new(),
            Some(*closure_a.closure_key()),
            seq,
            [11_u8; 32],
        )?;
        let agree_b = make_agreement(
            "world-xmod-185956z",
            &[prod_entry.name],
            Vec::new(),
            Some(*closure_b.closure_key()),
            seq,
            [11_u8; 32],
        )?;

        // Same granted catalog capability => zero disclosure-class expansion in diff.
        let diff = diff_agreements(&agree_a, &agree_b, Some(&registry));
        prop_assert!(diff.is_equivalent());
        if let Some(ref d_diff) = diff.disclosure_diff {
            prop_assert!(!d_diff.triggers());
        }

        // Changing pinned dependency bytes changes closure_key -> agreement_hash -> PeerMismatch.
        prop_assert_ne!(agree_a.agreement_hash, agree_b.agreement_hash);
        prop_assert_eq!(
            agree_a.matches_peer(&agree_b),
            Err(AgreementVerificationError::PeerMismatch {
                local: agree_a.agreement_hash,
                peer: agree_b.agreement_hash,
            })
        );
    }
}
