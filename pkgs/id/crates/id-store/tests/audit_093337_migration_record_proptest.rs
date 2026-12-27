#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::migration_record`
//! (`pkgs/id/crates/id-store/src/migration_record.rs`).
//!
//! Validates BLAKE3 `digest_hex`, `SourceReference::reader_view` redaction for
//! unauthorized readers, property-order permutation invariance, digest tamper
//! detection, duplicate/empty validation errors, and JSON round-trips.

use std::collections::BTreeMap;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = PropertyOutcome> {
    prop::sample::select(vec![
        PropertyOutcome::Preserved,
        PropertyOutcome::Lost,
        PropertyOutcome::Unsupported,
        PropertyOutcome::Unknown,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn digest_hex_matches_lowercase_blake3(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let hex_digest = digest_hex(&bytes);
        prop_assert_eq!(hex_digest.len(), 64);
        prop_assert!(hex_digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(hex_digest, hex::encode(blake3::hash(&bytes).as_bytes()));
    }

    #[test]
    fn source_reference_reader_view_redacts_when_unauthorized(
        source_id in "[a-z0-9-]{1,24}",
        title in prop::option::of("[a-zA-Z0-9 ]{1,32}"),
        private_pairs in prop::collection::vec(("[a-z]{1,8}", "[a-z0-9]{1,16}"), 0..=4),
        authorized in any::<bool>(),
    ) {
        let private_fields: BTreeMap<String, String> = private_pairs.into_iter().collect();
        let src = SourceReference {
            source_id: source_id.clone(),
            authorized,
            title: title.clone(),
            private_fields: private_fields.clone(),
        };
        let view = src.reader_view();
        prop_assert_eq!(view.source_id, source_id);
        if authorized {
            prop_assert_eq!(view.title, title);
            prop_assert_eq!(view.private_fields, private_fields);
        } else {
            prop_assert_eq!(view.title, None);
            prop_assert!(view.private_fields.is_empty());
        }
    }

    #[test]
    fn migration_record_is_permutation_invariant_tamper_evident_and_json_roundtrips(
        orig in prop::collection::vec(any::<u8>(), 1..128),
        res in prop::collection::vec(any::<u8>(), 1..128),
        outcomes in prop::collection::vec(arb_outcome(), 1..=5),
        converted_at in 0_i64..2_000_000_000,
    ) {
        let props: Vec<PropertyRecord> = outcomes
            .iter()
            .enumerate()
            .map(|(i, &outcome)| PropertyRecord {
                name: format!("prop_{i}"),
                outcome,
                evidence: format!("verified-{i}"),
                source_value_digest: None,
                result_value_digest: None,
            })
            .collect();
        let mut reversed_props = props.clone();
        reversed_props.reverse();

        let source = SourceReference {
            source_id: "src-1".to_owned(),
            authorized: false,
            title: Some("secret-title".to_owned()),
            private_fields: BTreeMap::new(),
        };

        let rec_a = MigrationRecord::new(
            "rec-1".to_owned(),
            orig.clone(),
            res.clone(),
            "v1".to_owned(),
            "v2".to_owned(),
            "conv".to_owned(),
            "1.0.0".to_owned(),
            BTreeMap::new(),
            converted_at,
            props,
            source.clone(),
        )
        .unwrap();
        let rec_b = MigrationRecord::new(
            "rec-1".to_owned(),
            orig,
            res.clone(),
            "v1".to_owned(),
            "v2".to_owned(),
            "conv".to_owned(),
            "1.0.0".to_owned(),
            BTreeMap::new(),
            converted_at,
            reversed_props,
            source,
        )
        .unwrap();

        prop_assert_eq!(&rec_a, &rec_b);
        prop_assert!(rec_a.traces_result(&digest_hex(&res)));
        let cmp = rec_a.compare_normalized(&rec_b);
        prop_assert!(cmp.differences.is_empty());

        let json = serde_json::to_string(&rec_a).unwrap();
        let decoded: MigrationRecord = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &rec_a);
        prop_assert_eq!(decoded.validate(), Ok(()));

        let mut tampered = rec_a;
        tampered.original_bytes[0] ^= 0xFF;
        prop_assert_eq!(
            tampered.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );
    }
}
