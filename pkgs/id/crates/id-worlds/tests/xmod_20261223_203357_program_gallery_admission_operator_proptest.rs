//! Cross-module property-based tests for `program_gallery`,
//! `program_gallery_admission`, and `program_gallery_operator`
//! (`id-worlds` audit batch `20261223-203357`).

use std::collections::BTreeMap;
use std::str::FromStr as _;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery::{MAX_QUERY_BYTES, SearchError, SearchIndex, SearchQuery};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionConfig, AdmissionError, AdmissionPosture, MAX_NOTE_BYTES, ReasonClass,
};
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, OperatorError, OperatorOverlay, SignedCollection, check_author_key,
};
use proptest::prelude::*;

fn hex_of_byte(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop::sample::select(ReasonClass::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SearchIndex::search` rejects any query text strictly longer than
    /// `MAX_QUERY_BYTES` with `SearchError::QueryTooLong(len)` and accepts all
    /// queries at or below the byte limit.
    #[test]
    fn search_index_rejects_oversized_queries_and_accepts_bounded(
        len in 0_usize..=(MAX_QUERY_BYTES + 64),
        limit in prop::option::of(0_usize..=500),
    ) {
        let index = SearchIndex::default();
        let query = SearchQuery {
            text: "a".repeat(len),
            category: None,
            limit,
        };
        let result = index.search(&query);
        if len > MAX_QUERY_BYTES {
            prop_assert_eq!(result, Err(SearchError::QueryTooLong(len)));
        } else {
            prop_assert_eq!(result, Ok(Vec::new()));
        }
    }

    /// `ReasonClass` and `AdmissionPosture` round-trip through their wire
    /// strings, and `AdmissionConfig` with empty trusted keys validates and
    /// round-trips cleanly through JSON.
    #[test]
    fn reason_class_and_posture_wire_roundtrip(
        reason in reason_strategy(),
        posture_reviewed in any::<bool>(),
        hours in 0_u32..=720,
    ) {
        let wire = reason.as_str();
        let Ok(parsed_reason) = ReasonClass::from_str(wire) else {
            return Err(TestCaseError::fail("ReasonClass::from_str failed on wire name"));
        };
        prop_assert_eq!(parsed_reason, reason);
        prop_assert_eq!(
            ReasonClass::from_str("illegal-content"),
            Ok(ReasonClass::IllegalContent)
        );

        let posture = if posture_reviewed {
            AdmissionPosture::Reviewed
        } else {
            AdmissionPosture::Open
        };
        let Ok(parsed_posture) = AdmissionPosture::from_str(posture.as_str()) else {
            return Err(TestCaseError::fail("AdmissionPosture::from_str failed"));
        };
        prop_assert_eq!(parsed_posture, posture);

        let config = AdmissionConfig {
            posture,
            response_hours: BTreeMap::from([(reason, hours)]),
            trusted_tombstone_keys: Default::default(),
        };
        prop_assert!(config.validate().is_ok());

        let Ok(json) = serde_json::to_string(&config) else {
            return Err(TestCaseError::fail("failed to serialize AdmissionConfig"));
        };
        let Ok(back) = serde_json::from_str::<AdmissionConfig>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize AdmissionConfig"));
        };
        prop_assert_eq!(back, config);
    }

    /// `Admission` enforces Open vs Reviewed posture state transitions,
    /// append-only `TransparencyList` sequence numbering, and `MAX_NOTE_BYTES`.
    #[test]
    fn admission_open_vs_reviewed_lifecycle_invariants(
        author_byte in 1_u8..=250,
        hash_byte in 1_u8..=250,
        reason in reason_strategy(),
        at_secs in 1_u64..=10_000_000,
        note_len in 0_usize..=32,
    ) {
        let author_key = SigningKey::from_bytes(&[author_byte; 32]);
        let id = ProgramIdentity {
            author: author_key
                .verifying_key()
                .to_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            name: "demo-app".to_owned(),
            version: 1,
            content_hash: hex_of_byte(hash_byte),
        };
        let note = Some("n".repeat(note_len));

        // Open posture: listed -> remove -> hidden -> reinstate -> listed.
        let mut open = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Open,
            ..AdmissionConfig::default()
        });
        prop_assert!(open.lists(&id.content_hash));

        let too_long = Some("x".repeat(MAX_NOTE_BYTES + 1));
        prop_assert_eq!(
            open.remove(id.clone(), reason, at_secs, too_long, None),
            Err(AdmissionError::Note)
        );

        let Ok(removed) = open.remove(id.clone(), reason, at_secs, note.clone(), None) else {
            return Err(TestCaseError::fail("open.remove failed on listed item"));
        };
        prop_assert_eq!(removed.sequence, 1);
        prop_assert!(!open.lists(&id.content_hash));
        prop_assert!(open.list().hides(&id.content_hash));

        let Ok(reinstated) = open.reinstate(&id.content_hash, at_secs + 1, note, None) else {
            return Err(TestCaseError::fail("open.reinstate failed on removed item"));
        };
        prop_assert_eq!(reinstated.sequence, 2);
        prop_assert_eq!(reinstated.reverses, Some(1));
        prop_assert!(open.lists(&id.content_hash));

        // Reviewed posture: pending -> approve -> listed.
        let mut reviewed = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            ..AdmissionConfig::default()
        });
        prop_assert!(reviewed.is_pending(&id.content_hash));
        prop_assert!(!reviewed.lists(&id.content_hash));
        prop_assert!(reviewed.approve(&id.content_hash, None).is_ok());
        prop_assert!(reviewed.lists(&id.content_hash));
        prop_assert!(!reviewed.is_pending(&id.content_hash));
    }

    /// `SignedCollection::sign` produces a signature that verifies back to the
    /// exact `Collection` fields, and mutating the signature causes
    /// `OperatorError::Signature`.
    #[test]
    fn signed_collection_sign_verify_and_tamper_rejection(
        seed in prop::array::uniform32(any::<u8>()),
        name in "[a-z][a-z0-9-]{0,14}",
        title in "[A-Za-z0-9 _-]{1,32}",
        revision in 0_u64..=1_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let item = ProgramIdentity {
            author: hex_of_byte(0x11),
            name: "chess".to_owned(),
            version: 1,
            content_hash: hex_of_byte(0x22),
        };
        let Ok(signed) = SignedCollection::sign(&name, &title, revision, vec![item.clone()], &key) else {
            return Err(TestCaseError::fail("SignedCollection::sign failed on valid inputs"));
        };
        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("SignedCollection::verify failed on fresh signature"));
        };
        prop_assert_eq!(verified.name, name);
        prop_assert_eq!(verified.title, title);
        prop_assert_eq!(verified.revision, revision);
        prop_assert_eq!(verified.items, vec![item]);

        let mut tampered = signed;
        let replacement = if tampered.signature.starts_with('0') {
            "1"
        } else {
            "0"
        };
        tampered.signature.replace_range(0..1, replacement);
        prop_assert_eq!(tampered.verify(), Err(OperatorError::Signature));
    }

    /// `check_author_key` and `OperatorOverlay::check` accept canonical 32-byte
    /// lowercase hex keys with bounded portable tags and reject invalid keys or
    /// oversized tag lists.
    #[test]
    fn operator_overlay_and_author_key_validation(
        key_byte in 0_u8..=255,
        tag_count in 0_usize..=(MAX_OPERATOR_TAGS + 3),
    ) {
        let good_key = hex_of_byte(key_byte);
        prop_assert_eq!(check_author_key(&good_key), Ok(()));
        prop_assert_eq!(check_author_key(&good_key[..62]), Err(OperatorError::AuthorKey));

        let tags: Vec<String> = (0..tag_count).map(|i| format!("tag-{i}")).collect();
        let overlay = OperatorOverlay {
            programs: BTreeMap::from([(good_key, tags)]),
            authors: BTreeMap::new(),
        };
        if tag_count <= MAX_OPERATOR_TAGS {
            prop_assert_eq!(overlay.check(), Ok(()));
        } else {
            prop_assert!(matches!(overlay.check(), Err(OperatorError::Overlay(_))));
        }
    }
}
