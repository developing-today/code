//! Cross-module property-based tests for `program_gallery`, `program_gallery_admission`,
//! and `program_update` (run 20261223-133354, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{AbiDescriptor, ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchQuery,
};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionConfig, AdmissionPosture, ReasonClass,
};
use id_worlds::program_registry::{AdmitAuthors, Registry};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, decide_update, discover, updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn posture_strategy() -> impl Strategy<Value = AdmissionPosture> {
    prop_oneof![
        Just(AdmissionPosture::Open),
        Just(AdmissionPosture::Reviewed)
    ]
}

fn reason_class_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::ALL[0]),
        Just(ReasonClass::ALL[1]),
        Just(ReasonClass::ALL[2]),
        Just(ReasonClass::ALL[3]),
    ]
}

fn install_policy_strategy() -> impl Strategy<Value = InstallPolicy> {
    prop_oneof![Just(InstallPolicy::Tracking), Just(InstallPolicy::Pinned)]
}

fn make_bundle(
    key: &SigningKey,
    name: &str,
    version: u64,
    payload: Vec<u8>,
    category: &str,
) -> Result<ProgramBundle, TestCaseError> {
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("proptest program"),
            categories: &[category],
            http_fetch_sources: &[],
            level: None,
        },
        key,
    )
    .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))
}

proptest! {
    #[test]
    fn gallery_search_index_and_admission_posture_transitions(
        posture in posture_strategy(),
        reason in reason_class_strategy(),
        key_byte in 1_u8..250,
        prog_name in "[a-z][a-z0-9-]{2,10}",
        category in "[a-z]{3,8}",
        version in 1_u64..100,
        limit in prop::option::of(0_usize..250),
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let bundle = make_bundle(&key, &prog_name, version, vec![key_byte, 1, 2, 3], &category)?;
        let bytes = bundle.to_bytes();

        let admission = Admission::with_config(AdmissionConfig {
            posture,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::new(),
        });
        let mut gallery = Gallery::with_admission(Registry::in_memory(AdmitAuthors::new([key.verifying_key()])), admission);
        let record = gallery
            .publish(&bytes)
            .map_err(|e| TestCaseError::fail(format!("publish failed: {e}")))?;
        let Ok(record_manifest) = record.verify() else {
            return Err(TestCaseError::fail("published record must verify"));
        };
        let hash = record_manifest.content_hash.clone();

        match posture {
            AdmissionPosture::Open => {
                prop_assert!(gallery.lists(&hash));
                prop_assert!(gallery.pending().is_empty());
            }
            AdmissionPosture::Reviewed => {
                prop_assert!(!gallery.lists(&hash));
                prop_assert_eq!(gallery.pending().len(), 1);
                gallery
                    .approve(&hash)
                    .map_err(|e| TestCaseError::fail(format!("approve failed: {e}")))?;
                prop_assert!(gallery.lists(&hash));
                prop_assert!(gallery.pending().is_empty());
            }
        }

        let query = SearchQuery {
            text: prog_name.clone(),
            category: Some(category.clone()),
            limit,
        };
        let hits = gallery
            .search(&query)
            .map_err(|e| TestCaseError::fail(format!("search failed: {e}")))?;
        let max_expected = limit.unwrap_or(MAX_SEARCH_RESULTS).min(MAX_SEARCH_RESULTS);
        prop_assert!(hits.len() <= max_expected);
        if max_expected >= 1 {
            prop_assert_eq!(hits.len(), 1);
            let Ok(hit_manifest) = hits[0].verify() else {
                return Err(TestCaseError::fail("search hit must verify"));
            };
            prop_assert_eq!(&hit_manifest.content_hash, &hash);
        }

        let too_long = SearchQuery {
            text: "a".repeat(MAX_QUERY_BYTES + 1),
            category: None,
            limit: None,
        };
        prop_assert!(matches!(
            gallery.search(&too_long),
            Err(SearchError::QueryTooLong(_))
        ));

        let removed = gallery
            .remove(&hash, reason, 1_700_000_000, Some("audit test".to_owned()))
            .map_err(|e| TestCaseError::fail(format!("remove failed: {e}")))?;
        prop_assert!(removed.hides());
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_some());

        let reinstated = gallery
            .reinstate(&hash, 1_700_000_100, None)
            .map_err(|e| TestCaseError::fail(format!("reinstate failed: {e}")))?;
        prop_assert!(!reinstated.hides());
        prop_assert!(gallery.lists(&hash));
    }

    #[test]
    fn program_update_discovery_and_envelope_decision_invariants(
        policy in install_policy_strategy(),
        base_ver in 1_u64..50,
        delta_ver in 1_u64..20,
        abi_changed in any::<bool>(),
        extra_cap in prop::option::of("[a-z]{3,8}"),
        migration_ok in any::<bool>(),
        changelog_opt in prop::option::of(prop_oneof![Just("   ".to_owned()), "[a-z ]{3,20}"]),
    ) {
        let author_key = SigningKey::from_bytes(&[11_u8; 32]);
        let foreign_key = SigningKey::from_bytes(&[22_u8; 32]);

        let installed_bundle = make_bundle(&author_key, "arena", base_ver, vec![1, 2, 3], "game")?;
        let mut installed_prov: BundleProvenance = installed_bundle.provenance();
        installed_prov.policy = policy;

        let newer_bundle = make_bundle(
            &author_key,
            "arena",
            base_ver + delta_ver,
            vec![4, 5, 6],
            "game",
        )?;
        let foreign_bundle = make_bundle(
            &foreign_key,
            "arena",
            base_ver + delta_ver + 1,
            vec![7, 8, 9],
            "game",
        )?;

        let rec_same = installed_bundle.record();
        let rec_newer = newer_bundle.record();
        let rec_foreign = foreign_bundle.record();

        let disc = discover(&installed_prov, [&rec_same, &rec_newer, &rec_newer, &rec_foreign]);
        prop_assert!(disc.unverified.is_empty());
        prop_assert_eq!(disc.candidates, vec![newer_bundle.identity()]);

        let mut cand_manifest = newer_bundle.manifest().clone();
        cand_manifest.changelog = changelog_opt.clone();
        if abi_changed {
            cand_manifest.abi = AbiDescriptor {
                version: installed_prov.abi.version.saturating_add(1),
                ..installed_prov.abi.clone()
            };
        }

        let installed_caps: BTreeSet<String> = ["http.fetch:api".to_owned()].into_iter().collect();
        let mut candidate_caps = installed_caps.clone();
        if let Some(cap) = &extra_cap {
            candidate_caps.insert(format!("http.fetch:{cap}"));
        }
        let widens = !candidate_caps.is_subset(&installed_caps);
        let probe = if migration_ok {
            MigrationProbe::Passed
        } else {
            MigrationProbe::Failed("state mismatch".to_owned())
        };

        let decision = decide_update(
            &installed_prov,
            &cand_manifest,
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &probe,
        )
        .map_err(|e| TestCaseError::fail(format!("decide_update failed: {e}")))?;

        let in_envelope = !abi_changed && !widens && migration_ok;
        if policy == InstallPolicy::Tracking && in_envelope {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }

        let summary = decision.summary();
        prop_assert_eq!(summary.policy, policy);
        prop_assert_eq!(
            summary.breaches.iter().any(|b| matches!(b, EnvelopeBreach::AbiChanged { .. })),
            abi_changed
        );
        prop_assert_eq!(
            summary
                .breaches
                .iter()
                .any(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { .. })),
            widens
        );
        prop_assert_eq!(
            summary
                .breaches
                .iter()
                .any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. })),
            !migration_ok
        );

        let expected_changelog = changelog_opt
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(NO_CHANGELOG);
        prop_assert_eq!(summary.changelog.as_str(), expected_changelog);

        let updated = updated_install_record(&installed_prov, &newer_bundle);
        prop_assert_eq!(updated.policy, installed_prov.policy);
        prop_assert_eq!(updated.program, newer_bundle.identity());

        // Same version must be refused as NotNewer; foreign line as WrongLine
        prop_assert!(matches!(
            decide_update(
                &installed_prov,
                installed_bundle.manifest(),
                RequiredCapabilities {
                    installed: &installed_caps,
                    candidate: &installed_caps,
                },
                &MigrationProbe::Passed,
            ),
            Err(UpdateRefusal::NotNewer { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            decide_update(
                &installed_prov,
                foreign_bundle.manifest(),
                RequiredCapabilities {
                    installed: &installed_caps,
                    candidate: &installed_caps,
                },
                &MigrationProbe::Passed,
            ),
            Err(UpdateRefusal::WrongLine { .. })
        ), "assertion failed");
    }

    #[test]
    fn admission_config_posture_reason_round_trips_and_tombstone_key_validation(
        posture in posture_strategy(),
        reason in reason_class_strategy(),
        key_byte in 1_u8..250,
        bad_key in "[0-9a-f]{0,63}|[g-z]{64}",
    ) {
        prop_assert_eq!(AdmissionPosture::from_str(posture.as_str()), Ok(posture));
        prop_assert_eq!(ReasonClass::from_str(reason.as_str()), Ok(reason));

        let valid_key = encode_hex(&SigningKey::from_bytes(&[key_byte; 32]).verifying_key().to_bytes());
        let good_cfg = AdmissionConfig {
            posture,
            response_hours: BTreeMap::from([(reason, 24)]),
            trusted_tombstone_keys: BTreeSet::from([valid_key]),
        };
        prop_assert!(good_cfg.validate().is_ok());

        let bad_cfg = AdmissionConfig {
            posture,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::from([bad_key]),
        };
        prop_assert!(bad_cfg.validate().is_err());
    }
}
