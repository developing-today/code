//! Property-based tests for `id_store::migration_record` (audit run 2026-12-25T05:34:11Z).
//!
//! Covers BLAKE3 hex digest determinism, denied source reference redaction,
//! property sorting and offline result tracing, validation error cases, and
//! cross-host normalized semantic comparison invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
    "[a-z][a-z0-9_-]{1,12}"
}

fn unique_properties_strategy() -> impl Strategy<Value = Vec<PropertyRecord>> {
    proptest::collection::btree_map(non_empty_token(), (outcome_strategy(), non_empty_token()), 1..=8)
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

fn build_record(
    record_id: String,
    original: Vec<u8>,
    result: Vec<u8>,
    src_profile: String,
    dst_profile: String,
    converter_name: String,
    converter_version: String,
    properties: Vec<PropertyRecord>,
    source: SourceReference,
) -> Result<MigrationRecord, MigrationRecordError> {
    MigrationRecord::new(
        record_id,
        original,
        result,
        src_profile,
        dst_profile,
        converter_name,
        converter_version,
        BTreeMap::new(),
        1_700_000_000,
        properties,
        source,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_digest_hex_is_deterministic_lowercase_64_hex(
        a in proptest::collection::vec(any::<u8>(), 0..=256),
        b in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let da = digest_hex(&a);
        let da2 = digest_hex(&a);
        prop_assert_eq!(&da, &da2);
        prop_assert_eq!(da.len(), 64);
        prop_assert!(da.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));

        let db = digest_hex(&b);
        if a != b {
            prop_assert_ne!(da, db);
        }
    }

    #[test]
    fn prop_source_reference_reader_view_redacts_when_denied(
        source_id in non_empty_token(),
        authorized in any::<bool>(),
        title in proptest::option::of(non_empty_token()),
        private_fields in proptest::collection::btree_map(non_empty_token(), non_empty_token(), 0..=5),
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
    fn prop_migration_record_sorts_properties_validates_and_traces(
        original in proptest::collection::vec(any::<u8>(), 0..=128),
        result in proptest::collection::vec(any::<u8>(), 0..=128),
        mut props in unique_properties_strategy(),
        authorized in any::<bool>(),
    ) {
        props.reverse();
        let rec = build_record(
            "rec-1".to_owned(),
            original,
            result.clone(),
            "schema-v1".to_owned(),
            "schema-v2".to_owned(),
            "conv".to_owned(),
            "1.0.0".to_owned(),
            props,
            SourceReference {
                source_id: "src-1".to_owned(),
                authorized,
                title: Some("Title".to_owned()),
                private_fields: BTreeMap::new(),
            },
        )
        .expect("valid migration record");

        prop_assert!(rec.validate().is_ok());
        for pair in rec.properties.windows(2) {
            prop_assert!(pair[0].name < pair[1].name);
        }

        let good_digest = digest_hex(&result);
        prop_assert!(rec.traces_result(&good_digest));
        let mut wrong_bytes = result;
        wrong_bytes.push(0xFF);
        prop_assert!(!rec.traces_result(&digest_hex(&wrong_bytes)));
    }

    #[test]
    fn prop_migration_record_rejects_tampered_bytes_and_duplicates(
        original in proptest::collection::vec(any::<u8>(), 1..=64),
        result in proptest::collection::vec(any::<u8>(), 1..=64),
        prop_name in non_empty_token(),
        outcome in outcome_strategy(),
    ) {
        let dup_props = vec![
            PropertyRecord {
                name: prop_name.clone(),
                outcome,
                evidence: "ev1".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            },
            PropertyRecord {
                name: prop_name.clone(),
                outcome,
                evidence: "ev2".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            },
        ];
        let dup_res = build_record(
            "rec-dup".to_owned(),
            original.clone(),
            result.clone(),
            "s1".to_owned(),
            "s2".to_owned(),
            "conv".to_owned(),
            "1.0".to_owned(),
            dup_props,
            SourceReference {
                source_id: "src".to_owned(),
                authorized: true,
                title: None,
                private_fields: BTreeMap::new(),
            },
        );
        prop_assert_eq!(dup_res, Err(MigrationRecordError::DuplicateProperty(prop_name.clone())));

        let mut rec = build_record(
            "rec-ok".to_owned(),
            original,
            result,
            "s1".to_owned(),
            "s2".to_owned(),
            "conv".to_owned(),
            "1.0".to_owned(),
            vec![PropertyRecord {
                name: prop_name,
                outcome,
                evidence: "ev".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            }],
            SourceReference {
                source_id: "src".to_owned(),
                authorized: true,
                title: None,
                private_fields: BTreeMap::new(),
            },
        )
        .expect("valid record");

        rec.original_bytes[0] ^= 0x01;
        prop_assert_eq!(rec.validate(), Err(MigrationRecordError::DigestMismatch("original")));
    }

    #[test]
    fn prop_compare_normalized_symmetry_reflexivity_and_never_pixel_identity(
        props_a in unique_properties_strategy(),
        props_b in unique_properties_strategy(),
        same_profiles in any::<bool>(),
    ) {
        let src_a = SourceReference {
            source_id: "s-a".to_owned(),
            authorized: true,
            title: None,
            private_fields: BTreeMap::new(),
        };
        let src_b = SourceReference {
            source_id: "s-b".to_owned(),
            authorized: false,
            title: None,
            private_fields: BTreeMap::new(),
        };

        let rec_a = build_record(
            "host-a".to_owned(),
            b"orig-a".to_vec(),
            b"res-a".to_vec(),
            "v1".to_owned(),
            "v2".to_owned(),
            "conv-a".to_owned(),
            "1.0".to_owned(),
            props_a.clone(),
            src_a,
        )
        .expect("rec_a");

        // Reflexivity & host-independence: reversed property input and different host metadata
        // must still compare semantically equivalent without claiming pixel identity.
        let mut props_a_rev = props_a;
        props_a_rev.reverse();
        let rec_a_host2 = build_record(
            "host-a-2".to_owned(),
            b"orig-a-diff-bytes".to_vec(),
            b"res-a-diff-bytes".to_vec(),
            "v1".to_owned(),
            "v2".to_owned(),
            "conv-other".to_owned(),
            "2.0".to_owned(),
            props_a_rev,
            SourceReference {
                source_id: "s-a-2".to_owned(),
                authorized: false,
                title: None,
                private_fields: BTreeMap::new(),
            },
        )
        .expect("rec_a_host2");

        let self_cmp = rec_a.compare_normalized(&rec_a_host2);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(self_cmp.profiles_match);
        prop_assert!(!self_cmp.claims_pixel_identity);
        prop_assert!(self_cmp.differences.is_empty());

        let dst_b = if same_profiles { "v2" } else { "v3" }.to_owned();
        let rec_b = build_record(
            "host-b".to_owned(),
            b"orig-b".to_vec(),
            b"res-b".to_vec(),
            "v1".to_owned(),
            dst_b,
            "conv-b".to_owned(),
            "1.0".to_owned(),
            props_b,
            src_b,
        )
        .expect("rec_b");

        let ab = rec_a.compare_normalized(&rec_b);
        let ba = rec_b.compare_normalized(&rec_a);
        prop_assert!(!ab.claims_pixel_identity);
        prop_assert!(!ba.claims_pixel_identity);
        prop_assert_eq!(ab.equivalent, ba.equivalent);
        prop_assert_eq!(ab.profiles_match, same_profiles);
        prop_assert_eq!(ab.differences.len(), ba.differences.len());
        for pair in ab.differences.windows(2) {
            prop_assert!(pair[0].property < pair[1].property);
        }
    }
}
