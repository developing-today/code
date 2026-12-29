#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::migration_record`] (audit run `003704`, Refs #4405, #20785).

use std::collections::{BTreeMap, BTreeSet};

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
    "[a-z0-9_-]{1,16}"
}

fn unique_properties_strategy() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::vec(
        (non_empty_token(), outcome_strategy(), non_empty_token()),
        1..10,
    )
    .prop_map(|raw| {
        let mut seen = BTreeSet::new();
        let mut props = Vec::new();
        for (name, outcome, evidence) in raw {
            if seen.insert(name.clone()) {
                props.push(PropertyRecord {
                    name,
                    outcome,
                    evidence,
                    source_value_digest: None,
                    result_value_digest: None,
                });
            }
        }
        props
    })
}

fn valid_record_strategy() -> impl Strategy<Value = MigrationRecord> {
    (
        non_empty_token(),
        prop::collection::vec(any::<u8>(), 0..64),
        prop::collection::vec(any::<u8>(), 0..64),
        non_empty_token(),
        non_empty_token(),
        non_empty_token(),
        non_empty_token(),
        prop::collection::btree_map(non_empty_token(), non_empty_token(), 0..5),
        any::<i64>(),
        unique_properties_strategy(),
        non_empty_token(),
        any::<bool>(),
    )
        .prop_map(
            |(
                record_id,
                orig,
                res,
                src_prof,
                dst_prof,
                conv_name,
                conv_ver,
                params,
                ts,
                props,
                source_id,
                authorized,
            )| {
                MigrationRecord::new(
                    record_id,
                    orig,
                    res,
                    src_prof,
                    dst_prof,
                    conv_name,
                    conv_ver,
                    params,
                    ts,
                    props,
                    SourceReference {
                        source_id,
                        authorized,
                        title: Some("private-title".to_string()),
                        private_fields: BTreeMap::from([(
                            "secret".to_string(),
                            "value".to_string(),
                        )]),
                    },
                )
                .unwrap()
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_new_sorts_properties_computes_digests_and_json_roundtrips(
        record in valid_record_strategy(),
        other_digest in "[0-9a-f]{1,12}",
    ) {
        prop_assert_eq!(record.validate(), Ok(()));
        let original_digest = digest_hex(&record.original_bytes);
        prop_assert_eq!(record.original_digest.as_str(), original_digest.as_str());
        let result_digest = digest_hex(&record.result_bytes);
        prop_assert_eq!(record.result_digest.as_str(), result_digest.as_str());
        prop_assert!(record.traces_result(&record.result_digest));
        if other_digest != record.result_digest {
            prop_assert!(!record.traces_result(&other_digest));
        }

        // Properties are strictly sorted by name.
        for pair in record.properties.windows(2) {
            prop_assert!(pair[0].name < pair[1].name);
        }

        let json = serde_json::to_string(&record).unwrap();
        let parsed: MigrationRecord = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(parsed, record);
    }

    #[test]
    fn prop_validate_rejects_tampered_bytes_empty_fields_and_bad_properties(
        base in valid_record_strategy(),
    ) {
        // Tampered original bytes fail DigestMismatch("original").
        let mut tampered_orig = base.clone();
        tampered_orig.original_bytes.push(0x42);
        prop_assert_eq!(
            tampered_orig.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );

        // Tampered result bytes fail DigestMismatch("result").
        let mut tampered_res = base.clone();
        tampered_res.result_bytes.push(0x42);
        prop_assert_eq!(
            tampered_res.validate(),
            Err(MigrationRecordError::DigestMismatch("result"))
        );

        // Empty record_id fails EmptyField("record_id").
        let mut empty_id = base.clone();
        empty_id.record_id.clear();
        prop_assert_eq!(
            empty_id.validate(),
            Err(MigrationRecordError::EmptyField("record_id"))
        );

        // Empty source_id fails EmptyField("source_id").
        let mut empty_src = base.clone();
        empty_src.source.source_id.clear();
        prop_assert_eq!(
            empty_src.validate(),
            Err(MigrationRecordError::EmptyField("source_id"))
        );

        // Empty properties fails NoProperties.
        let mut no_props = base.clone();
        no_props.properties.clear();
        prop_assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

        // Duplicate property name fails DuplicateProperty.
        let mut dup_props = base.clone();
        let dup_name = dup_props.properties[0].name.clone();
        dup_props.properties.push(dup_props.properties[0].clone());
        prop_assert_eq!(
            dup_props.validate(),
            Err(MigrationRecordError::DuplicateProperty(dup_name))
        );

        // Empty property evidence fails BadProperty.
        let mut bad_prop = base;
        let bad_name = bad_prop.properties[0].name.clone();
        bad_prop.properties[0].evidence.clear();
        prop_assert_eq!(
            bad_prop.validate(),
            Err(MigrationRecordError::BadProperty(bad_name))
        );
    }

    #[test]
    fn prop_compare_normalized_symmetry_invariance_and_no_pixel_claim(
        left in valid_record_strategy(),
        right in valid_record_strategy(),
        alt_orig in prop::collection::vec(any::<u8>(), 0..32),
        alt_res in prop::collection::vec(any::<u8>(), 0..32),
        alt_ts in any::<i64>(),
    ) {
        let cmp_lr = left.compare_normalized(&right);
        let cmp_rl = right.compare_normalized(&left);

        // Never claims pixel identity.
        prop_assert!(!cmp_lr.claims_pixel_identity);
        prop_assert!(!cmp_rl.claims_pixel_identity);

        // Symmetry of equivalence, profile match, and differences.
        prop_assert_eq!(cmp_lr.equivalent, cmp_rl.equivalent);
        prop_assert_eq!(cmp_lr.profiles_match, cmp_rl.profiles_match);
        prop_assert_eq!(cmp_lr.differences.len(), cmp_rl.differences.len());

        for pair in cmp_lr.differences.windows(2) {
            prop_assert!(pair[0].property < pair[1].property);
        }
        for (d_lr, d_rl) in cmp_lr.differences.iter().zip(cmp_rl.differences.iter()) {
            prop_assert_eq!(&d_lr.property, &d_rl.property);
            prop_assert_eq!(d_lr.left, d_rl.right);
            prop_assert_eq!(d_lr.right, d_rl.left);
        }

        // Different bytes, timestamps, and reversed property order remain semantically equivalent.
        let mut rev_props = left.properties.clone();
        rev_props.reverse();
        let host_b = MigrationRecord::new(
            format!("{}-host-b", left.record_id),
            alt_orig,
            alt_res,
            left.source_profile.clone(),
            left.destination_profile.clone(),
            "other-converter".to_string(),
            "9.9.9".to_string(),
            BTreeMap::new(),
            alt_ts,
            rev_props,
            left.source.clone(),
        )
        .unwrap();

        let self_cmp = left.compare_normalized(&host_b);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(self_cmp.profiles_match);
        prop_assert!(self_cmp.differences.is_empty());
        prop_assert!(!self_cmp.claims_pixel_identity);
    }

    #[test]
    fn prop_reader_view_enforces_authorization_redaction(
        source_id in non_empty_token(),
        title in prop::option::of(non_empty_token()),
        private_fields in prop::collection::btree_map(non_empty_token(), non_empty_token(), 0..6),
        authorized in any::<bool>(),
    ) {
        let source = SourceReference {
            source_id: source_id.clone(),
            authorized,
            title: title.clone(),
            private_fields: private_fields.clone(),
        };
        let view = source.reader_view();
        prop_assert_eq!(view.source_id, source_id);
        if authorized {
            prop_assert_eq!(view.title, title);
            prop_assert_eq!(view.private_fields, private_fields);
        } else {
            prop_assert!(view.title.is_none());
            prop_assert!(view.private_fields.is_empty());
        }
    }
}
