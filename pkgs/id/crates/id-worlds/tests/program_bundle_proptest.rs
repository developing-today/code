//! Property-based tests for `id_worlds::program_bundle` (`Viewer`, `ProgramBundle`, `BundleRecord`, `is_portable_category`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BundleError, GuestProfile, MAX_CATEGORY_BYTES, MAX_NAME_BYTES, PLAZA_COMPILER_DIALECT,
    PLAZA_STATE_CODEC, ProgramBundle, ProgramSpec, Viewer, export, export_with_changelog,
    export_with_profile, fork, is_portable_category, release_manifest_identity,
};
use proptest::prelude::*;

fn test_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_viewer() -> impl Strategy<Value = Viewer> {
    prop_oneof![
        any::<u64>().prop_map(|pid| Viewer::Seat { pid }),
        (any::<u64>(), "[a-zA-Z0-9_-]{0,24}").prop_map(|(pid, role)| Viewer::Role { pid, role }),
        Just(Viewer::Spectator),
        Just(Viewer::PublicArchive),
    ]
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{0,31}".prop_filter("within MAX_NAME_BYTES", |s| {
        !s.is_empty() && s.len() <= MAX_NAME_BYTES
    })
}

fn arb_portable_category() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,24}".prop_filter("within MAX_CATEGORY_BYTES", |s| {
        s.len() <= MAX_CATEGORY_BYTES
    })
}

proptest! {
    #[test]
    fn viewer_json_roundtrip_and_strict_unknown_field_rejection(viewer in arb_viewer()) {
        let json = serde_json::to_string(&viewer)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: Viewer = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, viewer);

        let extra_spectator = r#"{"kind":"spectator","pid":1}"#;
        prop_assert!(serde_json::from_str::<Viewer>(extra_spectator).is_err());

        let extra_archive = r#"{"kind":"public_archive","role":"mod"}"#;
        prop_assert!(serde_json::from_str::<Viewer>(extra_archive).is_err());

        let extra_seat = r#"{"kind":"seat","pid":7,"role":"admin"}"#;
        prop_assert!(serde_json::from_str::<Viewer>(extra_seat).is_err());
    }

    #[test]
    fn is_portable_category_matches_ascii_charset_and_bounds(s in "\\PC{0,80}") {
        let expected = !s.is_empty()
            && s.len() <= MAX_CATEGORY_BYTES
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        prop_assert_eq!(is_portable_category(&s), expected);
    }

    #[test]
    fn export_to_bytes_decode_and_record_verify_roundtrip(
        seed in 1u8..=250,
        name in arb_valid_name(),
        version in 1u64..=10_000,
        category in arb_portable_category(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = test_signing_key(seed);
        let cats = [category.as_str()];
        let spec = ProgramSpec {
            name: &name,
            version,
            licence: Some("MIT OR Apache-2.0"),
            description: Some("proptest bundle"),
            categories: &cats,
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(payload.clone(), spec, &key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let bytes = bundle.to_bytes();
        let decoded = ProgramBundle::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

        prop_assert_eq!(decoded.manifest(), bundle.manifest());
        prop_assert_eq!(decoded.payload(), payload.as_slice());
        prop_assert_eq!(decoded.identity(), bundle.identity());
        prop_assert_eq!(decoded.bundle_signature(), bundle.bundle_signature());

        let record = decoded.record();
        prop_assert!(record.describes(&decoded));
        let verified_manifest = record
            .verify()
            .map_err(|err| TestCaseError::fail(format!("record verify failed: {err}")))?;
        prop_assert_eq!(&verified_manifest, decoded.manifest());

        let id_a = release_manifest_identity(&record.manifest);
        let id_b = release_manifest_identity(&record.manifest);
        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);
        prop_assert!(id_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    }

    #[test]
    fn tampered_bundle_bytes_or_empty_payload_fail_closed(
        seed in 1u8..=250,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let key = test_signing_key(seed);
        let empty_spec = ProgramSpec {
            name: "empty-check",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let empty_res = export(Vec::new(), empty_spec, &key);
        match empty_res {
            Err(err @ BundleError::Payload(_)) => prop_assert_eq!(err.check(), "payload"),
            other => return Err(TestCaseError::fail(format!("expected Payload error, got {other:?}"))),
        }

        let bundle = export(payload, empty_spec, &key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let mut bytes = bundle.to_bytes();
        let idx = flip_idx.index(bytes.len());
        bytes[idx] ^= 0xFF;
        prop_assert!(ProgramBundle::decode(&bytes).is_err());
    }

    #[test]
    fn fork_appends_parent_identity_to_lineage_and_verifies(
        parent_seed in 1u8..=120,
        child_seed in 121u8..=240,
        parent_payload in prop::collection::vec(any::<u8>(), 1..48),
        child_payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let parent_key = test_signing_key(parent_seed);
        let child_key = test_signing_key(child_seed);
        let parent_spec = ProgramSpec {
            name: "origin-app",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let parent = export(parent_payload, parent_spec, &parent_key)
            .map_err(|err| TestCaseError::fail(format!("parent export failed: {err}")))?;

        let child_spec = ProgramSpec {
            name: "forked-app",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let child = fork(&parent, child_payload, child_spec, &child_key)
            .map_err(|err| TestCaseError::fail(format!("fork failed: {err}")))?;

        prop_assert_eq!(child.manifest().lineage.len(), 1);
        prop_assert_eq!(child.manifest().parent(), Some(&parent.identity()));
        let decoded = ProgramBundle::decode(&child.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("fork decode failed: {err}")))?;
        prop_assert_eq!(decoded.manifest().parent(), Some(&parent.identity()));
    }

    #[test]
    fn invalid_profile_or_blank_changelog_rejected_before_signing(
        seed in 1u8..=250,
        bad_dialect in "[a-z0-9-]{1,16}",
        spaces in 0usize..=12,
    ) {
        prop_assume!(bad_dialect != PLAZA_COMPILER_DIALECT);
        let key = test_signing_key(seed);
        let spec = ProgramSpec {
            name: "profile-check",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bad_profile = GuestProfile {
            compiler_dialect: bad_dialect,
            state_codec: PLAZA_STATE_CODEC.to_owned(),
        };
        match export_with_profile(b"wasm".to_vec(), spec, bad_profile, &key) {
            Err(err @ BundleError::Profile(_)) => prop_assert_eq!(err.check(), "profile"),
            other => return Err(TestCaseError::fail(format!("expected Profile error, got {other:?}"))),
        }

        let blank = " ".repeat(spaces);
        match export_with_changelog(b"wasm".to_vec(), spec, Some(&blank), &key) {
            Err(err @ BundleError::Manifest(_)) => prop_assert_eq!(err.check(), "manifest"),
            other => return Err(TestCaseError::fail(format!("expected Manifest error, got {other:?}"))),
        }
    }
}
