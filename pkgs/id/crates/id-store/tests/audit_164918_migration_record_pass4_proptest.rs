//! Property-based tests for `id_store::migration_record` (Pass 4 audit, run 164918).
//!
//! Refs #22585.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn arb_non_empty_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_properties() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_map(
        arb_non_empty_ident(),
        (arb_outcome(), arb_non_empty_ident()),
        1..8,
    )
    .prop_map(|map| {
        map.into_iter()
            .map(|(name, (outcome, evidence))| PropertyRecord {
                name,
                outcome,
                evidence,
                source_value_digest: None,
                result_value_digest: None,
            })
            .collect()
    })
}

fn arb_source_ref() -> impl Strategy<Value = SourceReference> {
    (
        arb_non_empty_ident(),
        any::<bool>(),
        proptest::option::of(arb_non_empty_ident()),
        prop::collection::btree_map(arb_non_empty_ident(), arb_non_empty_ident(), 0..4),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_source_reference_reader_view_privacy(source in arb_source_ref()) {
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
    fn prop_migration_record_construction_sort_and_trace(
        record_id in arb_non_empty_ident(),
        original_bytes in prop::collection::vec(any::<u8>(), 0..128),
        result_bytes in prop::collection::vec(any::<u8>(), 0..128),
        source_profile in arb_non_empty_ident(),
        destination_profile in arb_non_empty_ident(),
        converter_name in arb_non_empty_ident(),
        converter_version in arb_non_empty_ident(),
        converted_at_unix in any::<i64>(),
        mut props in arb_properties(),
        source in arb_source_ref(),
    ) {
        // Reverse input order to verify constructor sorts deterministically by name
        props.reverse();
        let rec = MigrationRecord::new(
            record_id,
            original_bytes.clone(),
            result_bytes.clone(),
            source_profile,
            destination_profile,
            converter_name,
            converter_version,
            BTreeMap::new(),
            converted_at_unix,
            props,
            source,
        )
        .unwrap();

        prop_assert!(rec.validate().is_ok());
        prop_assert_eq!(&rec.original_digest, &digest_hex(&original_bytes));
        prop_assert_eq!(&rec.result_digest, &digest_hex(&result_bytes));
        prop_assert!(rec.traces_result(&rec.result_digest));
        prop_assert!(!rec.traces_result("0000000000000000"));
        prop_assert!(
            rec.properties
                .windows(2)
                .all(|w| w[0].name < w[1].name)
        );
    }

    #[test]
    fn prop_migration_record_compare_normalized_symmetry_and_reflexivity(
        orig_a in prop::collection::vec(any::<u8>(), 0..64),
        res_a in prop::collection::vec(any::<u8>(), 0..64),
        orig_b in prop::collection::vec(any::<u8>(), 0..64),
        res_b in prop::collection::vec(any::<u8>(), 0..64),
        src_a in arb_non_empty_ident(),
        dst_a in arb_non_empty_ident(),
        src_b in arb_non_empty_ident(),
        dst_b in arb_non_empty_ident(),
        props_a in arb_properties(),
        props_b in arb_properties(),
        source in arb_source_ref(),
    ) {
        let rec_a = MigrationRecord::new(
            "rec-a".to_owned(),
            orig_a,
            res_a,
            src_a.clone(),
            dst_a.clone(),
            "conv".to_owned(),
            "1.0".to_owned(),
            BTreeMap::new(),
            100,
            props_a.clone(),
            source.clone(),
        )
        .unwrap();

        let rec_a_alt_bytes = MigrationRecord::new(
            "rec-a-host2".to_owned(),
            orig_b.clone(),
            res_b.clone(),
            src_a,
            dst_a,
            "conv-other".to_owned(),
            "2.0".to_owned(),
            BTreeMap::new(),
            200,
            props_a,
            source.clone(),
        )
        .unwrap();

        // Reflexivity & independence of raw bytes / converter metadata
        let self_cmp = rec_a.compare_normalized(&rec_a_alt_bytes);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(self_cmp.profiles_match);
        prop_assert!(!self_cmp.claims_pixel_identity);
        prop_assert!(self_cmp.differences.is_empty());

        let rec_b = MigrationRecord::new(
            "rec-b".to_owned(),
            orig_b,
            res_b,
            src_b,
            dst_b,
            "conv".to_owned(),
            "1.0".to_owned(),
            BTreeMap::new(),
            300,
            props_b,
            source,
        )
        .unwrap();

        let ab = rec_a.compare_normalized(&rec_b);
        let ba = rec_b.compare_normalized(&rec_a);
        prop_assert_eq!(ab.equivalent, ba.equivalent);
        prop_assert_eq!(ab.profiles_match, ba.profiles_match);
        prop_assert!(!ab.claims_pixel_identity);
        prop_assert!(!ba.claims_pixel_identity);
        prop_assert_eq!(ab.differences.len(), ba.differences.len());
        for (d1, d2) in ab.differences.iter().zip(ba.differences.iter()) {
            prop_assert_eq!(&d1.property, &d2.property);
            prop_assert_eq!(d1.left, d2.right);
            prop_assert_eq!(d1.right, d2.left);
        }
    }

    #[test]
    fn prop_migration_record_validate_rejects_mutations(
        orig in prop::collection::vec(any::<u8>(), 1..64),
        res in prop::collection::vec(any::<u8>(), 1..64),
        props in arb_properties(),
        source in arb_source_ref(),
    ) {
        let base = MigrationRecord::new(
            "rec-1".to_owned(),
            orig,
            res,
            "src-v1".to_owned(),
            "dst-v2".to_owned(),
            "conv".to_owned(),
            "1.0".to_owned(),
            BTreeMap::new(),
            42,
            props,
            source,
        )
        .unwrap();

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

        let mut no_props = base.clone();
        no_props.properties.clear();
        prop_assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

        let mut dup_prop = base.clone();
        let first = dup_prop.properties[0].clone();
        dup_prop.properties.push(first.clone());
        prop_assert_eq!(
            dup_prop.validate(),
            Err(MigrationRecordError::DuplicateProperty(first.name))
        );

        let mut bad_ev = base;
        let bad_name = bad_ev.properties[0].name.clone();
        bad_ev.properties[0].evidence.clear();
        prop_assert_eq!(
            bad_ev.validate(),
            Err(MigrationRecordError::BadProperty(bad_name))
        );
    }

    #[test]
    fn prop_migration_record_serde_roundtrip_and_deny_unknown_fields(
        orig in prop::collection::vec(any::<u8>(), 0..64),
        res in prop::collection::vec(any::<u8>(), 0..64),
        props in arb_properties(),
        source in arb_source_ref(),
    ) {
        let rec = MigrationRecord::new(
            "rec-serde".to_owned(),
            orig,
            res,
            "src-v1".to_owned(),
            "dst-v2".to_owned(),
            "conv".to_owned(),
            "1.0".to_owned(),
            BTreeMap::new(),
            12345,
            props,
            source,
        )
        .unwrap();

        let encoded = serde_json::to_string(&rec).unwrap();
        let decoded: MigrationRecord = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(&decoded, &rec);

        let mut val: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("unknown_extra".to_owned(), serde_json::Value::Bool(true));
        let mutated = serde_json::to_string(&val).unwrap();
        prop_assert!(serde_json::from_str::<MigrationRecord>(&mutated).is_err());
    }
}
