//! Property-based invariants for `id_worlds::program_bundle` (Wave 214 audit, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, BundleError, GuestProfile, MAX_CATEGORIES, MAX_CATEGORY_BYTES, MAX_NAME_BYTES,
    PLAZA_ABI_FAMILY, PLAZA_ABI_VERSION, PLAZA_COMPILER_DIALECT, PLAZA_STATE_CODEC, ProgramBundle,
    ProgramIdentity, ProgramSpec, Viewer, export, export_with_changelog, export_with_profile, fork,
    fork_with_changelog, is_portable_category, release_manifest_identity,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn arb_viewer() -> impl Strategy<Value = Viewer> {
    prop_oneof![
        any::<u64>().prop_map(|pid| Viewer::Seat { pid }),
        (any::<u64>(), "[a-zA-Z0-9_-]{0,32}").prop_map(|(pid, role)| Viewer::Role { pid, role }),
        Just(Viewer::Spectator),
        Just(Viewer::PublicArchive),
    ]
}

fn arb_program_name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_.-]{0,31}"
        .prop_filter("non-empty within MAX_NAME_BYTES", |s| {
            !s.is_empty() && s.len() <= MAX_NAME_BYTES && !s.chars().any(char::is_control)
        })
}

fn arb_portable_category() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,24}".prop_filter("within MAX_CATEGORY_BYTES", |s| {
        s.len() <= MAX_CATEGORY_BYTES
    })
}

fn arb_distinct_categories() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(arb_portable_category(), 0..=MAX_CATEGORIES)
        .prop_map(|set| set.into_iter().collect())
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=256)
}

fn empty_spec<'a>(name: &'a str, version: u64) -> ProgramSpec<'a> {
    ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

proptest! {
    #[test]
    fn viewer_serde_roundtrip_and_unknown_field_rejection(
        viewer in arb_viewer(),
        pid in any::<u64>(),
        role in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let serialized = serde_json::to_string(&viewer);
        prop_assert!(serialized.is_ok(), "Viewer serialization must succeed");
        if let Ok(json_text) = serialized {
            let parsed = serde_json::from_str::<Viewer>(&json_text);
            prop_assert_eq!(parsed.ok(), Some(viewer));
        }

        let bad_spectator = serde_json::json!({ "kind": "spectator", "pid": pid }).to_string();
        prop_assert!(
            serde_json::from_str::<Viewer>(&bad_spectator).is_err(),
            "Spectator must reject extraneous pid field"
        );

        let bad_archive = serde_json::json!({ "kind": "public_archive", "role": role }).to_string();
        prop_assert!(
            serde_json::from_str::<Viewer>(&bad_archive).is_err(),
            "PublicArchive must reject extraneous role field"
        );

        let bad_seat = serde_json::json!({ "kind": "seat", "pid": pid, "role": role }).to_string();
        prop_assert!(
            serde_json::from_str::<Viewer>(&bad_seat).is_err(),
            "Seat must reject extraneous role field"
        );
    }

    #[test]
    fn export_encode_decode_record_and_provenance_roundtrip(
        seed in any::<[u8; 32]>(),
        name in arb_program_name(),
        version in any::<u64>(),
        payload in arb_payload(),
        licence in prop::option::of("[a-zA-Z0-9 ._-]{1,48}"),
        description in prop::option::of("[a-zA-Z0-9 ._-]{1,64}"),
        categories in arb_distinct_categories(),
    ) {
        let key = signing_key_from_seed(seed);
        let category_refs: Vec<&str> = categories.iter().map(String::as_str).collect();
        let spec = ProgramSpec {
            name: &name,
            version,
            licence: licence.as_deref(),
            description: description.as_deref(),
            categories: &category_refs,
            http_fetch_sources: &[],
            level: None,
        };

        let exported = export(payload.clone(), spec, &key);
        prop_assert!(exported.is_ok(), "valid export must succeed");
        if let Ok(bundle) = exported {
            let bytes = bundle.to_bytes();
            prop_assert!(bytes.starts_with(BUNDLE_MAGIC));

            let decoded = ProgramBundle::decode(&bytes);
            prop_assert!(decoded.is_ok(), "exported bundle bytes must decode cleanly");
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped.manifest(), bundle.manifest());
                prop_assert_eq!(roundtripped.identity(), bundle.identity());
                prop_assert_eq!(roundtripped.payload(), payload.as_slice());
                prop_assert_eq!(roundtripped.bundle_signature(), bundle.bundle_signature());
                prop_assert_eq!(roundtripped.manifest().abi.family.as_str(), PLAZA_ABI_FAMILY);
                prop_assert_eq!(roundtripped.manifest().abi.version, PLAZA_ABI_VERSION);
                prop_assert!(roundtripped.manifest().parent().is_none());

                let record = roundtripped.record();
                prop_assert!(record.describes(&bundle));
                let verified = record.verify();
                prop_assert_eq!(verified.ok(), Some(bundle.manifest().clone()));

                let manifest_id = release_manifest_identity(&record.manifest);
                prop_assert_eq!(manifest_id.len(), 64);
                prop_assert!(manifest_id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
                prop_assert_eq!(manifest_id, release_manifest_identity(&record.manifest));

                let provenance = roundtripped.provenance();
                prop_assert_eq!(provenance.program, bundle.identity());
                prop_assert!(provenance.lineage.is_empty());
                prop_assert_eq!(provenance.licence, licence);
            }
        }
    }

    #[test]
    fn tampered_payload_or_magic_fails_closed(
        seed in any::<[u8; 32]>(),
        name in arb_program_name(),
        version in any::<u64>(),
        payload in arb_payload(),
        flip_offset in any::<usize>(),
    ) {
        let key = signing_key_from_seed(seed);
        let spec = empty_spec(&name, version);

        let empty_res = export(Vec::new(), spec, &key);
        prop_assert!(
            matches!(&empty_res, Err(err) if err.check() == "payload"),
            "empty payload must fail at payload check"
        );

        let exported = export(payload.clone(), spec, &key);
        prop_assert!(exported.is_ok(), "valid export must succeed");
        if let Ok(bundle) = exported {
            let original = bundle.to_bytes();

            let mut bad_magic = original.clone();
            if let Some(first) = bad_magic.first_mut() {
                *first ^= 0x01;
            }
            let magic_res = ProgramBundle::decode(&bad_magic);
            prop_assert!(
                matches!(&magic_res, Err(BundleError::Framing(_)) if magic_res.as_ref().err().map(BundleError::check) == Some("framing")),
                "corrupted magic must fail at framing check"
            );

            let mut bad_payload = original;
            let payload_start = bad_payload.len().saturating_sub(payload.len());
            let target_idx = payload_start.saturating_add(flip_offset % payload.len());
            if let Some(byte) = bad_payload.get_mut(target_idx) {
                *byte ^= 0x80;
            }
            let hash_res = ProgramBundle::decode(&bad_payload);
            prop_assert!(
                matches!(&hash_res, Err(BundleError::ContentHash { .. }) if hash_res.as_ref().err().map(BundleError::check) == Some("content_hash")),
                "corrupted payload byte must fail at content_hash check"
            );
        }
    }

    #[test]
    fn fork_chain_preserves_ordered_lineage_and_changelog_bounds(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        name_a in arb_program_name(),
        name_b in arb_program_name(),
        name_c in arb_program_name(),
        payload_a in arb_payload(),
        payload_b in arb_payload(),
        payload_c in arb_payload(),
        changelog in "[a-zA-Z0-9][a-zA-Z0-9 ._-]{0,47}",
        spaces in 1_usize..=12,
    ) {
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);
        let key_c = signing_key_from_seed(seed_c);

        let blank = " ".repeat(spaces);
        let blank_res = export_with_changelog(
            payload_a.clone(),
            empty_spec(&name_a, 1),
            Some(&blank),
            &key_a,
        );
        prop_assert!(
            matches!(&blank_res, Err(BundleError::Manifest(_))),
            "whitespace-only changelog must be rejected"
        );

        let parent = export(payload_a, empty_spec(&name_a, 1), &key_a);
        prop_assert!(parent.is_ok(), "parent export must succeed");
        if let Ok(parent_bundle) = parent {
            let child = fork_with_changelog(
                &parent_bundle,
                payload_b,
                empty_spec(&name_b, 2),
                Some(&changelog),
                &key_b,
            );
            prop_assert!(child.is_ok(), "first fork must succeed");
            if let Ok(child_bundle) = child {
                prop_assert_eq!(child_bundle.manifest().lineage.as_slice(), &[parent_bundle.identity()]);
                prop_assert_eq!(child_bundle.manifest().parent(), Some(&parent_bundle.identity()));
                prop_assert_eq!(child_bundle.manifest().changelog.as_deref(), Some(changelog.as_str()));

                let grandchild = fork(&child_bundle, payload_c, empty_spec(&name_c, 3), &key_c);
                prop_assert!(grandchild.is_ok(), "second fork must succeed");
                if let Ok(grandchild_bundle) = grandchild {
                    let expected_lineage = vec![parent_bundle.identity(), child_bundle.identity()];
                    prop_assert_eq!(grandchild_bundle.manifest().lineage.as_slice(), expected_lineage.as_slice());
                    prop_assert_eq!(grandchild_bundle.manifest().parent(), Some(&child_bundle.identity()));

                    let decoded = ProgramBundle::decode(&grandchild_bundle.to_bytes());
                    prop_assert!(decoded.is_ok(), "grandchild bundle must decode cleanly");
                    if let Ok(verified) = decoded {
                        prop_assert_eq!(
                            verified.manifest().lineage.as_slice(),
                            expected_lineage.as_slice()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn profile_category_and_channel_invariants(
        seed in any::<[u8; 32]>(),
        name in arb_program_name(),
        other_name in arb_program_name(),
        payload in arb_payload(),
        alt_dialect in "[a-z0-9-]{1,16}".prop_filter("not plaza dialect", |s| s != PLAZA_COMPILER_DIALECT),
        alt_codec in "[a-z0-9-]{1,16}".prop_filter("not plaza codec", |s| s != PLAZA_STATE_CODEC),
        good_cat in arb_portable_category(),
        bad_upper in "[A-Z][a-z0-9-]{0,12}",
        v1 in any::<u64>(),
        v2 in any::<u64>(),
    ) {
        let key = signing_key_from_seed(seed);
        let spec = empty_spec(&name, 1);

        let ok_profile = export_with_profile(payload.clone(), spec, GuestProfile::plaza_v1(), &key);
        prop_assert!(ok_profile.is_ok(), "plaza_v1 profile must be admitted");
        if let Ok(bundle) = ok_profile {
            prop_assert_eq!(bundle.manifest().profile.clone(), Some(GuestProfile::plaza_v1()));
            prop_assert!(ProgramBundle::decode(&bundle.to_bytes()).is_ok());
        }

        let bad_dialect_profile = GuestProfile {
            compiler_dialect: alt_dialect,
            state_codec: PLAZA_STATE_CODEC.to_owned(),
        };
        let dialect_err = export_with_profile(payload.clone(), spec, bad_dialect_profile, &key);
        prop_assert!(
            matches!(&dialect_err, Err(BundleError::Profile(_))),
            "unknown compiler_dialect must fail at profile check"
        );

        let bad_codec_profile = GuestProfile {
            compiler_dialect: PLAZA_COMPILER_DIALECT.to_owned(),
            state_codec: alt_codec,
        };
        let codec_err = export_with_profile(payload, spec, bad_codec_profile, &key);
        prop_assert!(
            matches!(&codec_err, Err(BundleError::Profile(_))),
            "unknown state_codec must fail at profile check"
        );

        prop_assert!(is_portable_category(&good_cat));
        prop_assert!(!is_portable_category(""));
        prop_assert!(!is_portable_category(&bad_upper));
        prop_assert!(!is_portable_category(&"a".repeat(MAX_CATEGORY_BYTES.saturating_add(1))));

        let id_a = ProgramIdentity {
            author: "aa".repeat(32),
            name: name.clone(),
            version: v1,
            content_hash: "11".repeat(32),
        };
        let id_b = ProgramIdentity {
            author: "aa".repeat(32),
            name: name.clone(),
            version: v2,
            content_hash: "22".repeat(32),
        };
        let id_c = ProgramIdentity {
            author: "bb".repeat(32),
            name: other_name,
            version: v1,
            content_hash: "11".repeat(32),
        };
        prop_assert!(id_a.same_channel(&id_a));
        prop_assert!(id_a.same_channel(&id_b));
        prop_assert!(id_b.same_channel(&id_a));
        prop_assert!(!id_a.same_channel(&id_c));
    }
}
