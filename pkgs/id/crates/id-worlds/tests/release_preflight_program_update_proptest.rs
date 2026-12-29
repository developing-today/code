//! Property-based tests for `release_preflight` and `program_update` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export,
    export_with_capability_release, release_manifest_identity,
};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, UpdateSummary, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{
    BundleProvenance, InstallPolicy, ModuleProvenance, TrustBasis, TrustDecision,
};
use proptest::prelude::*;

const BASE_PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 wave56";

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn build_signed_release(
    payload_suffix: &[u8],
    name: &str,
    version: u64,
    requested: BTreeSet<String>,
    optional: BTreeSet<String>,
    author: &SigningKey,
) -> ProgramBundle {
    let mut payload = BASE_PAYLOAD.to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    payload.extend_from_slice(payload_suffix);
    export_with_capability_release(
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
        CapabilityReleaseInputs {
            requested,
            optional,
        },
        author,
    )
    .expect("valid capability release export")
}

fn build_plain_release(
    payload_suffix: &[u8],
    name: &str,
    version: u64,
    author: &SigningKey,
) -> ProgramBundle {
    let mut payload = BASE_PAYLOAD.to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    payload.extend_from_slice(payload_suffix);
    export(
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
        author,
    )
    .expect("valid plain export")
}

fn trusted_provenance(bundle: &ProgramBundle) -> BundleProvenance {
    let mut provenance = bundle.provenance();
    provenance.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(provenance.program.author.clone()),
    });
    provenance
}

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(vec![
            "chat.say".to_owned(),
            "world.state".to_owned(),
            "http.fetch:api".to_owned(),
            "http.fetch:cdn".to_owned(),
            "audio.play".to_owned(),
        ]),
        0..=4,
    )
}

fn program_name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "chess".to_owned(),
        "trivia".to_owned(),
        "plaza-counter".to_owned(),
        "arcade-board".to_owned(),
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_verified_signed_release_roundtrips_join_identity(
        suffix in prop::collection::vec(any::<u8>(), 0..=32),
        name in program_name_strategy(),
        version in 1u64..=5_000,
        author_seed in 1u8..=200,
        requested in cap_set_strategy(),
        optional in cap_set_strategy(),
    ) {
        let author = key_from_seed(author_seed);
        let bundle = build_signed_release(&suffix, &name, version, requested, optional, &author);
        let provenance = trusted_provenance(&bundle);
        let hash = provenance.program.content_hash.clone();
        let expected_identity = release_manifest_identity(
            provenance.release_manifest.as_deref().expect("release manifest present"),
        );

        let verified = verify_active_release(
            &hash,
            Some(&ModuleProvenance::Bundle(provenance.clone())),
        )
        .expect("trusted signed release verifies");

        prop_assert_eq!(&verified.module_hash, &hash);
        prop_assert_eq!(&verified.release_identity, &expected_identity);
        prop_assert_eq!(&verified.publisher, &provenance.program.author);
        prop_assert!(verified.matches_join(&hash, &expected_identity));
        prop_assert!(!verified.matches_join("different-hash", &expected_identity));
        prop_assert!(!verified.matches_join(&hash, "different-identity"));
        prop_assert!(verified.is_published_by(&provenance.program.author));
        prop_assert!(!verified.is_published_by("00".repeat(32).as_str()));
    }

    #[test]
    fn prop_missing_provenance_or_untrusted_basis_always_rejected(
        hash in "[0-9a-f]{8,64}",
        suffix in prop::collection::vec(any::<u8>(), 0..=16),
        author_seed in 1u8..=200,
        basis_choice in 0u8..=2,
    ) {
        let err_none = verify_active_release(&hash, None).unwrap_err();
        prop_assert_eq!(err_none.to_string(), format!("release unavailable: {}", err_none.reason()));

        let err_artifact = verify_active_release(&hash, Some(&ModuleProvenance::Artifact)).unwrap_err();
        prop_assert_eq!(
            err_artifact.to_string(),
            format!("release unavailable: {}", err_artifact.reason())
        );

        let author = key_from_seed(author_seed);
        let bundle = build_signed_release(
            &suffix,
            "counter",
            1,
            BTreeSet::from(["chat.say".to_owned()]),
            BTreeSet::new(),
            &author,
        );
        let mut provenance = trusted_provenance(&bundle);
        let active_hash = provenance.program.content_hash.clone();
        provenance.publisher_trust = match basis_choice {
            0 => None,
            1 => Some(TrustDecision {
                basis: TrustBasis::NoTrustList,
                publisher: Some(provenance.program.author.clone()),
            }),
            _ => Some(TrustDecision {
                basis: TrustBasis::ServerCompiled,
                publisher: Some(provenance.program.author.clone()),
            }),
        };
        let err: UnverifiedRelease = verify_active_release(
            &active_hash,
            Some(&ModuleProvenance::Bundle(provenance)),
        )
        .unwrap_err();
        prop_assert!(!err.reason().is_empty());
        prop_assert_eq!(err.to_string(), format!("release unavailable: {}", err.reason()));
    }

    #[test]
    fn prop_tampered_hash_or_mismatched_publisher_rejected(
        suffix in prop::collection::vec(any::<u8>(), 1..=24),
        author_seed in 1u8..=100,
        other_seed in 101u8..=200,
        tamper_mode in 0u8..=3,
    ) {
        let author = key_from_seed(author_seed);
        let other = key_from_seed(other_seed);
        let bundle = build_signed_release(
            &suffix,
            "counter",
            2,
            BTreeSet::from(["chat.say".to_owned()]),
            BTreeSet::new(),
            &author,
        );
        let mut provenance = trusted_provenance(&bundle);
        let mut queried_hash = provenance.program.content_hash.clone();

        match tamper_mode {
            0 => {
                queried_hash.push('0');
            }
            1 => {
                let other_bundle = build_plain_release(&suffix, "counter", 2, &other);
                provenance.publisher_trust = Some(TrustDecision {
                    basis: TrustBasis::SignatureVerified,
                    publisher: Some(other_bundle.provenance().program.author),
                });
            }
            2 => {
                provenance.release_manifest = None;
            }
            _ => {
                provenance.release_proof_signature = None;
            }
        }

        let res = verify_active_release(
            &queried_hash,
            Some(&ModuleProvenance::Bundle(provenance)),
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_check_line_enforces_same_channel_and_strict_version_monotonicity(
        author_a in 1u8..=100,
        author_b in 1u8..=100,
        name_a in program_name_strategy(),
        name_b in program_name_strategy(),
        v_inst in 1u64..=100,
        v_cand in 1u64..=100,
    ) {
        let inst_bundle = build_plain_release(b"inst", &name_a, v_inst, &key_from_seed(author_a));
        let cand_bundle = build_plain_release(b"cand", &name_b, v_cand, &key_from_seed(author_b));
        let inst_prov = inst_bundle.provenance();

        let res = check_line(&inst_prov, cand_bundle.manifest());
        if author_a != author_b || name_a != name_b {
            prop_assert!(matches!(res, Err(UpdateRefusal::WrongLine { .. })), "expected WrongLine");
        } else if v_cand <= v_inst {
            prop_assert_eq!(
                res,
                Err(UpdateRefusal::NotNewer {
                    installed: v_inst,
                    offered: v_cand,
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn prop_decide_update_envelope_and_policy_invariants(
        author_seed in 1u8..=200,
        v_inst in 1u64..=500,
        v_delta in 1u64..=100,
        tracking in any::<bool>(),
        abi_mismatch in any::<bool>(),
        migration_ok in any::<bool>(),
        inst_caps in cap_set_strategy(),
        cand_caps in cap_set_strategy(),
    ) {
        let author = key_from_seed(author_seed);
        let inst_bundle = build_plain_release(b"a", "chess", v_inst, &author);
        let cand_bundle = build_plain_release(b"b", "chess", v_inst + v_delta, &author);

        let mut inst_prov = inst_bundle.provenance();
        inst_prov.policy = if tracking {
            InstallPolicy::Tracking
        } else {
            InstallPolicy::Pinned
        };

        let mut cand_manifest = cand_bundle.manifest().clone();
        if abi_mismatch {
            cand_manifest.abi = AbiDescriptor {
                family: cand_manifest.abi.family.clone(),
                version: cand_manifest.abi.version.saturating_add(1),
            };
        }

        let probe = if migration_ok {
            MigrationProbe::Passed
        } else {
            MigrationProbe::Failed("state schema mismatch".to_owned())
        };

        let decision = decide_update(
            &inst_prov,
            &cand_manifest,
            RequiredCapabilities {
                installed: &inst_caps,
                candidate: &cand_caps,
            },
            &probe,
        )
        .expect("newer same-line candidate produces a decision");

        let expected_added: BTreeSet<String> = cand_caps.difference(&inst_caps).cloned().collect();
        let summary = decision.summary();

        prop_assert_eq!(summary.policy, inst_prov.policy);
        prop_assert_eq!(&summary.changelog, NO_CHANGELOG);
        prop_assert_eq!(
            summary.breaches.iter().any(|b| matches!(b, EnvelopeBreach::AbiChanged { .. })),
            abi_mismatch
        );
        prop_assert_eq!(
            summary.breaches.iter().any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. })),
            !migration_ok
        );
        let widened = summary.breaches.iter().find_map(|b| match b {
            EnvelopeBreach::CapabilitiesWidened { added } => Some(added),
            _ => None,
        });
        if expected_added.is_empty() {
            prop_assert!(widened.is_none());
        } else {
            prop_assert_eq!(widened, Some(&expected_added));
        }

        for breach in &summary.breaches {
            let encoded = serde_json::to_string(breach).expect("serialize breach");
            let decoded: EnvelopeBreach = serde_json::from_str(&encoded).expect("deserialize breach");
            prop_assert_eq!(&decoded, breach);
            prop_assert!(encoded.contains(breach.term()));
        }
        let summary_json = serde_json::to_string(summary).expect("serialize summary");
        let summary_rt: UpdateSummary = serde_json::from_str(&summary_json).expect("deserialize summary");
        prop_assert_eq!(&summary_rt, summary);

        if tracking && summary.breaches.is_empty() {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }
    }

    #[test]
    fn prop_discover_sorts_dedups_and_isolates_unverified(
        author_seed in 1u8..=100,
        other_seed in 101u8..=200,
        v_inst in 5u64..=20,
        offered_versions in prop::collection::vec(1u64..=40, 1..=8),
    ) {
        let author = key_from_seed(author_seed);
        let other = key_from_seed(other_seed);
        let inst_bundle = build_plain_release(b"base", "chess", v_inst, &author);
        let mut inst_tracking = inst_bundle.provenance();
        inst_tracking.policy = InstallPolicy::Tracking;
        let mut inst_pinned = inst_tracking.clone();
        inst_pinned.policy = InstallPolicy::Pinned;

        let mut records = Vec::new();
        // ProgramIdentity has Eq but no Ord/Hash on current main: key sets by its field tuple.
        let mut expected_newer_versions = BTreeSet::new();
        for (idx, &ver) in offered_versions.iter().enumerate() {
            let b = build_plain_release(&[u8::try_from(idx).unwrap_or(0)], "chess", ver, &author);
            if ver > v_inst {
                let id = b.manifest().identity();
                expected_newer_versions.insert((id.author, id.name, id.version, id.content_hash));
            }
            records.push(b.record());
            // Insert a duplicate of the first record to verify deduplication.
            if idx == 0 {
                records.push(b.record());
            }
        }
        // Add a valid other-author record (must be ignored as candidate, not unverified).
        let other_bundle = build_plain_release(b"other", "chess", v_inst + 50, &other);
        records.push(other_bundle.record());
        // Add a corrupted-signature record at the end.
        let corrupted_pos = records.len();
        let mut bad_record = build_plain_release(b"bad", "chess", v_inst + 60, &author).record();
        bad_record.bundle_signature = "00".repeat(64);
        records.push(bad_record);

        let disc_tracking = discover(&inst_tracking, &records);
        let disc_pinned = discover(&inst_pinned, &records);
        prop_assert_eq!(&disc_tracking, &disc_pinned);

        prop_assert_eq!(disc_tracking.unverified.len(), 1);
        prop_assert_eq!(disc_tracking.unverified[0].0, corrupted_pos);

        let actual_set: BTreeSet<_> = disc_tracking
            .candidates
            .iter()
            .map(|c| (c.author.clone(), c.name.clone(), c.version, c.content_hash.clone()))
            .collect();
        prop_assert_eq!(actual_set.len(), disc_tracking.candidates.len());
        prop_assert_eq!(actual_set, expected_newer_versions);

        for pair in disc_tracking.candidates.windows(2) {
            prop_assert!(
                (pair[0].version, &pair[0].content_hash) <= (pair[1].version, &pair[1].content_hash)
            );
        }
    }

    #[test]
    fn prop_updated_install_record_preserves_owner_policy(
        author_seed in 1u8..=200,
        v_inst in 1u64..=100,
        v_delta in 1u64..=50,
        tracking in any::<bool>(),
    ) {
        let author = key_from_seed(author_seed);
        let inst = build_plain_release(b"old", "chess", v_inst, &author);
        let cand = build_plain_release(b"new", "chess", v_inst + v_delta, &author);
        let mut inst_prov = inst.provenance();
        inst_prov.policy = if tracking {
            InstallPolicy::Tracking
        } else {
            InstallPolicy::Pinned
        };

        let updated = updated_install_record(&inst_prov, &cand);
        prop_assert_eq!(updated.policy, inst_prov.policy);
        prop_assert_eq!(updated.program, cand.provenance().program);
        prop_assert_eq!(updated.abi, cand.provenance().abi);
        prop_assert_eq!(updated.bundle_signature, cand.provenance().bundle_signature);
    }
}
