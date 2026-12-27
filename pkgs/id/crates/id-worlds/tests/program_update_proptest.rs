//! Property-based tests for [`id_worlds::program_update`] (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, BundleRecord, ProgramBundle, ProgramSpec, export, export_with_changelog,
};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, UpdateSummary, check_line, decide_update, discover, http_fetch_capabilities,
    updated_install_record,
};
use id_worlds::world::InstallPolicy;
use id_worlds::world_caps::HttpFetchSource;
use proptest::prelude::*;

const BASE_PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 program update proptest payload";

fn make_bundle(
    name: &str,
    version: u64,
    changelog: Option<&str>,
    author: &SigningKey,
) -> Result<ProgramBundle, id_worlds::program_bundle::BundleError> {
    let mut payload = BASE_PAYLOAD.to_vec();
    payload.extend_from_slice(name.as_bytes());
    payload.extend_from_slice(&version.to_le_bytes());
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    match changelog {
        Some(text) => export_with_changelog(payload, spec, Some(text), author),
        None => export(payload, spec, author),
    }
}

fn arb_policy() -> impl Strategy<Value = InstallPolicy> {
    prop_oneof![Just(InstallPolicy::Pinned), Just(InstallPolicy::Tracking)]
}

fn arb_program_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}"
}

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("http\\.fetch:[a-z]{1,6}\\.example\\.com", 0..6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn check_line_enforces_same_channel_and_strictly_newer_version(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        name_a in arb_program_name(),
        name_b in arb_program_name(),
        v_installed in 1u64..1000,
        v_offered in 1u64..1000,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let Ok(inst_bundle) = make_bundle(&name_a, v_installed, None, &key_a) else {
            prop_assert!(false, "valid spec should export installed bundle");
            return Ok(());
        };
        let Ok(cand_bundle) = make_bundle(&name_b, v_offered, None, &key_b) else {
            prop_assert!(false, "valid spec should export candidate bundle");
            return Ok(());
        };
        let installed = inst_bundle.provenance();
        let res = check_line(&installed, cand_bundle.manifest());

        if seed_a != seed_b || name_a != name_b {
            prop_assert!(matches!(res, Err(UpdateRefusal::WrongLine { .. })), "assertion failed");
        } else if v_offered <= v_installed {
            prop_assert_eq!(
                res,
                Err(UpdateRefusal::NotNewer {
                    installed: v_installed,
                    offered: v_offered,
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn decide_update_applies_iff_tracking_and_zero_breaches(
        author_seed in prop::array::uniform32(any::<u8>()),
        name in arb_program_name(),
        v_installed in 1u64..500,
        v_delta in 1u64..500,
        policy in arb_policy(),
        abi_changed in any::<bool>(),
        installed_caps in arb_cap_set(),
        candidate_caps in arb_cap_set(),
        migration_failed in any::<bool>(),
        changelog_opt in prop_oneof![
            Just(None),
            Just(Some("   \t\n ".to_owned())),
            "[A-Za-z0-9 ,.-]{1,40}".prop_map(Some),
        ],
    ) {
        let key = SigningKey::from_bytes(&author_seed);
        let Ok(inst_bundle) = make_bundle(&name, v_installed, None, &key) else {
            prop_assert!(false, "installed bundle should export");
            return Ok(());
        };
        // Current manifest validation refuses a present-but-blank changelog
        // at export (`check_discovery`: "changelog must not be empty when
        // present"), so a whitespace-only changelog can never reach
        // `decide_update` on a real bundle; the `NO_CHANGELOG` fallback is
        // exercised through the absent-changelog case instead (matching
        // `program_update`'s own in-module proptest, where the blank mode
        // maps to `None`).
        if let Some(text) = changelog_opt.as_deref() {
            if text.trim().is_empty() {
                prop_assert!(
                    make_bundle(&name, v_installed + v_delta, Some(text), &key).is_err(),
                    "whitespace-only changelog should be refused at export"
                );
            }
        }
        let export_changelog = changelog_opt
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        let Ok(cand_bundle) = make_bundle(
            &name,
            v_installed + v_delta,
            export_changelog,
            &key,
        ) else {
            prop_assert!(false, "candidate bundle should export");
            return Ok(());
        };

        let mut installed = inst_bundle.provenance();
        installed.policy = policy;

        let mut manifest = cand_bundle.manifest().clone();
        if abi_changed {
            manifest.abi = AbiDescriptor {
                family: installed.abi.family.clone(),
                version: installed.abi.version.saturating_add(1),
            };
        }

        let probe = if migration_failed {
            MigrationProbe::Failed("state schema mismatch".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let Ok(decision) = decide_update(
            &installed,
            &manifest,
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &probe,
        ) else {
            prop_assert!(false, "newer same-line candidate should not be refused");
            return Ok(());
        };

        let expected_added: BTreeSet<String> =
            candidate_caps.difference(&installed_caps).cloned().collect();
        let summary = decision.summary();

        prop_assert_eq!(summary.policy, policy);
        prop_assert_eq!(&summary.from, &installed.program);
        prop_assert_eq!(&summary.to, &manifest.identity());

        let expected_changelog = changelog_opt
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(NO_CHANGELOG);
        prop_assert_eq!(summary.changelog.as_str(), expected_changelog);

        let expected_breach_count = usize::from(abi_changed)
            + usize::from(!expected_added.is_empty())
            + usize::from(migration_failed);
        prop_assert_eq!(summary.breaches.len(), expected_breach_count);

        for breach in &summary.breaches {
            match breach {
                EnvelopeBreach::AbiChanged { .. } => {
                    prop_assert_eq!(breach.term(), "abi_change");
                }
                EnvelopeBreach::CapabilitiesWidened { added } => {
                    prop_assert_eq!(breach.term(), "capability_widening");
                    prop_assert_eq!(added, &expected_added);
                }
                EnvelopeBreach::MigrationFailed { .. } => {
                    prop_assert_eq!(breach.term(), "migration_failure");
                }
            }
        }

        if policy == InstallPolicy::Tracking && expected_breach_count == 0 {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }

        let Ok(json) = serde_json::to_string(summary) else {
            prop_assert!(false, "UpdateSummary should serialize to JSON");
            return Ok(());
        };
        let Ok(roundtrip) = serde_json::from_str::<UpdateSummary>(&json) else {
            prop_assert!(false, "UpdateSummary should deserialize from JSON");
            return Ok(());
        };
        prop_assert_eq!(&roundtrip, summary);
    }

    #[test]
    fn discover_is_policy_independent_deduplicates_orders_and_isolates_unverified(
        author_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        v_installed in 2u64..10,
        offers in prop::collection::vec((any::<bool>(), any::<bool>(), 1u64..16, any::<bool>()), 0..12),
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let Ok(base) = make_bundle("game", v_installed, None, &author) else {
            prop_assert!(false, "base bundle should export");
            return Ok(());
        };
        let mut tracking = base.provenance();
        tracking.policy = InstallPolicy::Tracking;
        let mut pinned = base.provenance();
        pinned.policy = InstallPolicy::Pinned;

        let mut records: Vec<BundleRecord> = Vec::new();
        let mut tampered_positions: Vec<usize> = Vec::new();

        for (idx, (same_author, same_name, ver, tamper)) in offers.into_iter().enumerate() {
            let signer = if same_author { &author } else { &other };
            let name = if same_name { "game" } else { "other-game" };
            let Ok(bundle) = make_bundle(name, ver, None, signer) else {
                prop_assert!(false, "offered bundle should export");
                return Ok(());
            };
            let mut rec = bundle.record();
            if tamper {
                rec.manifest.push(' ');
                tampered_positions.push(idx);
            }
            records.push(rec);
        }

        let d_tracking = discover(&tracking, &records);
        let d_pinned = discover(&pinned, &records);
        prop_assert_eq!(&d_tracking, &d_pinned);

        let actual_tampered: Vec<usize> =
            d_tracking.unverified.iter().map(|(pos, _)| *pos).collect();
        prop_assert_eq!(actual_tampered, tampered_positions);

        for cand in &d_tracking.candidates {
            prop_assert!(tracking.program.same_channel(cand));
            prop_assert!(cand.version > v_installed);
        }

        for pair in d_tracking.candidates.windows(2) {
            let ord = pair[0]
                .version
                .cmp(&pair[1].version)
                .then_with(|| pair[0].content_hash.cmp(&pair[1].content_hash));
            prop_assert!(ord.is_lt(), "candidates must be strictly ordered and deduplicated");
        }
    }

    #[test]
    fn http_fetch_capabilities_and_updated_install_record_invariants(
        author_seed in prop::array::uniform32(any::<u8>()),
        policy in arb_policy(),
        hosts in prop::collection::vec("[a-z]{1,8}\\.example\\.com", 0..8),
    ) {
        prop_assert!(http_fetch_capabilities(None).is_empty());
        prop_assert!(http_fetch_capabilities(Some(&[])).is_empty());

        let sources: Vec<HttpFetchSource> = hosts
            .iter()
            .map(|h| HttpFetchSource {
                entry: h.clone(),
                capture_lifetime_ms: None,
            })
            .collect();
        let caps = http_fetch_capabilities(Some(&sources));
        let expected: BTreeSet<String> = hosts.iter().map(|h| format!("http.fetch:{h}")).collect();
        prop_assert_eq!(caps, expected);

        let key = SigningKey::from_bytes(&author_seed);
        let Ok(v1) = make_bundle("chess", 1, None, &key) else {
            prop_assert!(false, "v1 should export");
            return Ok(());
        };
        let Ok(v2) = make_bundle("chess", 2, Some("bugfix"), &key) else {
            prop_assert!(false, "v2 should export");
            return Ok(());
        };
        let mut inst = v1.provenance();
        inst.policy = policy;
        let updated = updated_install_record(&inst, &v2);
        prop_assert_eq!(updated.policy, policy);
        prop_assert_eq!(updated.program, v2.provenance().program);
        prop_assert_eq!(updated.abi, v2.provenance().abi);
        prop_assert_eq!(updated.bundle_signature, v2.provenance().bundle_signature);
    }
}
