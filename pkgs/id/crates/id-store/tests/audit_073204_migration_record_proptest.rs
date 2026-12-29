#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::migration_record` (run 073204).
//!
//! Covers `MigrationRecord::new` canonical sorting and digest computation,
//! `validate` invariant enforcement, `SourceReference::reader_view` grant-based
//! redaction, `compare_normalized` algebraic properties and byte-independence,
//! and `#[serde(deny_unknown_fields)]` rejection.
//!
//! Refs #22041, #22177, #22243, #22585, #20785.

use std::collections::BTreeMap;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = PropertyOutcome> {
    prop_oneof![
        Just(PropertyOutcome::Preserved),
        Just(PropertyOutcome::Lost),
        Just(PropertyOutcome::Unsupported),
        Just(PropertyOutcome::Unknown),
    ]
}

fn arb_unique_properties() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_map(
        "[a-z][a-z0-9_]{0,12}",
        (
            arb_outcome(),
            "[a-zA-Z0-9 ._-]{1,24}",
            prop::option::of("[0-9a-f]{8,16}"),
            prop::option::of("[0-9a-f]{8,16}"),
        ),
        1..6,
    )
    .prop_map(|map| {
        map.into_iter()
            .rev() // intentionally unsorted to test MigrationRecord::new sorting
            .map(|(name, (outcome, evidence, src_d, res_d))| PropertyRecord {
                name,
                outcome,
                evidence,
                source_value_digest: src_d,
                result_value_digest: res_d,
            })
            .collect()
    })
}

fn arb_source_ref() -> impl Strategy<Value = SourceReference> {
    (
        "[a-z][a-z0-9_-]{1,12}",
        any::<bool>(),
        prop::option::of("[a-zA-Z0-9 _-]{1,20}"),
        prop::collection::btree_map("[a-z]{1,8}", "[a-z0-9]{1,12}", 0..4),
    )
        .prop_map(
            |(source_id, authorized, title, private_fields)| SourceReference {
                source_id,
                authorized,
                title,
                private_fields,
            },
        )
}

fn make_record(
    original_bytes: Vec<u8>,
    result_bytes: Vec<u8>,
    props: Vec<PropertyRecord>,
    source: SourceReference,
) -> MigrationRecord {
    MigrationRecord::new(
        "rec-073204".to_owned(),
        original_bytes,
        result_bytes,
        "profile-v1".to_owned(),
        "profile-v2".to_owned(),
        "converter".to_owned(),
        "1.0.0".to_owned(),
        BTreeMap::new(),
        1_700_000_000,
        props,
        source,
    )
    .unwrap()
}

proptest! {
    #[test]
    fn prop_new_sorts_properties_computes_digests_and_roundtrips_json(
        original_bytes in prop::collection::vec(any::<u8>(), 0..64),
        result_bytes in prop::collection::vec(any::<u8>(), 0..64),
        props in arb_unique_properties(),
        source in arb_source_ref(),
    ) {
        let record = make_record(original_bytes.clone(), result_bytes.clone(), props, source);
        prop_assert_eq!(&record.original_digest, &digest_hex(&original_bytes));
        prop_assert_eq!(&record.result_digest, &digest_hex(&result_bytes));
        prop_assert_eq!(record.original_digest.len(), 64);
        prop_assert_eq!(record.result_digest.len(), 64);
        prop_assert!(record.traces_result(&record.result_digest));
        prop_assert!(!record.traces_result("0000"));

        // Properties are strictly sorted by name.
        for w in record.properties.windows(2) {
            prop_assert!(w[0].name < w[1].name);
        }

        // JSON round-trip preserves exact equality and validity.
        let encoded = serde_json::to_vec(&record).unwrap();
        let decoded: MigrationRecord = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &record);
        prop_assert!(decoded.validate().is_ok());
    }

    #[test]
    fn prop_validate_rejects_tampering_empty_fields_and_bad_properties(
        original_bytes in prop::collection::vec(any::<u8>(), 1..32),
        result_bytes in prop::collection::vec(any::<u8>(), 1..32),
        props in arb_unique_properties(),
        source in arb_source_ref(),
    ) {
        let base = make_record(original_bytes, result_bytes, props, source);

        let mut bad_orig = base.clone();
        bad_orig.original_bytes[0] ^= 0xFF;
        prop_assert_eq!(
            bad_orig.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );

        let mut bad_res = base.clone();
        bad_res.result_bytes[0] ^= 0xFF;
        prop_assert_eq!(
            bad_res.validate(),
            Err(MigrationRecordError::DigestMismatch("result"))
        );

        let mut empty_id = base.clone();
        empty_id.record_id.clear();
        prop_assert_eq!(
            empty_id.validate(),
            Err(MigrationRecordError::EmptyField("record_id"))
        );

        let mut empty_src = base.clone();
        empty_src.source.source_id.clear();
        prop_assert_eq!(
            empty_src.validate(),
            Err(MigrationRecordError::EmptyField("source_id"))
        );

        let mut no_props = base.clone();
        no_props.properties.clear();
        prop_assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

        let mut dup_props = base.clone();
        let first_prop = dup_props.properties[0].clone();
        let dup_name = first_prop.name.clone();
        dup_props.properties.push(first_prop);
        prop_assert_eq!(
            dup_props.validate(),
            Err(MigrationRecordError::DuplicateProperty(dup_name))
        );

        let mut empty_evidence = base;
        empty_evidence.properties[0].evidence.clear();
        let bad_name = empty_evidence.properties[0].name.clone();
        prop_assert_eq!(
            empty_evidence.validate(),
            Err(MigrationRecordError::BadProperty(bad_name))
        );
    }

    #[test]
    fn prop_reader_view_enforces_grant_boundary(
        source in arb_source_ref(),
    ) {
        let view = source.reader_view();
        prop_assert_eq!(&view.source_id, &source.source_id);
        if source.authorized {
            prop_assert_eq!(&view.title, &source.title);
            prop_assert_eq!(&view.private_fields, &source.private_fields);
        } else {
            prop_assert_eq!(view.title, None);
            prop_assert!(view.private_fields.is_empty());
        }
    }

    #[test]
    fn prop_compare_normalized_algebraic_and_byte_independent(
        orig_a in prop::collection::vec(any::<u8>(), 0..32),
        res_a in prop::collection::vec(any::<u8>(), 0..32),
        orig_b in prop::collection::vec(any::<u8>(), 0..32),
        res_b in prop::collection::vec(any::<u8>(), 0..32),
        props_a in arb_unique_properties(),
        props_b in arb_unique_properties(),
        source in arb_source_ref(),
    ) {
        let rec_a = make_record(orig_a, res_a, props_a.clone(), source.clone());

        // Reflexivity and byte/metadata independence.
        let rec_same_sem = MigrationRecord::new(
            "rec-other-host".to_owned(),
            orig_b.clone(),
            res_b.clone(),
            "profile-v1".to_owned(),
            "profile-v2".to_owned(),
            "different-converter".to_owned(),
            "9.9.9".to_owned(),
            BTreeMap::from([("host".to_owned(), "b".to_owned())]),
            9_999_999,
            props_a,
            source.clone(),
        )
        .unwrap();

        let same_cmp = rec_a.compare_normalized(&rec_same_sem);
        prop_assert!(same_cmp.equivalent);
        prop_assert!(same_cmp.profiles_match);
        prop_assert!(!same_cmp.claims_pixel_identity);
        prop_assert!(same_cmp.differences.is_empty());

        // Symmetry between arbitrary records.
        let rec_b = make_record(orig_b, res_b, props_b, source);
        let ab = rec_a.compare_normalized(&rec_b);
        let ba = rec_b.compare_normalized(&rec_a);
        prop_assert_eq!(ab.equivalent, ba.equivalent);
        prop_assert_eq!(ab.profiles_match, ba.profiles_match);
        prop_assert!(!ab.claims_pixel_identity);
        prop_assert!(!ba.claims_pixel_identity);
        prop_assert_eq!(ab.differences.len(), ba.differences.len());
        for (d_ab, d_ba) in ab.differences.iter().zip(ba.differences.iter()) {
            prop_assert_eq!(&d_ab.property, &d_ba.property);
            prop_assert_eq!(d_ab.left, d_ba.right);
            prop_assert_eq!(d_ab.right, d_ba.left);
        }
        for w in ab.differences.windows(2) {
            prop_assert!(w[0].property < w[1].property);
        }
    }

    #[test]
    fn prop_serde_rejects_unknown_fields(
        extra_key in "[a-z][a-z0-9_]{1,10}",
    ) {
        prop_assume!(
            extra_key != "name"
                && extra_key != "outcome"
                && extra_key != "evidence"
                && extra_key != "source_value_digest"
                && extra_key != "result_value_digest"
        );
        let raw = format!(
            r#"{{"name":"p","outcome":"preserved","evidence":"ok","{extra_key}":1}}"#
        );
        prop_assert!(serde_json::from_str::<PropertyRecord>(&raw).is_err());
    }
}
