//! Property-based tests for `id_worlds::program_update` line checks,
//! update envelope breach detection, discovery ordering/deduplication, and
//! policy-preserving install record updates.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export_with_changelog};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, UpdateSummary, check_line, decide_update, discover, http_fetch_capabilities,
    updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use proptest::prelude::*;

const WASM_HEADER: &[u8] = b"\0asm\x01\0\0\0";

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn build_bundle(
    name: &str,
    version: u64,
    author: &SigningKey,
    changelog: Option<&str>,
    salt: u8,
) -> Result<id_worlds::program_bundle::ProgramBundle, TestCaseError> {
    let mut payload = WASM_HEADER.to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    payload.push(salt);
    export_with_changelog(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        changelog,
        author,
    )
    .map_err(|err| TestCaseError::fail(format!("export_with_changelog failed: {err}")))
}

fn provenance_with_policy(
    bundle: &id_worlds::program_bundle::ProgramBundle,
    policy: InstallPolicy,
) -> BundleProvenance {
    let mut prov = bundle.provenance();
    prov.policy = policy;
    prov
}

fn program_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

fn capability_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("http\\.fetch:[a-z]{1,6}", 0..6)
}

fn policy_strategy() -> impl Strategy<Value = InstallPolicy> {
    prop_oneof![Just(InstallPolicy::Pinned), Just(InstallPolicy::Tracking)]
}

proptest! {
    #[test]
    fn check_line_enforces_same_channel_and_strictly_newer_version(
        name in program_name_strategy(),
        other_name in program_name_strategy(),
        installed_ver in 1u64..5_000,
        candidate_ver in 1u64..5_000,
        installed_seed in 1u8..20,
        candidate_seed in 1u8..20,
        policy in policy_strategy(),
    ) {
        let installed_key = signing_key(installed_seed);
        let candidate_key = signing_key(candidate_seed);

        let installed_bundle = build_bundle(&name, installed_ver, &installed_key, None, 1)?;
        let installed = provenance_with_policy(&installed_bundle, policy);

        let same_line_candidate = build_bundle(&name, candidate_ver, &installed_key, None, 2)?;
        let res = check_line(&installed, same_line_candidate.manifest());
        if candidate_ver > installed_ver {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert_eq!(
                res,
                Err(UpdateRefusal::NotNewer {
                    installed: installed_ver,
                    offered: candidate_ver,
                })
            );
        }

        if installed_seed != candidate_seed || name != other_name {
            let foreign_bundle = build_bundle(
                &other_name,
                installed_ver.saturating_add(1),
                &candidate_key,
                None,
                3,
            )?;
            let foreign_res = check_line(&installed, foreign_bundle.manifest());
            prop_assert!(matches!(foreign_res, Err(UpdateRefusal::WrongLine { .. })), "expected Err");
        }
    }

    #[test]
    fn decide_update_applies_iff_tracking_and_zero_breaches_and_roundtrips_json(
        name in program_name_strategy(),
        installed_ver in 1u64..5_000,
        delta in 1u64..500,
        policy in policy_strategy(),
        abi_mismatch in any::<bool>(),
        installed_caps in capability_set_strategy(),
        candidate_caps in capability_set_strategy(),
        migration_reason in prop::option::of("[a-z0-9 _-]{1,24}"),
    ) {
        let key = signing_key(7);
        let installed_bundle = build_bundle(&name, installed_ver, &key, None, 10)?;
        let mut installed = provenance_with_policy(&installed_bundle, policy);
        if abi_mismatch {
            installed.abi.version = installed.abi.version.saturating_add(1);
        }

        let candidate_ver = installed_ver.saturating_add(delta);
        let candidate = build_bundle(&name, candidate_ver, &key, Some("release notes"), 11)?;

        let migration = match &migration_reason {
            Some(reason) => MigrationProbe::Failed(reason.clone()),
            None => MigrationProbe::Passed,
        };

        let decision = decide_update(
            &installed,
            candidate.manifest(),
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &migration,
        )
        .map_err(|err| TestCaseError::fail(format!("unexpected refusal: {err}")))?;

        let expected_added: BTreeSet<String> = candidate_caps
            .difference(&installed_caps)
            .cloned()
            .collect();

        let mut expected_terms = Vec::new();
        if abi_mismatch {
            expected_terms.push("abi_change");
        }
        if !expected_added.is_empty() {
            expected_terms.push("capability_widening");
        }
        if migration_reason.is_some() {
            expected_terms.push("migration_failure");
        }

        let summary = decision.summary();
        let observed_terms: Vec<&'static str> =
            summary.breaches.iter().map(EnvelopeBreach::term).collect();
        prop_assert_eq!(observed_terms, expected_terms.clone());
        prop_assert_eq!(summary.policy, policy);
        prop_assert_eq!(&summary.from, &installed.program);
        prop_assert_eq!(&summary.to, &candidate.manifest().identity());
        prop_assert_eq!(&summary.changelog, "release notes");

        for breach in &summary.breaches {
            if let EnvelopeBreach::CapabilitiesWidened { added } = breach {
                prop_assert_eq!(added, &expected_added);
            }
        }

        if policy == InstallPolicy::Tracking && expected_terms.is_empty() {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }

        let encoded = serde_json::to_string(summary)
            .map_err(|err| TestCaseError::fail(format!("serialize summary failed: {err}")))?;
        let decoded: UpdateSummary = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize summary failed: {err}")))?;
        prop_assert_eq!(&decoded, summary);

        let mut json_val: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse json value failed: {err}")))?;
        if let Some(obj) = json_val.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::Value::Bool(true));
        }
        let strict_res: Result<UpdateSummary, _> = serde_json::from_value(json_val);
        prop_assert!(strict_res.is_err());
    }

    #[test]
    fn decide_update_normalizes_missing_or_blank_changelog_to_no_changelog(
        name in program_name_strategy(),
        installed_ver in 1u64..1_000,
        blank_ws in "[ \t\r\n]{0,8}",
        non_blank in "[a-zA-Z0-9][a-zA-Z0-9 ._-]{0,30}",
    ) {
        let key = signing_key(9);
        let installed_bundle = build_bundle(&name, installed_ver, &key, None, 1)?;
        let installed = provenance_with_policy(&installed_bundle, InstallPolicy::Tracking);
        let empty_caps = BTreeSet::new();
        let req = RequiredCapabilities {
            installed: &empty_caps,
            candidate: &empty_caps,
        };

        let none_candidate = build_bundle(&name, installed_ver + 1, &key, None, 2)?;
        let none_dec = decide_update(&installed, none_candidate.manifest(), req, &MigrationProbe::Passed)
            .map_err(|err| TestCaseError::fail(format!("none_dec failed: {err}")))?;
        prop_assert_eq!(none_dec.summary().changelog.as_str(), NO_CHANGELOG);

        // A blank changelog can never arrive through a real bundle:
        // export refuses Some(blank) at the manifest check
        // (program_bundle.rs check_discovery). Exercise decide_update's
        // own normalisation on a cloned manifest carrying the blank
        // text directly, the pattern production's manifest tests use.
        let blank_bundle = build_bundle(&name, installed_ver + 2, &key, None, 3)?;
        let mut blank_manifest = blank_bundle.manifest().clone();
        blank_manifest.changelog = Some(blank_ws);
        let blank_dec = decide_update(&installed, &blank_manifest, req, &MigrationProbe::Passed)
            .map_err(|err| TestCaseError::fail(format!("blank_dec failed: {err}")))?;
        prop_assert_eq!(blank_dec.summary().changelog.as_str(), NO_CHANGELOG);

        let text_candidate = build_bundle(&name, installed_ver + 3, &key, Some(&non_blank), 4)?;
        let text_dec = decide_update(&installed, text_candidate.manifest(), req, &MigrationProbe::Passed)
            .map_err(|err| TestCaseError::fail(format!("text_dec failed: {err}")))?;
        prop_assert_eq!(text_dec.summary().changelog.as_str(), non_blank.as_str());
    }

    #[test]
    fn discover_sorts_deduplicates_newer_same_line_and_tracks_tampered_indices(
        name in program_name_strategy(),
        installed_ver in 5u64..100,
        newer_offsets in prop::collection::vec(1u64..20, 1..6),
        older_offsets in prop::collection::vec(0u64..5, 0..3),
    ) {
        let author = signing_key(11);
        let foreign_author = signing_key(12);
        let installed_bundle = build_bundle(&name, installed_ver, &author, None, 0)?;
        let pinned = provenance_with_policy(&installed_bundle, InstallPolicy::Pinned);
        let tracking = provenance_with_policy(&installed_bundle, InstallPolicy::Tracking);

        let mut records = Vec::new();
        let mut expected_unverified_positions = Vec::new();

        for (idx, off) in newer_offsets.iter().enumerate() {
            let bundle = build_bundle(&name, installed_ver + off, &author, None, 1)?;
            records.push(bundle.record());
            if idx == 0 {
                // Duplicate identical verified record to test deduplication.
                records.push(bundle.record());
            }
        }
        for off in &older_offsets {
            let bundle = build_bundle(&name, installed_ver.saturating_sub(*off).max(1), &author, None, 2)?;
            records.push(bundle.record());
        }
        // Foreign line newer release should be ignored (not a candidate, not unverified).
        let foreign = build_bundle(&name, installed_ver + 50, &foreign_author, None, 3)?;
        records.push(foreign.record());

        // Tampered record should be reported in unverified with its exact position.
        let mut tampered = build_bundle(&name, installed_ver + 60, &author, None, 4)?.record();
        tampered.bundle_signature = "0".repeat(tampered.bundle_signature.len());
        expected_unverified_positions.push(records.len());
        records.push(tampered);

        let disc_pinned = discover(&pinned, &records);
        let disc_tracking = discover(&tracking, &records);
        prop_assert_eq!(&disc_pinned, &disc_tracking);

        let unverified_positions: Vec<usize> = disc_pinned.unverified.iter().map(|(pos, _)| *pos).collect();
        prop_assert_eq!(unverified_positions, expected_unverified_positions);

        let unique_expected_versions: BTreeSet<u64> = newer_offsets
            .iter()
            .map(|off| installed_ver + off)
            .collect();
        let observed_versions: Vec<u64> = disc_pinned.candidates.iter().map(|id| id.version).collect();
        let expected_sorted: Vec<u64> = unique_expected_versions.into_iter().collect();
        prop_assert_eq!(observed_versions, expected_sorted);
    }

    #[test]
    fn updated_install_record_preserves_policy_and_adopts_candidate_provenance(
        name in program_name_strategy(),
        installed_ver in 1u64..1_000,
        delta in 1u64..100,
        policy in policy_strategy(),
    ) {
        let key = signing_key(15);
        let installed_bundle = build_bundle(&name, installed_ver, &key, None, 1)?;
        let installed = provenance_with_policy(&installed_bundle, policy);
        let candidate = build_bundle(&name, installed_ver + delta, &key, Some("v2"), 2)?;

        let updated = updated_install_record(&installed, &candidate);
        let expected_candidate_prov = candidate.provenance();

        prop_assert_eq!(updated.policy, policy);
        prop_assert_eq!(updated.program, expected_candidate_prov.program);
        prop_assert_eq!(updated.abi, expected_candidate_prov.abi);
        prop_assert_eq!(updated.bundle_signature, expected_candidate_prov.bundle_signature);
        prop_assert!(http_fetch_capabilities(None).is_empty());
        prop_assert!(http_fetch_capabilities(Some(&[])).is_empty());
    }
}
