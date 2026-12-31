//! Property-based edge-case tests for `id_worlds::program_gallery_operator`.
//!
//! Covers `SignedCollection` signing/verification and tamper rejection,
//! `OperatorOverlay` bounds and portable-tag validation, `check_author_key`
//! canonical hex validation, `OperatorData::insert_collection` monotonic
//! revision semantics, and on-disk save/load round-trips.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, MAX_TITLE_BYTES, OperatorData, OperatorError, OperatorOverlay,
    SignedCollection, check_author_key,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use tempfile::TempDir;

fn hex32_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| encode_hex(&bytes))
}

/// A valid author key: `check_identity` (program_bundle.rs) requires the
/// author to parse as an Ed25519 verifying key, which arbitrary 32-byte
/// hex usually is not, so derive it from a signing-key seed.
fn author_key_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>()
        .prop_map(|seed| encode_hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes()))
}

fn portable_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9-]{0,20}"
}

fn safe_title_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{0,40}"
}

fn program_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        author_key_strategy(),
        portable_name_strategy(),
        any::<u64>(),
        hex32_strategy(),
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

proptest! {
    #[test]
    fn signed_collection_roundtrip_tamper_and_bounds_rejection(
        key_bytes in any::<[u8; 32]>(),
        name in portable_name_strategy(),
        title in safe_title_strategy(),
        revision in any::<u64>(),
        items in prop::collection::vec(program_identity_strategy(), 0..5),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let signed = match SignedCollection::sign(&name, &title, revision, items.clone(), &key) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "valid SignedCollection::sign failed: {err}");
                return Ok(());
            }
        };
        let verified = match signed.verify() {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "SignedCollection::verify failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(verified.operator, encode_hex(key.verifying_key().as_bytes()));
        prop_assert_eq!(verified.name, name.clone());
        prop_assert_eq!(verified.title, title.clone());
        prop_assert_eq!(verified.revision, revision);
        prop_assert_eq!(verified.items, items.clone());

        let mut bad_sig = signed.clone();
        bad_sig.signature = "00".repeat(64);
        prop_assert_eq!(bad_sig.verify(), Err(OperatorError::Signature));

        let mut tampered_doc = signed;
        tampered_doc.collection.push(' ');
        prop_assert_eq!(tampered_doc.verify(), Err(OperatorError::Signature));

        prop_assert!(SignedCollection::sign("Bad_Name", &title, revision, Vec::new(), &key).is_err());
        prop_assert!(SignedCollection::sign(&name, "bad\ntitle", revision, Vec::new(), &key).is_err());
        let too_long_title = "a".repeat(MAX_TITLE_BYTES + 1);
        prop_assert!(SignedCollection::sign(&name, &too_long_title, revision, Vec::new(), &key).is_err());
    }

    #[test]
    fn operator_overlay_check_bounds_and_portable_tag_validation(
        prog_key in hex32_strategy(),
        author_key in hex32_strategy(),
        prog_tags in prop::collection::vec(portable_name_strategy(), 0..=4),
        author_tags in prop::collection::vec(portable_name_strategy(), 0..=4),
    ) {
        let mut programs = BTreeMap::new();
        programs.insert(prog_key.clone(), prog_tags);
        let mut authors = BTreeMap::new();
        authors.insert(author_key, author_tags);
        let overlay = OperatorOverlay { programs, authors };
        prop_assert!(overlay.check().is_ok());

        let mut bad_hex = OperatorOverlay::default();
        bad_hex.programs.insert("not-valid-hex".to_owned(), vec!["featured".to_owned()]);
        prop_assert!(matches!(bad_hex.check(), Err(OperatorError::Overlay(_))));

        let mut too_many = OperatorOverlay::default();
        too_many.programs.insert(
            prog_key.clone(),
            (0..=MAX_OPERATOR_TAGS).map(|i| format!("tag-{i}")).collect(),
        );
        prop_assert!(matches!(too_many.check(), Err(OperatorError::Overlay(_))));

        let mut bad_tag = OperatorOverlay::default();
        bad_tag.programs.insert(prog_key, vec!["Bad_Tag".to_owned()]);
        prop_assert!(matches!(bad_tag.check(), Err(OperatorError::Overlay(_))));
    }

    #[test]
    fn check_author_key_accepts_32_byte_lower_hex_and_rejects_malformed(
        key_bytes in any::<[u8; 32]>(),
        short_len in 0usize..63usize,
    ) {
        let valid = encode_hex(&key_bytes);
        prop_assert!(check_author_key(&valid).is_ok());

        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert_eq!(check_author_key(&upper), Err(OperatorError::AuthorKey));
        }

        let truncated: String = valid.chars().take(short_len).collect();
        prop_assert_eq!(check_author_key(&truncated), Err(OperatorError::AuthorKey));
    }

    #[test]
    fn operator_data_insert_collection_keeps_strictly_higher_revision(
        key_bytes in any::<[u8; 32]>(),
        name in portable_name_strategy(),
        base_rev in 1u64..10_000u64,
        delta in 1u64..1_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let c_mid = match SignedCollection::sign(&name, "mid", base_rev, Vec::new(), &key) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "sign mid failed: {err}");
                return Ok(());
            }
        };
        let c_low = match SignedCollection::sign(&name, "low", base_rev.saturating_sub(1), Vec::new(), &key) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "sign low failed: {err}");
                return Ok(());
            }
        };
        let c_high = match SignedCollection::sign(&name, "high", base_rev.saturating_add(delta), Vec::new(), &key) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "sign high failed: {err}");
                return Ok(());
            }
        };

        let mut data = OperatorData::default();
        prop_assert_eq!(data.insert_collection(c_mid.clone()), Ok(true));
        prop_assert_eq!(data.insert_collection(c_mid), Ok(false));
        prop_assert_eq!(data.insert_collection(c_low), Ok(false));
        prop_assert_eq!(data.insert_collection(c_high.clone()), Ok(true));

        let map_key = (encode_hex(key.verifying_key().as_bytes()), name);
        prop_assert_eq!(data.collections.get(&map_key), Some(&c_high));
    }

    #[test]
    fn operator_data_save_and_load_roundtrip_in_tempdir(
        key_bytes in any::<[u8; 32]>(),
        name in portable_name_strategy(),
        title in safe_title_strategy(),
        revision in any::<u64>(),
        prog_hash in hex32_strategy(),
        tag in portable_name_strategy(),
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let key = SigningKey::from_bytes(&key_bytes);
        let signed = match SignedCollection::sign(&name, &title, revision, Vec::new(), &key) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };
        let mut overlay = OperatorOverlay::default();
        overlay.programs.insert(prog_hash, vec![tag]);

        prop_assert!(OperatorData::save_overlay(dir.path(), &overlay).is_ok());
        prop_assert!(OperatorData::save_collection(dir.path(), &signed).is_ok());

        let loaded = match OperatorData::load(dir.path()) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "OperatorData::load failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(loaded.overlay, overlay);
        let map_key = (encode_hex(key.verifying_key().as_bytes()), name);
        prop_assert_eq!(loaded.collections.get(&map_key), Some(&signed));
    }
}
