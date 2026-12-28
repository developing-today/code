//! Property-based tests for [`id_worlds::program_registry_pkarr`] and
//! [`id_worlds::program_update`] (Wave 62 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{AbiDescriptor, ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, resolve_pointers, sign_pointers,
};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use proptest::prelude::*;

fn make_bundle(
    key: &SigningKey,
    name: &str,
    version: u64,
    payload: &[u8],
) -> id_worlds::program_bundle::ProgramBundle {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn pkarr_pointer_encode_decode_roundtrip_and_separator_rejection(
        name in "[a-z][a-z0-9_-]{0,18}",
        version in 1u64..=10_000,
        payload in prop::collection::vec(any::<u8>(), 1..32),
        key_seed in 1u8..=250,
        sep in prop::sample::select(vec![';', '=']),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let bundle = make_bundle(&key, &name, version, &payload);
        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());

        let encoded = pointer.encode().unwrap();
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        let decoded = GalleryPkarrPointer::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), pointer.clone());
        prop_assert_eq!(decoded.identity(), bundle.identity());

        // Separator in name must be rejected by encode().
        let mut bad_ptr = pointer;
        bad_ptr.name = format!("bad{sep}name");
        prop_assert!(bad_ptr.encode().is_err());

        // Oversized or malformed TXT strings must be rejected by decode().
        let oversized = "a".repeat(PKARR_MAX_PACKET_BYTES + 1);
        prop_assert!(GalleryPkarrPointer::decode(&oversized).is_err());
        let with_extra = format!("{encoded};extra=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_extra).is_err());
        let with_dup_v = format!("{encoded};v=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_dup_v).is_err());
    }

    #[test]
    fn pkarr_sign_and_resolve_pointers_roundtrip_and_author_binding(
        names in prop::collection::btree_set("[a-z][a-z0-9-]{1,8}", 1..=3),
        timestamp_us in 1u64..=1_000_000_000,
        key_seed in 1u8..=250,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);

        let pointers: Vec<GalleryPkarrPointer> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let b = make_bundle(&key, name, u64::try_from(i + 1).unwrap(), name.as_bytes());
                GalleryPkarrPointer::from_manifest(b.manifest())
            })
            .collect();

        // Empty list is refused.
        prop_assert!(sign_pointers(&key, &[], timestamp_us).is_err());

        // Duplicate program name is refused.
        let dup = vec![pointers[0].clone(), pointers[0].clone()];
        prop_assert!(sign_pointers(&key, &dup, timestamp_us).is_err());

        // Signed packet resolves cleanly under matching author key and fails under wrong key.
        let item = sign_pointers(&key, &pointers, timestamp_us).unwrap();
        let relay_payload = item.to_relay_payload();
        let (resolved_ts, resolved_ptrs) =
            resolve_pointers(&key.verifying_key().to_bytes(), &relay_payload).unwrap();
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, pointers);

        prop_assert!(resolve_pointers(&wrong_key.verifying_key().to_bytes(), &relay_payload).is_err());
    }

    #[test]
    fn program_update_decision_enforces_line_policy_and_envelope_breaches(
        installed_ver in 1u64..=50,
        delta in 0u64..=10,
        tracking in any::<bool>(),
        change_abi in any::<bool>(),
        widen_caps in any::<bool>(),
        migration_fails in any::<bool>(),
        key_seed in 1u8..=250,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let other_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);

        let installed_bundle = make_bundle(&key, "arena-prog", installed_ver, b"v1");
        let policy = if tracking {
            InstallPolicy::Tracking
        } else {
            InstallPolicy::Pinned
        };
        let installed = BundleProvenance {
            policy,
            ..installed_bundle.provenance()
        };

        // Different author or different name is refused with WrongLine.
        let wrong_author_bundle = make_bundle(&other_key, "arena-prog", installed_ver + 1, b"v2");
        prop_assert!(matches!(
            check_line(&installed, wrong_author_bundle.manifest()),
            Err(UpdateRefusal::WrongLine { .. })
        ), "expected UpdateRefusal::WrongLine");

        let offered_ver = installed_ver + delta;
        let cand_bundle = make_bundle(&key, "arena-prog", offered_ver, b"v2");
        let mut cand_manifest = cand_bundle.manifest().clone();
        if change_abi {
            cand_manifest.abi = AbiDescriptor {
                version: installed.abi.version.saturating_add(1),
                ..installed.abi.clone()
            };
        }

        let installed_caps = BTreeSet::from(["http.fetch:a".to_owned()]);
        let mut candidate_caps = installed_caps.clone();
        if widen_caps {
            candidate_caps.insert("http.fetch:b".to_owned());
        }
        let migration = if migration_fails {
            MigrationProbe::Failed("state decode error".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let decision = decide_update(
            &installed,
            &cand_manifest,
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &migration,
        );

        if delta == 0 {
            prop_assert_eq!(
                decision,
                Err(UpdateRefusal::NotNewer {
                    installed: installed_ver,
                    offered: offered_ver,
                })
            );
        } else {
            let decision = decision.unwrap();
            let summary = decision.summary();
            prop_assert_eq!(summary.changelog.as_str(), NO_CHANGELOG);
            prop_assert_eq!(summary.policy, policy);

            let expected_breaches = usize::from(change_abi)
                + usize::from(widen_caps)
                + usize::from(migration_fails);
            prop_assert_eq!(summary.breaches.len(), expected_breaches);
            prop_assert_eq!(
                summary
                    .breaches
                    .iter()
                    .any(|b| matches!(b, EnvelopeBreach::AbiChanged { .. })),
                change_abi
            );
            prop_assert_eq!(
                summary
                    .breaches
                    .iter()
                    .any(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { .. })),
                widen_caps
            );
            prop_assert_eq!(
                summary
                    .breaches
                    .iter()
                    .any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. })),
                migration_fails
            );

            if tracking && expected_breaches == 0 {
                prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
            } else {
                prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
            }

            let updated = updated_install_record(&installed, &cand_bundle);
            prop_assert_eq!(updated.policy, policy);
            prop_assert_eq!(updated.program, cand_bundle.identity());
        }
    }

    #[test]
    fn discover_filters_deduplicates_and_sorts_newer_same_line_candidates(
        installed_ver in 2u64..=20,
        deltas in prop::collection::vec(0u64..=8, 1..=8),
        key_seed in 1u8..=250,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let other_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);
        let installed = make_bundle(&key, "game", installed_ver, b"base").provenance();

        let mut records = Vec::new();
        // Add an older version and a wrong-line record that must be filtered out.
        records.push(make_bundle(&key, "game", installed_ver - 1, b"old").record().clone());
        records.push(
            make_bundle(&other_key, "game", installed_ver + 10, b"fork")
                .record()
                .clone(),
        );
        for d in &deltas {
            let v = installed_ver + d;
            let b = make_bundle(&key, "game", v, format!("p-{v}").as_bytes());
            records.push(b.record().clone());
        }

        let found = discover(&installed, records.iter());
        prop_assert!(found.unverified.is_empty());

        let expected_versions: BTreeSet<u64> = deltas
            .iter()
            .filter(|&&d| d > 0)
            .map(|&d| installed_ver + d)
            .collect();
        let actual_versions: Vec<u64> = found.candidates.iter().map(|id| id.version).collect();
        let expected_sorted: Vec<u64> = expected_versions.into_iter().collect();
        prop_assert_eq!(actual_versions, expected_sorted);
    }
}
