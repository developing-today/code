//! Cross-module property-based tests for `program_bundle`,
//! `program_update`, and `program_registry_net`.
//!
//! Refs #20785.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    ProgramBundle, ProgramSpec, export, export_with_changelog, fork, is_portable_category,
    release_manifest_identity,
};
use id_worlds::program_gallery_admission::{
    AdmissionAction, ProgramTombstone, ReasonClass, SignedProgramTombstone, TombstoneRole,
    TransparencyEntry,
};
use id_worlds::program_registry_net::{RegistryRequest, RegistryResponse};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use proptest::prelude::*;

fn make_bundle(
    name: &str,
    version: u64,
    payload: Vec<u8>,
    changelog: Option<&str>,
    author: &SigningKey,
) -> Result<ProgramBundle, TestCaseError> {
    export_with_changelog(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("update audit bundle"),
            categories: &["utilities"],
            http_fetch_sources: &[],
            level: None,
        },
        changelog,
        author,
    )
    .map_err(|err| TestCaseError::fail(format!("export_with_changelog failed: {err}")))
}

fn slug_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_bundle_export_decode_and_fork_lineage_integrity(
        parent_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        parent_name in slug_strategy(),
        child_name in slug_strategy(),
        parent_ver in 1_u64..1_000,
        child_ver in 1_u64..1_000,
        parent_payload in prop::collection::vec(any::<u8>(), 1..96),
        child_payload in prop::collection::vec(any::<u8>(), 1..96),
    ) {
        let parent_key = SigningKey::from_bytes(&parent_seed);
        let child_key = SigningKey::from_bytes(&child_seed);

        let parent = export(
            parent_payload.clone(),
            ProgramSpec {
                name: &parent_name,
                version: parent_ver,
                licence: Some("MIT"),
                description: Some("parent"),
                categories: &["core"],
                http_fetch_sources: &[],
                level: None,
            },
            &parent_key,
        )
        .map_err(|err| TestCaseError::fail(format!("parent export failed: {err}")))?;

        let decoded_parent = ProgramBundle::decode(&parent.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("parent decode failed: {err}")))?;
        prop_assert_eq!(decoded_parent.identity(), parent.identity());
        prop_assert_eq!(decoded_parent.payload(), parent_payload.as_slice());

        let verified_manifest = parent
            .record()
            .verify()
            .map_err(|err| TestCaseError::fail(format!("parent record verify failed: {err}")))?;
        prop_assert_eq!(verified_manifest.identity(), parent.identity());

        let child = fork(
            &parent,
            child_payload.clone(),
            ProgramSpec {
                name: &child_name,
                version: child_ver,
                licence: Some("Apache-2.0"),
                description: Some("child fork"),
                categories: &["core"],
                http_fetch_sources: &[],
                level: None,
            },
            &child_key,
        )
        .map_err(|err| TestCaseError::fail(format!("fork failed: {err}")))?;

        let decoded_child = ProgramBundle::decode(&child.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("child decode failed: {err}")))?;
        prop_assert_eq!(decoded_child.manifest().lineage.len(), 1);
        prop_assert_eq!(decoded_child.manifest().parent(), Some(&parent.identity()));
        prop_assert_eq!(decoded_child.payload(), child_payload.as_slice());
    }

    #[test]
    fn prop_discover_and_decide_update_tracking_vs_pinned_envelope(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in slug_strategy(),
        v1 in 1_u64..1_000,
        delta in 1_u64..50,
        widen_caps in any::<bool>(),
        fail_migration in any::<bool>(),
    ) {
        prop_assume!(seed != other_seed);
        let author = SigningKey::from_bytes(&seed);
        let other = SigningKey::from_bytes(&other_seed);

        let b1 = make_bundle(&name, v1, b"payload-v1".to_vec(), None, &author)?;
        let b2 = make_bundle(
            &name,
            v1.saturating_add(delta),
            b"payload-v2".to_vec(),
            Some("bug fixes"),
            &author,
        )?;
        let b_other = make_bundle(&name, v1.saturating_add(delta + 1), b"other".to_vec(), None, &other)?;

        let mut installed = b1.provenance();
        installed.policy = InstallPolicy::Tracking;

        let offered = [b1.record(), b2.record(), b_other.record()];
        let discovery = discover(&installed, &offered);
        prop_assert!(discovery.unverified.is_empty());
        prop_assert_eq!(discovery.candidates, vec![b2.identity()]);

        let installed_caps: BTreeSet<String> = ["http.fetch:api.example.com".to_owned()].into();
        let mut candidate_caps = installed_caps.clone();
        if widen_caps {
            candidate_caps.insert("http.fetch:extra.example.com".to_owned());
        }
        let probe = if fail_migration {
            MigrationProbe::Failed("codec mismatch".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let decision = decide_update(
            &installed,
            b2.manifest(),
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &probe,
        )
        .map_err(|err| TestCaseError::fail(format!("decide_update failed: {err}")))?;

        if !widen_caps && !fail_migration {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
            prop_assert!(decision.summary().breaches.is_empty());
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
            if widen_caps {
                prop_assert!(
                    decision
                        .summary()
                        .breaches
                        .iter()
                        .any(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { .. })),
                    "expected CapabilitiesWidened breach"
                );
            }
            if fail_migration {
                prop_assert!(
                    decision
                        .summary()
                        .breaches
                        .iter()
                        .any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. })),
                    "expected MigrationFailed breach"
                );
            }
        }

        let pinned = BundleProvenance {
            policy: InstallPolicy::Pinned,
            ..installed
        };
        let pinned_decision = decide_update(
            &pinned,
            b2.manifest(),
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &installed_caps,
            },
            &MigrationProbe::Passed,
        )
        .map_err(|err| TestCaseError::fail(format!("pinned decide_update failed: {err}")))?;
        prop_assert!(matches!(pinned_decision, UpdateDecision::ApprovalRequired(_)));

        let next_prov = updated_install_record(&pinned, &b2);
        prop_assert_eq!(next_prov.policy, InstallPolicy::Pinned);
        prop_assert_eq!(next_prov.program, b2.identity());
    }

    #[test]
    fn prop_update_changelog_fallback_and_wrong_line_refusal(
        seed in any::<[u8; 32]>(),
        name_a in slug_strategy(),
        name_b in slug_strategy(),
        v1 in 2_u64..1_000,
    ) {
        prop_assume!(name_a != name_b);
        let author = SigningKey::from_bytes(&seed);
        let b_inst = make_bundle(&name_a, v1, b"inst".to_vec(), None, &author)?;
        let b_older = make_bundle(&name_a, v1 - 1, b"older".to_vec(), None, &author)?;
        let b_other_name = make_bundle(&name_b, v1 + 1, b"other-name".to_vec(), None, &author)?;
        // Current manifest validation refuses a present-but-blank changelog
        // at export ("changelog must not be empty when present"), so the
        // blank-changelog bundle can no longer be constructed; the
        // `NO_CHANGELOG` fallback is exercised through the absent-changelog
        // bundle instead.
        prop_assert!(
            make_bundle(&name_a, v1 + 1, b"newer".to_vec(), Some("   "), &author).is_err(),
            "whitespace-only changelog should be refused at export"
        );
        let b_newer_blank = make_bundle(&name_a, v1 + 1, b"newer".to_vec(), None, &author)?;

        let installed = b_inst.provenance();
        prop_assert!(
            matches!(
                check_line(&installed, b_older.manifest()),
                Err(UpdateRefusal::NotNewer { .. })
            ),
            "expected NotNewer refusal for older bundle"
        );
        prop_assert!(
            matches!(
                check_line(&installed, b_other_name.manifest()),
                Err(UpdateRefusal::WrongLine { .. })
            ),
            "expected WrongLine refusal for different name"
        );

        let empty_caps = BTreeSet::new();
        let decision = decide_update(
            &installed,
            b_newer_blank.manifest(),
            RequiredCapabilities {
                installed: &empty_caps,
                candidate: &empty_caps,
            },
            &MigrationProbe::Passed,
        )
        .map_err(|err| TestCaseError::fail(format!("decide_update blank changelog failed: {err}")))?;
        prop_assert_eq!(decision.summary().changelog.as_str(), NO_CHANGELOG);
    }

    #[test]
    fn prop_registry_net_wire_frame_serde_roundtrip_and_unknown_field_rejection(
        seed in any::<[u8; 32]>(),
        name in slug_strategy(),
        version in 1_u64..1_000,
        offset in proptest::option::of(0_u64..1_000),
        limit in proptest::option::of(1_usize..128),
        length in 1_u64..100_000,
        count in 0_u64..500,
    ) {
        let author = SigningKey::from_bytes(&seed);
        let bundle = make_bundle(&name, version, b"net-frame".to_vec(), None, &author)?;
        let id = bundle.identity();
        let record = bundle.record();
        let tombstone = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: id.clone(),
                role: TombstoneRole::Author,
                issuer: id.author.clone(),
                seq: 1,
                issued_at: 42,
                reason: ReasonClass::Policy,
                note: None,
            },
            &author,
        )
        .map_err(|err| TestCaseError::fail(format!("sign tombstone failed: {err}")))?;

        let requests = [
            RegistryRequest::List {
                author: Some(id.author.clone()),
                name: Some(name.clone()),
            },
            RegistryRequest::Fetch {
                content_hash: id.content_hash.clone(),
            },
            RegistryRequest::Publish { length },
            RegistryRequest::Unpublish {
                content_hash: id.content_hash.clone(),
                signature: "ab".repeat(64),
            },
            RegistryRequest::Tombstones { offset, limit },
            RegistryRequest::ApplyTombstone {
                tombstone: tombstone.clone(),
            },
        ];
        for req in &requests {
            let wire = serde_json::to_string(req)
                .map_err(|err| TestCaseError::fail(format!("serialize request failed: {err}")))?;
            let back: RegistryRequest = serde_json::from_str(&wire)
                .map_err(|err| TestCaseError::fail(format!("deserialize request failed: {err}")))?;
            prop_assert_eq!(&back, req);
        }

        let responses = [
            RegistryResponse::Records { count },
            RegistryResponse::Bundle { length },
            RegistryResponse::Published {
                record: record.clone(),
                listed: true,
            },
            RegistryResponse::Unpublished { record },
            RegistryResponse::Unlisted {
                unlisted_by: TransparencyEntry {
                    sequence: 1,
                    at: 100,
                    action: AdmissionAction::Removed,
                    record: id,
                    reason: ReasonClass::Spam,
                    reverses: None,
                    note: Some("audit".to_owned()),
                },
            },
            RegistryResponse::Tombstones {
                count,
                total: Some(count),
            },
            RegistryResponse::TombstoneApplied {
                tombstone,
                updated: true,
            },
            RegistryResponse::Error {
                code: "not_found".to_owned(),
                message: "missing".to_owned(),
            },
        ];
        for resp in &responses {
            let wire = serde_json::to_string(resp)
                .map_err(|err| TestCaseError::fail(format!("serialize response failed: {err}")))?;
            let back: RegistryResponse = serde_json::from_str(&wire)
                .map_err(|err| TestCaseError::fail(format!("deserialize response failed: {err}")))?;
            prop_assert_eq!(&back, resp);
        }

        let bad_req = r#"{"op":"fetch","content_hash":"aa","unexpected":true}"#;
        prop_assert!(serde_json::from_str::<RegistryRequest>(bad_req).is_err());
        let bad_resp = r#"{"status":"bundle","length":1,"unexpected":true}"#;
        prop_assert!(serde_json::from_str::<RegistryResponse>(bad_resp).is_err());
    }

    #[test]
    fn prop_portable_category_and_release_manifest_identity_determinism(
        valid in slug_strategy(),
        manifest_a in "[a-zA-Z0-9 _:-]{1,64}",
        manifest_b in "[a-zA-Z0-9 _:-]{1,64}",
    ) {
        prop_assert!(is_portable_category(&valid));
        prop_assert!(!is_portable_category(""));
        prop_assert!(!is_portable_category(&valid.to_uppercase()));
        prop_assert!(
            !is_portable_category(&format!("{} space", valid)),
            "category with space should not be portable"
        );

        let id_a1 = release_manifest_identity(&manifest_a);
        let id_a2 = release_manifest_identity(&manifest_a);
        prop_assert_eq!(&id_a1, &id_a2);
        prop_assert!(!id_a1.is_empty());
        if manifest_a != manifest_b {
            prop_assert_ne!(id_a1, release_manifest_identity(&manifest_b));
        }
    }
}
