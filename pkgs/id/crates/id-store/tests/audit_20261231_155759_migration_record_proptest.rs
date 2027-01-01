#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::migration_record` (Pass 5 Batch 14, 2026-12-31T15:57:59Z).
//!
//! Covers:
//! - `MigrationRecord::new` digest computation, deterministic property sorting, `validate()`, and JSON round-trip.
//! - `SourceReference::reader_view` strict redaction of title and private fields when denied.
//! - `MigrationRecord::compare_normalized` reflexivity, symmetry, sorted differences, and `claims_pixel_identity == false`.
//! - `MigrationRecord::validate` rejection of empty fields, tampered digests, empty/duplicate/malformed properties.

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

fn arb_nonempty_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn arb_properties() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_map(
        arb_nonempty_token(),
        (arb_outcome(), arb_nonempty_token()),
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
        arb_nonempty_token(),
        any::<bool>(),
        prop::option::of(arb_nonempty_token()),
        prop::collection::btree_map(arb_nonempty_token(), arb_nonempty_token(), 0..4),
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
    #[test]
    fn migration_record_new_sorts_properties_and_roundtrips_json(
        record_id in arb_nonempty_token(),
        orig_bytes in prop::collection::vec(any::<u8>(), 0..64),
        res_bytes in prop::collection::vec(any::<u8>(), 0..64),
        src_profile in arb_nonempty_token(),
        dst_profile in arb_nonempty_token(),
        conv_name in arb_nonempty_token(),
        conv_ver in arb_nonempty_token(),
        params in prop::collection::btree_map(arb_nonempty_token(), arb_nonempty_token(), 0..4),
        ts in any::<i64>(),
        mut props in arb_properties(),
        source in arb_source_ref(),
    ) {
        // Reverse properties before passing to new() to verify deterministic sorting.
        props.reverse();
        let record = MigrationRecord::new(
            record_id,
            orig_bytes.clone(),
            res_bytes.clone(),
            src_profile,
            dst_profile,
            conv_name,
            conv_ver,
            params,
            ts,
            props,
            source,
        )
        .map_err(|err| TestCaseError::fail(format!("valid MigrationRecord::new failed: {err}")))?;

        let expected_original_digest = digest_hex(&orig_bytes);
        let expected_result_digest = digest_hex(&res_bytes);
        prop_assert_eq!(record.original_digest.as_str(), expected_original_digest.as_str());
        prop_assert_eq!(record.result_digest.as_str(), expected_result_digest.as_str());
        prop_assert!(record.traces_result(&record.result_digest));
        prop_assert!(!record.traces_result("0000"));
        prop_assert!(record.properties.windows(2).all(|w| w[0].name < w[1].name));
        prop_assert!(record.validate().is_ok());

        let json = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: MigrationRecord = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn source_reference_reader_view_redacts_when_denied(
        source in arb_source_ref(),
    ) {
        let view = source.reader_view();
        prop_assert_eq!(view.source_id, source.source_id);
        if source.authorized {
            prop_assert_eq!(view.title, source.title);
            prop_assert_eq!(view.private_fields, source.private_fields);
        } else {
            prop_assert_eq!(view.title, None);
            prop_assert!(view.private_fields.is_empty());
        }
    }

    #[test]
    fn compare_normalized_is_reflexive_symmetric_and_never_claims_pixel_identity(
        props_a in arb_properties(),
        props_b in arb_properties(),
        src_a in prop_oneof![Just("p1".to_owned()), Just("p2".to_owned())],
        dst_a in prop_oneof![Just("p3".to_owned()), Just("p4".to_owned())],
        src_b in prop_oneof![Just("p1".to_owned()), Just("p2".to_owned())],
        dst_b in prop_oneof![Just("p3".to_owned()), Just("p4".to_owned())],
        bytes_a in prop::collection::vec(any::<u8>(), 0..32),
        bytes_b in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let make_rec = |id: &str, bytes: Vec<u8>, sp: String, dp: String, props: Vec<PropertyRecord>| {
            MigrationRecord::new(
                id.to_owned(),
                bytes.clone(),
                bytes,
                sp,
                dp,
                "conv".to_owned(),
                "1.0".to_owned(),
                BTreeMap::new(),
                1_700_000_000,
                props,
                SourceReference {
                    source_id: "src-1".to_owned(),
                    authorized: false,
                    title: None,
                    private_fields: BTreeMap::new(),
                },
            )
        };

        let rec_a = make_rec("rec-a", bytes_a, src_a.clone(), dst_a.clone(), props_a.clone())
            .map_err(|err| TestCaseError::fail(format!("rec_a failed: {err}")))?;
        let rec_b = make_rec("rec-b", bytes_b, src_b, dst_b, props_b)
            .map_err(|err| TestCaseError::fail(format!("rec_b failed: {err}")))?;
        // Same semantics as rec_a, different bytes and host metadata
        let rec_a_other_host = make_rec("rec-a-host2", vec![42, 99], src_a, dst_a, props_a)
            .map_err(|err| TestCaseError::fail(format!("rec_a_other_host failed: {err}")))?;

        let self_cmp = rec_a.compare_normalized(&rec_a);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(self_cmp.profiles_match);
        prop_assert!(self_cmp.differences.is_empty());
        prop_assert!(!self_cmp.claims_pixel_identity);

        let host_cmp = rec_a.compare_normalized(&rec_a_other_host);
        prop_assert!(host_cmp.equivalent);
        prop_assert!(!host_cmp.claims_pixel_identity);

        let ab = rec_a.compare_normalized(&rec_b);
        let ba = rec_b.compare_normalized(&rec_a);
        prop_assert_eq!(ab.equivalent, ba.equivalent);
        prop_assert_eq!(ab.profiles_match, ba.profiles_match);
        prop_assert_eq!(ab.differences.len(), ba.differences.len());
        prop_assert!(!ab.claims_pixel_identity);
        prop_assert!(!ba.claims_pixel_identity);
        prop_assert!(ab.differences.windows(2).all(|w| w[0].property < w[1].property));
    }

    #[test]
    fn validate_rejects_empty_fields_tampered_digests_and_bad_properties(
        orig_bytes in prop::collection::vec(any::<u8>(), 1..32),
        res_bytes in prop::collection::vec(any::<u8>(), 1..32),
        props in arb_properties(),
    ) {
        let base = MigrationRecord::new(
            "rec-1".to_owned(),
            orig_bytes,
            res_bytes,
            "v1".to_owned(),
            "v2".to_owned(),
            "conv".to_owned(),
            "1.0".to_owned(),
            BTreeMap::new(),
            0,
            props,
            SourceReference {
                source_id: "src-1".to_owned(),
                authorized: true,
                title: Some("t".to_owned()),
                private_fields: BTreeMap::new(),
            },
        )
        .map_err(|err| TestCaseError::fail(format!("base failed: {err}")))?;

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

        let mut bad_orig = base.clone();
        bad_orig.original_digest = "tampered".to_owned();
        prop_assert_eq!(
            bad_orig.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );

        let mut bad_res = base.clone();
        bad_res.result_digest = "tampered".to_owned();
        prop_assert_eq!(
            bad_res.validate(),
            Err(MigrationRecordError::DigestMismatch("result"))
        );

        let mut no_props = base.clone();
        no_props.properties.clear();
        prop_assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

        let mut dup_props = base.clone();
        let first = dup_props.properties[0].clone();
        let dup_name = first.name.clone();
        dup_props.properties.push(first);
        prop_assert_eq!(
            dup_props.validate(),
            Err(MigrationRecordError::DuplicateProperty(dup_name))
        );

        let mut bad_ev = base;
        let bad_name = bad_ev.properties[0].name.clone();
        bad_ev.properties[0].evidence.clear();
        prop_assert_eq!(
            bad_ev.validate(),
            Err(MigrationRecordError::BadProperty(bad_name))
        );
    }
}
