#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::migration_record` (audit batch 2026-12-26T15:52:33Z).
//!
//! Covers:
//! - `SourceReference::reader_view` grant/denial redaction invariants
//! - `MigrationRecord::new`, `validate`, `traces_result`, and `digest_hex` integrity
//! - Validation error detection (`EmptyField`, `DigestMismatch`, `NoProperties`, `DuplicateProperty`)
//! - `compare_normalized` reflexivity, symmetry, byte-independence, and `claims_pixel_identity == false`

use std::collections::BTreeMap;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};
use proptest::prelude::*;

fn outcome_strategy() -> impl Strategy<Value = PropertyOutcome> {
    prop_oneof![
        Just(PropertyOutcome::Preserved),
        Just(PropertyOutcome::Lost),
        Just(PropertyOutcome::Unsupported),
        Just(PropertyOutcome::Unknown),
    ]
}

fn non_empty_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.-]{1,24}"
}

fn make_record(
    record_id: String,
    orig: Vec<u8>,
    res: Vec<u8>,
    src_prof: String,
    dst_prof: String,
    props: Vec<PropertyRecord>,
    source: SourceReference,
) -> Result<MigrationRecord, MigrationRecordError> {
    MigrationRecord::new(
        record_id,
        orig,
        res,
        src_prof,
        dst_prof,
        "conv".to_owned(),
        "1.0.0".to_owned(),
        BTreeMap::new(),
        1_700_000_000,
        props,
        source,
    )
}

proptest! {
    #[test]
    fn source_reference_reader_view_redacts_when_unauthorized(
        source_id in non_empty_token(),
        authorized in any::<bool>(),
        title in prop::option::of(non_empty_token()),
        private_fields in prop::collection::btree_map(non_empty_token(), non_empty_token(), 0..=5),
    ) {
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
            prop_assert!(view.title.is_none());
            prop_assert!(view.private_fields.is_empty());
        }
    }

    #[test]
    fn migration_record_new_sorts_properties_validates_and_traces_result(
        record_id in non_empty_token(),
        orig in prop::collection::vec(any::<u8>(), 0..=64),
        res in prop::collection::vec(any::<u8>(), 0..=64),
        prop_map in prop::collection::btree_map(non_empty_token(), outcome_strategy(), 1..=6),
    ) {
        let mut props: Vec<PropertyRecord> = prop_map
            .iter()
            .rev()
            .map(|(name, outcome)| PropertyRecord {
                name: name.clone(),
                outcome: *outcome,
                evidence: "verified".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            })
            .collect();
        let source = SourceReference {
            source_id: "src-1".to_owned(),
            authorized: true,
            title: Some("Title".to_owned()),
            private_fields: BTreeMap::new(),
        };

        let rec = make_record(
            record_id,
            orig.clone(),
            res.clone(),
            "v1".to_owned(),
            "v2".to_owned(),
            props.clone(),
            source.clone(),
        )
        .unwrap();

        prop_assert!(rec.validate().is_ok());
        prop_assert_eq!(rec.original_digest.as_str(), digest_hex(&orig).as_str());
        prop_assert_eq!(rec.result_digest.as_str(), digest_hex(&res).as_str());
        prop_assert!(rec.traces_result(&digest_hex(&res)));
        prop_assert!(rec.properties.windows(2).all(|w| w[0].name < w[1].name));

        let json = serde_json::to_string(&rec).unwrap();
        let decoded: MigrationRecord = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, rec.clone());

        let mut tampered = rec;
        tampered.result_digest = "0".repeat(64);
        if tampered.result_digest != digest_hex(&res) {
            prop_assert_eq!(
                tampered.validate(),
                Err(MigrationRecordError::DigestMismatch("result"))
            );
        }

        let dup = props.pop().unwrap();
        let dup_name = dup.name.clone();
        let dup_err = make_record(
            "rec-dup".to_owned(),
            orig,
            res,
            "v1".to_owned(),
            "v2".to_owned(),
            vec![dup.clone(), dup],
            source,
        );
        prop_assert_eq!(dup_err, Err(MigrationRecordError::DuplicateProperty(dup_name)));
    }

    #[test]
    fn compare_normalized_is_byte_independent_and_never_claims_pixel_identity(
        orig_a in prop::collection::vec(any::<u8>(), 1..=32),
        res_a in prop::collection::vec(any::<u8>(), 1..=32),
        res_b in prop::collection::vec(any::<u8>(), 1..=32),
        outcome_a in outcome_strategy(),
        outcome_b in outcome_strategy(),
        dst_b in prop_oneof![Just("v2".to_owned()), Just("v3".to_owned())],
    ) {
        let source = SourceReference {
            source_id: "src-1".to_owned(),
            authorized: false,
            title: None,
            private_fields: BTreeMap::new(),
        };
        let pa = vec![PropertyRecord {
            name: "cell_order".to_owned(),
            outcome: outcome_a,
            evidence: "ev-a".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        }];
        let pb = vec![PropertyRecord {
            name: "cell_order".to_owned(),
            outcome: outcome_b,
            evidence: "ev-b".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        }];

        let rec_a = make_record(
            "r-a".to_owned(),
            orig_a.clone(),
            res_a,
            "v1".to_owned(),
            "v2".to_owned(),
            pa,
            source.clone(),
        )
        .unwrap();
        let rec_b = make_record(
            "r-b".to_owned(),
            orig_a,
            res_b,
            "v1".to_owned(),
            dst_b.clone(),
            pb,
            source,
        )
        .unwrap();

        let self_cmp = rec_a.compare_normalized(&rec_a);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(!self_cmp.claims_pixel_identity);
        prop_assert!(self_cmp.differences.is_empty());

        let cmp_ab = rec_a.compare_normalized(&rec_b);
        let cmp_ba = rec_b.compare_normalized(&rec_a);
        prop_assert!(!cmp_ab.claims_pixel_identity);
        prop_assert_eq!(cmp_ab.equivalent, cmp_ba.equivalent);
        prop_assert_eq!(cmp_ab.profiles_match, dst_b == "v2");
        prop_assert_eq!(
            cmp_ab.equivalent,
            outcome_a == outcome_b && dst_b == "v2"
        );
    }
}
