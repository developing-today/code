//! Property-based tests for `id_worlds::program_gallery_operator` (Refs #20785).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, is_portable_category};
use id_worlds::program_gallery_operator::{
    MAX_COLLECTION_ITEMS, MAX_OPERATOR_TAGS, MAX_TITLE_BYTES, OperatorData, OperatorError,
    OperatorOverlay, SignedCollection, check_author_key,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use tempfile::tempdir;

fn portable_slug_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,24}"
}

fn valid_title_strategy() -> impl Strategy<Value = String> {
    "[ -~]{0,64}"
}

fn program_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        any::<[u8; 32]>(),
        "[a-z0-9_-]{1,20}",
        any::<u64>(),
        any::<[u8; 32]>(),
    )
        .prop_map(|(author_seed, name, version, content_hash)| {
            let author_key = SigningKey::from_bytes(&author_seed);
            ProgramIdentity {
                author: encode_hex(&author_key.verifying_key().to_bytes()),
                name,
                version,
                content_hash: encode_hex(&content_hash),
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn signed_collection_roundtrips_and_rejects_tampering(
        operator_seed in any::<[u8; 32]>(),
        name in portable_slug_strategy(),
        title in valid_title_strategy(),
        revision in any::<u64>(),
        items in prop::collection::vec(program_identity_strategy(), 0..=4),
    ) {
        let operator = SigningKey::from_bytes(&operator_seed);
        let expected_operator_hex = encode_hex(&operator.verifying_key().to_bytes());

        let signed = SignedCollection::sign(&name, &title, revision, items.clone(), &operator)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        prop_assert_eq!(verified.operator, expected_operator_hex);
        prop_assert_eq!(verified.name, name);
        prop_assert_eq!(verified.title, title);
        prop_assert_eq!(verified.revision, revision);
        prop_assert_eq!(verified.items, items);

        // Mutating the signature must fail verification.
        let mut bad_sig = signed.clone();
        let replacement = if bad_sig.signature.starts_with('0') { "1" } else { "0" };
        bad_sig.signature.replace_range(0..1, replacement);
        prop_assert_eq!(bad_sig.verify(), Err(OperatorError::Signature));

        // Mutating the signed JSON payload must fail verification.
        let mut bad_body = signed;
        bad_body.collection.push(' ');
        prop_assert_eq!(bad_body.verify(), Err(OperatorError::Signature));
    }

    #[test]
    fn signed_collection_enforces_name_title_and_item_bounds(
        operator_seed in any::<[u8; 32]>(),
        bad_name in prop_oneof![Just(String::new()), Just("Bad_Name".to_owned()), Just("UPPER".to_owned())],
        ctrl in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\t')],
        extra_bytes in 1usize..=32usize,
    ) {
        let operator = SigningKey::from_bytes(&operator_seed);

        prop_assert!(matches!(
            SignedCollection::sign(&bad_name, "Valid Title", 1, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));

        let ctrl_title = format!("Title{ctrl}Bad");
        prop_assert!(matches!(
            SignedCollection::sign("featured", &ctrl_title, 1, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));

        let long_title = "x".repeat(MAX_TITLE_BYTES + extra_bytes);
        prop_assert!(matches!(
            SignedCollection::sign("featured", &long_title, 1, Vec::new(), &operator),
            Err(OperatorError::Collection(_))
        ));

        let author = encode_hex(&operator.verifying_key().to_bytes());
        let item = ProgramIdentity {
            author,
            name: "demo".to_owned(),
            version: 1,
            content_hash: encode_hex(&[0xaa; 32]),
        };
        let too_many_items = vec![item; MAX_COLLECTION_ITEMS + 1];
        prop_assert!(matches!(
            SignedCollection::sign("featured", "Valid", 1, too_many_items, &operator),
            Err(OperatorError::Collection(_))
        ));
    }

    #[test]
    fn operator_data_insert_collection_enforces_monotonic_revisions(
        operator_seed in any::<[u8; 32]>(),
        name in portable_slug_strategy(),
        r1 in 1u64..=10_000u64,
        lower_delta in 0u64..=1u64,
        higher_delta in 1u64..=100u64,
    ) {
        let operator = SigningKey::from_bytes(&operator_seed);
        let mut data = OperatorData::default();

        let first = SignedCollection::sign(&name, "First", r1, Vec::new(), &operator)
            .map_err(|err| TestCaseError::fail(format!("first sign failed: {err}")))?;
        let kept_first = data
            .insert_collection(first)
            .map_err(|err| TestCaseError::fail(format!("first insert failed: {err}")))?;
        prop_assert!(kept_first);

        let stale = SignedCollection::sign(
            &name,
            "Stale",
            r1.saturating_sub(lower_delta),
            Vec::new(),
            &operator,
        )
        .map_err(|err| TestCaseError::fail(format!("stale sign failed: {err}")))?;
        let kept_stale = data
            .insert_collection(stale)
            .map_err(|err| TestCaseError::fail(format!("stale insert failed: {err}")))?;
        prop_assert!(!kept_stale);

        let newer_rev = r1.saturating_add(higher_delta);
        let newer = SignedCollection::sign(&name, "Newer", newer_rev, Vec::new(), &operator)
            .map_err(|err| TestCaseError::fail(format!("newer sign failed: {err}")))?;
        let kept_newer = data
            .insert_collection(newer)
            .map_err(|err| TestCaseError::fail(format!("newer insert failed: {err}")))?;
        prop_assert!(kept_newer);

        let key = (encode_hex(&operator.verifying_key().to_bytes()), name);
        let stored = data
            .collections
            .get(&key)
            .ok_or_else(|| TestCaseError::fail("collection missing after insert"))?
            .verify()
            .map_err(|err| TestCaseError::fail(format!("stored verify failed: {err}")))?;
        prop_assert_eq!(stored.revision, newer_rev);
        prop_assert_eq!(stored.title.as_str(), "Newer");
    }

    #[test]
    fn operator_overlay_and_author_key_enforce_hex_and_tag_invariants(
        key_bytes in any::<[u8; 32]>(),
        tags in prop::collection::vec(portable_slug_strategy(), 0..=MAX_OPERATOR_TAGS),
        extra_tag in portable_slug_strategy(),
    ) {
        let key_hex = encode_hex(&key_bytes);
        prop_assert_eq!(check_author_key(&key_hex), Ok(()));

        let upper_hex = key_hex.to_ascii_uppercase();
        if upper_hex != key_hex {
            prop_assert_eq!(check_author_key(&upper_hex), Err(OperatorError::AuthorKey));
        }
        prop_assert_eq!(check_author_key(&key_hex[..62]), Err(OperatorError::AuthorKey));

        let mut programs = BTreeMap::new();
        programs.insert(key_hex.clone(), tags.clone());
        let overlay = OperatorOverlay {
            programs,
            authors: BTreeMap::new(),
        };
        prop_assert_eq!(overlay.check(), Ok(()));

        let mut too_many = vec![extra_tag; MAX_OPERATOR_TAGS + 1];
        too_many.truncate(MAX_OPERATOR_TAGS + 1);
        let mut bad_overlay = OperatorOverlay::default();
        bad_overlay.authors.insert(key_hex.clone(), too_many);
        prop_assert!(matches!(bad_overlay.check(), Err(OperatorError::Overlay(_))));

        let invalid_tag = "Bad_Tag".to_owned();
        prop_assert!(!is_portable_category(&invalid_tag));
        let mut bad_tag_overlay = OperatorOverlay::default();
        bad_tag_overlay.programs.insert(key_hex, vec![invalid_tag]);
        prop_assert!(matches!(
            bad_tag_overlay.check(),
            Err(OperatorError::Overlay(_))
        ));
    }

    #[test]
    fn operator_data_save_and_load_roundtrip_on_disk(
        operator_seed in any::<[u8; 32]>(),
        program_hash in any::<[u8; 32]>(),
        name in portable_slug_strategy(),
        title in valid_title_strategy(),
        revision in any::<u64>(),
        tags in prop::collection::vec(portable_slug_strategy(), 0..=4),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let operator = SigningKey::from_bytes(&operator_seed);
        let signed = SignedCollection::sign(&name, &title, revision, Vec::new(), &operator)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut overlay = OperatorOverlay::default();
        overlay.programs.insert(encode_hex(&program_hash), tags);

        OperatorData::save_collection(dir.path(), &signed)
            .map_err(|err| TestCaseError::fail(format!("save_collection failed: {err}")))?;
        OperatorData::save_overlay(dir.path(), &overlay)
            .map_err(|err| TestCaseError::fail(format!("save_overlay failed: {err}")))?;

        let loaded = OperatorData::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("load failed: {err}")))?;
        prop_assert_eq!(loaded.overlay, overlay);

        let key = (encode_hex(&operator.verifying_key().to_bytes()), name);
        let loaded_signed = loaded
            .collections
            .get(&key)
            .ok_or_else(|| TestCaseError::fail("saved collection not loaded"))?;
        prop_assert_eq!(loaded_signed, &signed);
    }
}
