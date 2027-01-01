//! Property-based audit tests for `id_worlds::program_update`.
//!
//! Covers same-line / strictly-newer checks, policy and envelope breach
//! classification, changelog fallback, install record provenance updates,
//! discovery deduplication/ordering/verification, and `UpdateSummary` JSON
//! round-tripping.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, ProgramBundle, ProgramSpec, export, export_with_changelog,
};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, UpdateSummary, check_line, decide_update, discover, http_fetch_capabilities,
    updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use proptest::prelude::*;

fn signing_key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn build_bundle(
    name: &str,
    version: u64,
    changelog: Option<&str>,
    key: &SigningKey,
) -> Result<ProgramBundle, TestCaseError> {
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    let payload = format!("payload-{name}-v{version}").into_bytes();
    let res = match changelog {
        Some(notes) => export_with_changelog(payload, spec, Some(notes), key),
        None => export(payload, spec, key),
    };
    res.map_err(|err| TestCaseError::fail(format!("export failed for {name} v{version}: {err}")))
}

fn install_provenance(
    name: &str,
    version: u64,
    policy: InstallPolicy,
    key: &SigningKey,
) -> Result<BundleProvenance, TestCaseError> {
    let bundle = build_bundle(name, version, None, key)?;
    let mut prov = bundle.provenance();
    prov.policy = policy;
    Ok(prov)
}

fn cap_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(vec![
            "storage".to_owned(),
            "net".to_owned(),
            "clock".to_owned(),
            "http.fetch:api.example.com".to_owned(),
            "ws.connect:wss.example.com".to_owned(),
        ]),
        0..=5,
    )
}

fn name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "chess".to_owned(),
        "checkers".to_owned(),
        "go-board".to_owned(),
        "tetris".to_owned(),
        "snake".to_owned(),
    ])
}

proptest! {
    #[test]
    fn check_line_enforces_strictly_newer_version_on_same_line(
        name in name_strategy(),
        key_seed in 1u8..=200u8,
        v_inst in 1u64..=100u64,
        v_cand in 1u64..=100u64,
        pinned in any::<bool>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let policy = if pinned { InstallPolicy::Pinned } else { InstallPolicy::Tracking };
        let installed = install_provenance(&name, v_inst, policy, &key)?;
        let candidate = build_bundle(&name, v_cand, None, &key)?;

        let result = check_line(&installed, candidate.manifest());
        if v_cand > v_inst {
            prop_assert_eq!(result, Ok(()));
        } else {
            prop_assert_eq!(
                result,
                Err(UpdateRefusal::NotNewer {
                    installed: v_inst,
                    offered: v_cand,
                })
            );
        }
    }

    #[test]
    fn check_line_refuses_wrong_author_or_wrong_name(
        inst_name in name_strategy(),
        cand_name in name_strategy(),
        inst_seed in 1u8..=100u8,
        cand_seed in 1u8..=100u8,
        v_inst in 1u64..=50u64,
        v_cand in 51u64..=100u64,
    ) {
        prop_assume!(inst_name != cand_name || inst_seed != cand_seed);
        let inst_key = signing_key_from_seed(inst_seed);
        let cand_key = signing_key_from_seed(cand_seed);
        let installed = install_provenance(&inst_name, v_inst, InstallPolicy::Tracking, &inst_key)?;
        let candidate = build_bundle(&cand_name, v_cand, None, &cand_key)?;

        let result = check_line(&installed, candidate.manifest());
        prop_assert!(matches!(result, Err(UpdateRefusal::WrongLine { .. })), "expected Err");
    }

    #[test]
    fn decide_update_enforces_policy_and_envelope_breach_matrix(
        name in name_strategy(),
        key_seed in 1u8..=100u8,
        v_inst in 1u64..=50u64,
        delta in 1u64..=20u64,
        pinned in any::<bool>(),
        abi_changed in any::<bool>(),
        inst_caps in cap_strategy(),
        cand_caps in cap_strategy(),
        migration_failed in any::<bool>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let policy = if pinned { InstallPolicy::Pinned } else { InstallPolicy::Tracking };
        let mut installed = install_provenance(&name, v_inst, policy, &key)?;
        if abi_changed {
            installed.abi = AbiDescriptor {
                family: installed.abi.family.clone(),
                version: installed.abi.version.wrapping_add(1),
            };
        }
        let candidate = build_bundle(&name, v_inst + delta, None, &key)?;
        let migration = if migration_failed {
            MigrationProbe::Failed("state schema incompatible".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let decision = decide_update(
            &installed,
            candidate.manifest(),
            RequiredCapabilities {
                installed: &inst_caps,
                candidate: &cand_caps,
            },
            &migration,
        )
        .map_err(|err| TestCaseError::fail(format!("unexpected refusal: {err}")))?;

        let expected_added: BTreeSet<String> = cand_caps.difference(&inst_caps).cloned().collect();
        let mut expected_terms = Vec::new();
        if abi_changed {
            expected_terms.push("abi_change");
        }
        if !expected_added.is_empty() {
            expected_terms.push("capability_widening");
        }
        if migration_failed {
            expected_terms.push("migration_failure");
        }

        let summary = decision.summary();
        let actual_terms: Vec<&str> = summary.breaches.iter().map(EnvelopeBreach::term).collect();
        prop_assert_eq!(&actual_terms, &expected_terms);
        prop_assert_eq!(summary.policy, policy);
        prop_assert_eq!(&summary.from, &installed.program);
        prop_assert_eq!(&summary.to, &candidate.identity());

        if let Some(EnvelopeBreach::CapabilitiesWidened { added }) = summary
            .breaches
            .iter()
            .find(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { .. }))
        {
            prop_assert_eq!(added, &expected_added);
        }

        let should_auto_apply = !pinned && expected_terms.is_empty();
        if should_auto_apply {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }
    }

    #[test]
    fn decide_update_surfaces_changelog_or_fallback(
        name in name_strategy(),
        key_seed in 1u8..=100u8,
        v_inst in 1u64..=20u64,
        notes in "[a-zA-Z0-9 .,;:-]{1,40}",
        include_notes in any::<bool>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let installed = install_provenance(&name, v_inst, InstallPolicy::Tracking, &key)?;
        let candidate = build_bundle(
            &name,
            v_inst + 1,
            // A present-but-blank changelog is refused at export
            // (program_bundle manifest check: "changelog must not be
            // empty when present"), so blank notes take the same None
            // path as excluded notes — the fallback asserted below.
            if include_notes && !notes.trim().is_empty() { Some(notes.as_str()) } else { None },
            &key,
        )?;
        let empty = BTreeSet::new();
        let decision = decide_update(
            &installed,
            candidate.manifest(),
            RequiredCapabilities {
                installed: &empty,
                candidate: &empty,
            },
            &MigrationProbe::Passed,
        )
        .map_err(|err| TestCaseError::fail(format!("unexpected refusal: {err}")))?;

        let expected = if include_notes && !notes.trim().is_empty() {
            notes.as_str()
        } else {
            NO_CHANGELOG
        };
        prop_assert_eq!(decision.summary().changelog.as_str(), expected);
    }

    #[test]
    fn updated_install_record_preserves_policy_and_updates_provenance(
        name in name_strategy(),
        key_seed in 1u8..=100u8,
        v_inst in 1u64..=50u64,
        delta in 1u64..=10u64,
        pinned in any::<bool>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let policy = if pinned { InstallPolicy::Pinned } else { InstallPolicy::Tracking };
        let installed = install_provenance(&name, v_inst, policy, &key)?;
        let next = build_bundle(&name, v_inst + delta, None, &key)?;

        let updated = updated_install_record(&installed, &next);
        prop_assert_eq!(updated.policy, policy);
        prop_assert_eq!(updated.program, next.identity());
        prop_assert_eq!(updated.abi, next.provenance().abi);
        prop_assert_eq!(updated.bundle_signature, next.provenance().bundle_signature);
    }

    #[test]
    fn discover_filters_deduplicates_sorts_and_flags_tampered_records(
        key_seed in 1u8..=100u8,
        v_inst in 5u64..=20u64,
        offered_versions in prop::collection::vec(1u64..=30u64, 0..=8),
        include_tampered in any::<bool>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let other_key = signing_key_from_seed(key_seed.wrapping_add(1).max(1));
        let installed = install_provenance("chess", v_inst, InstallPolicy::Pinned, &key)?;

        let mut records = Vec::new();
        let mut expected_newer = BTreeSet::new();

        for &ver in &offered_versions {
            let bundle = build_bundle("chess", ver, None, &key)?;
            records.push(bundle.record());
            if ver > v_inst {
                expected_newer.insert(ver);
            }
        }

        // Foreign name and foreign author should be silently filtered out.
        records.push(build_bundle("checkers", v_inst + 10, None, &key)?.record());
        records.push(build_bundle("chess", v_inst + 11, None, &other_key)?.record());

        let tampered_index = if include_tampered {
            let idx = records.len();
            let mut bad = build_bundle("chess", v_inst + 12, None, &key)?.record();
            bad.manifest = bad.manifest.replace("\"chess\"", "\"chesz\"");
            records.push(bad);
            Some(idx)
        } else {
            None
        };

        let discovery = discover(&installed, &records);
        let actual_versions: Vec<u64> = discovery.candidates.iter().map(|c| c.version).collect();
        let expected_versions: Vec<u64> = expected_newer.into_iter().collect();
        prop_assert_eq!(actual_versions, expected_versions);

        match tampered_index {
            Some(idx) => {
                prop_assert_eq!(discovery.unverified.len(), 1);
                prop_assert_eq!(discovery.unverified[0].0, idx);
            }
            None => {
                prop_assert!(discovery.unverified.is_empty());
            }
        }
    }
}

#[test]
fn update_summary_json_roundtrips_and_rejects_unknown_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let key = signing_key_from_seed(7);
    let installed = install_provenance("chess", 1, InstallPolicy::Tracking, &key)
        .map_err(|err| err.to_string())?;
    let next =
        build_bundle("chess", 2, Some("minor polish"), &key).map_err(|err| err.to_string())?;
    let empty = BTreeSet::new();
    let decision = decide_update(
        &installed,
        next.manifest(),
        RequiredCapabilities {
            installed: &empty,
            candidate: &empty,
        },
        &MigrationProbe::Passed,
    )?;

    let summary = decision.summary();
    let encoded = serde_json::to_string(summary)?;
    let decoded: UpdateSummary = serde_json::from_str(&encoded)?;
    assert_eq!(&decoded, summary);

    let mut value: serde_json::Value = serde_json::from_str(&encoded)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "unexpected_extra_field".to_owned(),
            serde_json::Value::Bool(true),
        );
    }
    let reject = serde_json::from_value::<UpdateSummary>(value);
    assert!(reject.is_err());
    assert!(http_fetch_capabilities(None).is_empty());
    Ok(())
}
