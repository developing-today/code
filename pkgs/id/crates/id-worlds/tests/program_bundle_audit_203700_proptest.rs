//! Property-based and boundary audit tests for [`id_worlds::program_bundle`].
//!
//! Covers:
//! - [`export`], [`ProgramBundle::to_bytes`], [`ProgramBundle::decode`], and
//!   [`BundleRecord::verify`] offline round-trip and payload tamper detection;
//! - [`fork_with_changelog`] lineage preservation and
//!   [`ProgramIdentity::same_channel`] equivalence properties;
//! - [`Viewer`] tagged JSON wire round-trip and strict unknown/mismatched
//!   field rejection;
//! - [`is_portable_category`] and [`release_manifest_identity`] invariants;
//! - Boundary rejections for framing, manifest limits, blank changelogs,
//!   duplicate categories, and [`GuestProfile`] validation.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, BundleError, GuestProfile, MAX_CATEGORY_BYTES, MAX_MANIFEST_BYTES,
    MAX_NAME_BYTES, ProgramBundle, ProgramIdentity, ProgramSpec, Viewer, export,
    export_with_changelog, export_with_profile, fork_with_changelog, is_portable_category,
    release_manifest_identity,
};
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _-]{1,32}"
}

fn arb_category() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,16}"
}

fn arb_viewer() -> impl Strategy<Value = Viewer> {
    prop_oneof![
        any::<u64>().prop_map(|pid| Viewer::Seat { pid }),
        (any::<u64>(), "[a-zA-Z0-9 _-]{0,24}").prop_map(|(pid, role)| Viewer::Role { pid, role }),
        Just(Viewer::Spectator),
        Just(Viewer::PublicArchive),
    ]
}

fn make_spec<'a>(
    name: &'a str,
    version: u64,
    licence: Option<&'a str>,
    description: Option<&'a str>,
    categories: &'a [&'a str],
) -> ProgramSpec<'a> {
    ProgramSpec {
        name,
        version,
        licence,
        description,
        categories,
        http_fetch_sources: &[],
        level: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_export_decode_record_and_tamper_invariants(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        name in arb_name(),
        version in any::<u64>(),
        licence in prop::option::of("[A-Za-z0-9 ._-]{1,32}"),
        description in prop::option::of("[A-Za-z0-9 ._-]{1,48}"),
        cat_a in arb_category(),
        cat_b in arb_category(),
        flip_idx in any::<usize>(),
    ) {
        let author = SigningKey::from_bytes(&key_bytes);
        let cats: Vec<&str> = if cat_a == cat_b {
            vec![cat_a.as_str()]
        } else {
            vec![cat_a.as_str(), cat_b.as_str()]
        };
        let spec = make_spec(
            &name,
            version,
            licence.as_deref(),
            description.as_deref(),
            &cats,
        );

        let exported = export(payload.clone(), spec, &author);
        prop_assert!(exported.is_ok());
        if let Ok(bundle) = exported {
            let encoded = bundle.to_bytes();
            let decoded_res = ProgramBundle::decode(&encoded);
            prop_assert!(decoded_res.is_ok());
            if let Ok(decoded) = decoded_res {
                prop_assert_eq!(decoded.identity(), bundle.identity());
                prop_assert_eq!(decoded.payload(), payload.as_slice());
                prop_assert_eq!(decoded.bundle_signature(), bundle.bundle_signature());
                prop_assert!(decoded.manifest().lineage.is_empty());
                prop_assert!(decoded.manifest().parent().is_none());

                let record = decoded.record();
                prop_assert!(record.describes(&bundle));
                let verified_manifest = record.verify();
                prop_assert!(verified_manifest.is_ok());
                if let Ok(m) = verified_manifest {
                    prop_assert_eq!(&m, bundle.manifest());
                }
            }

            // Flip one bit inside the trailing payload slice and assert ContentHash refusal.
            let payload_start = encoded.len().saturating_sub(payload.len());
            let target_offset = payload_start.saturating_add(flip_idx % payload.len());
            let mut tampered = encoded;
            if let Some(byte) = tampered.get_mut(target_offset) {
                *byte ^= 0x01;
            }
            match ProgramBundle::decode(&tampered) {
                Err(err @ BundleError::ContentHash { .. }) => {
                    prop_assert_eq!(err.check(), "content_hash");
                }
                other => {
                    prop_assert!(
                        false,
                        "expected BundleError::ContentHash after payload tamper, got {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn prop_fork_lineage_chain_and_channel_invariants(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 1..=128),
        payload_b in prop::collection::vec(any::<u8>(), 1..=128),
        name_a in arb_name(),
        name_b in arb_name(),
        ver_a in any::<u64>(),
        ver_b in any::<u64>(),
        changelog in prop::option::of("[A-Za-z0-9][A-Za-z0-9 ._-]{0,40}"),
    ) {
        let author_a = SigningKey::from_bytes(&key_a);
        let author_b = SigningKey::from_bytes(&key_b);
        let parent_res = export(
            payload_a,
            make_spec(&name_a, ver_a, Some("MIT"), None, &[]),
            &author_a,
        );
        prop_assert!(parent_res.is_ok());
        if let Ok(parent) = parent_res {
            // Ensure distinct child identity if author/name/ver/payload happen to collide.
            let child_ver = if ver_a == ver_b {
                ver_b.wrapping_add(1)
            } else {
                ver_b
            };
            let child_res = fork_with_changelog(
                &parent,
                payload_b,
                make_spec(&name_b, child_ver, Some("Apache-2.0"), None, &[]),
                changelog.as_deref(),
                &author_b,
            );
            prop_assert!(child_res.is_ok());
            if let Ok(child) = child_res {
                prop_assert_eq!(child.manifest().lineage.as_slice(), &[parent.identity()]);
                prop_assert_eq!(child.manifest().parent(), Some(&parent.identity()));
                prop_assert_eq!(child.manifest().changelog.as_deref(), changelog.as_deref());
                prop_assert!(child.record().verify().is_ok());
                prop_assert!(ProgramBundle::decode(&child.to_bytes()).is_ok());

                // same_channel is reflexive, symmetric, and depends strictly on (author, name).
                let id_p = parent.identity();
                let id_c = child.identity();
                prop_assert!(id_p.same_channel(&id_p));
                prop_assert_eq!(id_p.same_channel(&id_c), id_c.same_channel(&id_p));
                let expected_same = id_p.author == id_c.author && id_p.name == id_c.name;
                prop_assert_eq!(id_p.same_channel(&id_c), expected_same);

                let bumped = ProgramIdentity {
                    author: id_p.author.clone(),
                    name: id_p.name.clone(),
                    version: id_p.version.wrapping_add(1),
                    content_hash: "0".repeat(64),
                };
                prop_assert!(id_p.same_channel(&bumped));
            }
        }
    }

    #[test]
    fn prop_viewer_tagged_json_roundtrip_and_strict_field_rejection(
        viewer in arb_viewer(),
        pid in any::<u64>(),
        role in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let encoded = serde_json::to_string(&viewer);
        prop_assert!(encoded.is_ok());
        if let Ok(wire) = encoded {
            let decoded = serde_json::from_str::<Viewer>(&wire);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, viewer);
            }

            // Injecting an unknown key must always fail closed.
            let with_extra = format!("{},\"extra\":1}}", wire.trim_end_matches('}'));
            prop_assert!(serde_json::from_str::<Viewer>(&with_extra).is_err());
        }

        // Cross-variant field leakage must fail closed.
        let bad_seat = format!("{{\"kind\":\"seat\",\"pid\":{pid},\"role\":\"{role}\"}}");
        let bad_spectator = format!("{{\"kind\":\"spectator\",\"pid\":{pid}}}");
        let bad_archive = format!("{{\"kind\":\"public_archive\",\"role\":\"{role}\"}}");
        prop_assert!(serde_json::from_str::<Viewer>(&bad_seat).is_err());
        prop_assert!(serde_json::from_str::<Viewer>(&bad_spectator).is_err());
        prop_assert!(serde_json::from_str::<Viewer>(&bad_archive).is_err());
    }

    #[test]
    fn prop_portable_category_and_release_manifest_identity_invariants(
        valid_cat in "[a-z0-9-]{1,64}",
        upper_suffix in "[A-Z]{1,8}",
        extra_len in 1_usize..=16_usize,
        manifest_a in "[a-zA-Z0-9{}:\", _-]{1,64}",
        manifest_b in "[a-zA-Z0-9{}:\", _-]{1,64}",
    ) {
        prop_assert!(is_portable_category(&valid_cat));
        prop_assert!(!is_portable_category(""));
        let upper_cat = format!("{valid_cat}{upper_suffix}");
        let suffixed_cat = format!("{valid_cat}_x");
        prop_assert!(!is_portable_category(&upper_cat));
        prop_assert!(!is_portable_category(&suffixed_cat));
        prop_assert!(!is_portable_category(&"a".repeat(MAX_CATEGORY_BYTES.saturating_add(extra_len))));

        let id_a1 = release_manifest_identity(&manifest_a);
        let id_a2 = release_manifest_identity(&manifest_a);
        prop_assert_eq!(&id_a1, &id_a2);
        prop_assert_eq!(id_a1.len(), 64);
        prop_assert!(id_a1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        if manifest_a != manifest_b {
            prop_assert_ne!(id_a1, release_manifest_identity(&manifest_b));
        }
    }
}

#[test]
fn export_and_profile_boundary_rejections() {
    let author = SigningKey::from_bytes(&[7_u8; 32]);
    let payload = b"\0asm\x01\0\0\0".to_vec();

    // Empty payload -> Payload error.
    let empty_payload = export(Vec::new(), make_spec("valid", 1, None, None, &[]), &author);
    assert!(matches!(empty_payload, Err(BundleError::Payload(_))));

    // Empty name, control-char name, and overlong name -> Manifest error.
    let overlong_name = "a".repeat(MAX_NAME_BYTES.saturating_add(1));
    for bad_name in ["", "bad\x00name", overlong_name.as_str()] {
        let res = export(
            payload.clone(),
            make_spec(bad_name, 1, None, None, &[]),
            &author,
        );
        assert!(
            matches!(res, Err(BundleError::Manifest(_))),
            "expected Manifest error for name `{bad_name:?}`"
        );
    }

    // Whitespace-only changelog -> Manifest error.
    let blank_cl = export_with_changelog(
        payload.clone(),
        make_spec("valid", 1, None, None, &[]),
        Some("   \t\n  "),
        &author,
    );
    assert!(matches!(blank_cl, Err(BundleError::Manifest(_))));

    // Duplicate categories -> Manifest error.
    let dup_cats = export(
        payload.clone(),
        make_spec("valid", 1, None, None, &["games", "games"]),
        &author,
    );
    assert!(matches!(dup_cats, Err(BundleError::Manifest(_))));

    // Supported GuestProfile::plaza_v1 succeeds; unsupported profile fails with Profile error.
    let ok_profile = export_with_profile(
        payload.clone(),
        make_spec("valid", 1, None, None, &[]),
        GuestProfile::plaza_v1(),
        &author,
    );
    assert!(ok_profile.is_ok());
    if let Ok(bundle) = ok_profile {
        assert_eq!(bundle.manifest().profile, Some(GuestProfile::plaza_v1()));
        assert!(ProgramBundle::decode(&bundle.to_bytes()).is_ok());
    }

    let bad_profile = export_with_profile(
        payload,
        make_spec("valid", 1, None, None, &[]),
        GuestProfile {
            compiler_dialect: "unknown-v99".to_owned(),
            state_codec: "binary-v99".to_owned(),
        },
        &author,
    );
    assert!(matches!(
        bad_profile,
        Err(ref err @ BundleError::Profile(_)) if err.check() == "profile"
    ));
}

#[test]
fn decode_framing_magic_and_truncation_rejections() {
    let mut bad_cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"wrong-magic\n".to_vec(),
        BUNDLE_MAGIC
            .get(..BUNDLE_MAGIC.len().saturating_sub(1))
            .unwrap_or_default()
            .to_vec(),
    ];

    // Magic followed by truncated 2-byte length prefix.
    let mut trunc_len = BUNDLE_MAGIC.to_vec();
    trunc_len.extend_from_slice(&[0x01, 0x00]);
    bad_cases.push(trunc_len);

    // Magic followed by manifest length exceeding MAX_MANIFEST_BYTES.
    let mut over_limit = BUNDLE_MAGIC.to_vec();
    let too_big = u32::try_from(MAX_MANIFEST_BYTES.saturating_add(1)).unwrap_or(u32::MAX);
    over_limit.extend_from_slice(&too_big.to_le_bytes());
    bad_cases.push(over_limit);

    // Magic followed by declared 16-byte manifest with only 4 bytes present.
    let mut trunc_body = BUNDLE_MAGIC.to_vec();
    trunc_body.extend_from_slice(&16_u32.to_le_bytes());
    trunc_body.extend_from_slice(b"{}  ");
    bad_cases.push(trunc_body);

    for case in &bad_cases {
        let res = ProgramBundle::decode(case);
        assert!(
            matches!(res, Err(ref err @ BundleError::Framing(_)) if err.check() == "framing"),
            "expected Framing error for {} bytes, got {res:?}",
            case.len()
        );
    }
}
