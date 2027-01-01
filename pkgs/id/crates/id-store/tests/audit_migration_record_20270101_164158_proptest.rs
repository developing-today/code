//! Property-based tests for `id_store::migration_record` (audit batch 2027-01-01T16:41:58Z).
//!
//! Covers:
//! - `digest_hex` length, lowercase hex alphabet, determinism, and single-bit sensitivity
//! - `SourceReference::reader_view` authorization grant/denial and JSON redaction
//! - `MigrationRecord::new` property sorting and digest computation
//! - `MigrationRecord::validate` error variants (`EmptyField`, `DigestMismatch`, `NoProperties`, `DuplicateProperty`, `BadProperty`)
//! - `traces_result` exact lowercase matching
//! - `compare_normalized` reflexivity, symmetry, metadata independence, profile mismatch, sorted differences, and `claims_pixel_identity == false`
//! - `serde_json` round-trip and `#[serde(deny_unknown_fields)]` rejection across all public structs

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, NEXT_SLICE_NOTE, PropertyDifference, PropertyOutcome,
    PropertyRecord, ReaderSourceView, SemanticComparison, SourceReference, digest_hex,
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

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.-]{1,20}"
}

fn unique_properties_strategy() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_map(
        token_strategy(),
        (outcome_strategy(), token_strategy()),
        1..=6,
    )
    .prop_map(|entries| {
        entries
            .into_iter()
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

fn source_ref_strategy(authorized: bool) -> impl Strategy<Value = SourceReference> {
    (
        token_strategy(),
        prop::option::of(token_strategy()),
        prop::collection::btree_map(token_strategy(), token_strategy(), 0..=4),
    )
        .prop_map(move |(source_id, title, private_fields)| SourceReference {
            source_id,
            authorized,
            title,
            private_fields,
        })
}

fn build_valid_record(
    record_id: String,
    original_bytes: Vec<u8>,
    result_bytes: Vec<u8>,
    source_profile: String,
    destination_profile: String,
    properties: Vec<PropertyRecord>,
    source: SourceReference,
) -> Result<MigrationRecord, MigrationRecordError> {
    MigrationRecord::new(
        record_id,
        original_bytes,
        result_bytes,
        source_profile,
        destination_profile,
        String::from("conv"),
        String::from("1.0.0"),
        BTreeMap::new(),
        1_700_000_000,
        properties,
        source,
    )
}

fn insert_unknown_field(value: &mut serde_json::Value) -> bool {
    match value.as_object_mut() {
        Some(map) => {
            map.insert(
                String::from("unexpected_audit_field"),
                serde_json::Value::Bool(true),
            );
            true
        }
        None => false,
    }
}

proptest! {
    #[test]
    fn digest_hex_is_lowercase_64_hex_and_bit_sensitive(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
        flip_idx in any::<usize>(),
    ) {
        let d = digest_hex(&bytes);
        prop_assert_eq!(d.len(), 64);
        prop_assert!(d.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(&d, &digest_hex(&bytes));

        if !bytes.is_empty() {
            let mut mutated = bytes;
            let idx = flip_idx % mutated.len();
            if let Some(slot) = mutated.get_mut(idx) {
                *slot ^= 0x01;
            }
            prop_assert_ne!(d, digest_hex(&mutated));
        }
    }

    #[test]
    fn reader_view_redacts_when_denied_and_preserves_when_authorized(
        auth_src in source_ref_strategy(true),
        denied_src in source_ref_strategy(false),
    ) {
        let auth_view = auth_src.reader_view();
        prop_assert_eq!(&auth_view.source_id, &auth_src.source_id);
        prop_assert_eq!(&auth_view.title, &auth_src.title);
        prop_assert_eq!(&auth_view.private_fields, &auth_src.private_fields);

        let denied_view = denied_src.reader_view();
        prop_assert_eq!(&denied_view.source_id, &denied_src.source_id);
        prop_assert!(denied_view.title.is_none());
        prop_assert!(denied_view.private_fields.is_empty());

        let json = serde_json::to_string(&denied_view)
            .map_err(|e| TestCaseError::fail(format!("serialize ReaderSourceView: {e}")))?;
        prop_assert!(!json.contains("\"title\""));
        prop_assert!(!json.contains("\"private_fields\""));
    }

    #[test]
    fn new_sorts_properties_validates_and_traces_exact_digest(
        record_id in token_strategy(),
        orig in prop::collection::vec(any::<u8>(), 0..=128),
        res in prop::collection::vec(any::<u8>(), 0..=128),
        src_prof in token_strategy(),
        dst_prof in token_strategy(),
        mut props in unique_properties_strategy(),
        src in source_ref_strategy(true),
    ) {
        props.reverse();
        let rec = build_valid_record(
            record_id,
            orig.clone(),
            res.clone(),
            src_prof,
            dst_prof,
            props,
            src,
        )
        .map_err(|e| TestCaseError::fail(format!("unexpected invalid record: {e}")))?;

        prop_assert!(rec.validate().is_ok());
        prop_assert_eq!(&rec.original_digest, &digest_hex(&orig));
        prop_assert_eq!(&rec.result_digest, &digest_hex(&res));
        let properties_sorted = rec.properties.windows(2).all(|w| match (w.first(), w.get(1)) {
            (Some(a), Some(b)) => a.name < b.name,
            _ => true,
        });
        prop_assert!(properties_sorted);

        prop_assert!(rec.traces_result(&rec.result_digest));
        prop_assert!(!rec.traces_result(&rec.result_digest.to_ascii_uppercase()));
        let spaced_digest = format!(" {}", rec.result_digest);
        prop_assert!(!rec.traces_result(&spaced_digest));
        if orig != res {
            prop_assert!(!rec.traces_result(&rec.original_digest));
        }
    }

    #[test]
    fn validate_rejects_empty_fields_and_tampered_digests(
        record_id in token_strategy(),
        orig in prop::collection::vec(any::<u8>(), 1..=64),
        res in prop::collection::vec(any::<u8>(), 1..=64),
        src_prof in token_strategy(),
        dst_prof in token_strategy(),
        props in unique_properties_strategy(),
        src in source_ref_strategy(false),
        field_choice in 0usize..=5usize,
    ) {
        let base = build_valid_record(record_id, orig, res, src_prof, dst_prof, props, src)
            .map_err(|e| TestCaseError::fail(format!("unexpected invalid base record: {e}")))?;

        let mut empty_rec = base.clone();
        let expected_field = match field_choice {
            0 => {
                empty_rec.record_id.clear();
                "record_id"
            }
            1 => {
                empty_rec.source_profile.clear();
                "source_profile"
            }
            2 => {
                empty_rec.destination_profile.clear();
                "destination_profile"
            }
            3 => {
                empty_rec.converter_name.clear();
                "converter_name"
            }
            4 => {
                empty_rec.converter_version.clear();
                "converter_version"
            }
            _ => {
                empty_rec.source.source_id.clear();
                "source_id"
            }
        };
        prop_assert_eq!(
            empty_rec.validate(),
            Err(MigrationRecordError::EmptyField(expected_field))
        );

        let mut bad_orig = base.clone();
        bad_orig.original_bytes.push(0xAA);
        prop_assert_eq!(
            bad_orig.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );

        let mut bad_res = base;
        bad_res.result_bytes.push(0x55);
        prop_assert_eq!(
            bad_res.validate(),
            Err(MigrationRecordError::DigestMismatch("result"))
        );
    }

    #[test]
    fn validate_rejects_no_duplicate_and_malformed_properties(
        record_id in token_strategy(),
        src_prof in token_strategy(),
        dst_prof in token_strategy(),
        prop_name in token_strategy(),
        evidence in token_strategy(),
        outcome in outcome_strategy(),
        src in source_ref_strategy(true),
    ) {
        let no_props = build_valid_record(
            record_id.clone(),
            vec![1],
            vec![2],
            src_prof.clone(),
            dst_prof.clone(),
            Vec::new(),
            src.clone(),
        );
        prop_assert_eq!(no_props, Err(MigrationRecordError::NoProperties));

        let dup_prop = PropertyRecord {
            name: prop_name.clone(),
            outcome,
            evidence: evidence.clone(),
            source_value_digest: None,
            result_value_digest: None,
        };
        let dup_res = build_valid_record(
            record_id.clone(),
            vec![1],
            vec![2],
            src_prof.clone(),
            dst_prof.clone(),
            vec![dup_prop.clone(), dup_prop],
            src.clone(),
        );
        prop_assert_eq!(dup_res, Err(MigrationRecordError::DuplicateProperty(prop_name.clone())));

        let empty_ev = PropertyRecord {
            name: prop_name.clone(),
            outcome,
            evidence: String::new(),
            source_value_digest: None,
            result_value_digest: None,
        };
        let empty_ev_res = build_valid_record(
            record_id.clone(),
            vec![1],
            vec![2],
            src_prof.clone(),
            dst_prof.clone(),
            vec![empty_ev],
            src.clone(),
        );
        prop_assert_eq!(empty_ev_res, Err(MigrationRecordError::BadProperty(prop_name)));

        let empty_name = PropertyRecord {
            name: String::new(),
            outcome,
            evidence,
            source_value_digest: None,
            result_value_digest: None,
        };
        let empty_name_res = build_valid_record(
            record_id,
            vec![1],
            vec![2],
            src_prof,
            dst_prof,
            vec![empty_name],
            src,
        );
        prop_assert_eq!(empty_name_res, Err(MigrationRecordError::BadProperty(String::new())));
    }

    #[test]
    fn compare_normalized_is_reflexive_symmetric_and_never_claims_pixel_identity(
        left_props in unique_properties_strategy(),
        right_props in unique_properties_strategy(),
        left_src_prof in token_strategy(),
        left_dst_prof in token_strategy(),
        right_src_prof in token_strategy(),
        right_dst_prof in token_strategy(),
        left_bytes in prop::collection::vec(any::<u8>(), 0..=32),
        right_bytes in prop::collection::vec(any::<u8>(), 0..=32),
        src in source_ref_strategy(false),
    ) {
        let left = build_valid_record(
            String::from("left"),
            left_bytes.clone(),
            left_bytes,
            left_src_prof.clone(),
            left_dst_prof.clone(),
            left_props.clone(),
            src.clone(),
        )
        .map_err(|e| TestCaseError::fail(format!("left build failed: {e}")))?;

        let mut alt_params = BTreeMap::new();
        alt_params.insert(String::from("host"), String::from("b"));
        let mut alt_props = left_props;
        for prop in &mut alt_props {
            prop.evidence = String::from("different-host-evidence");
            prop.source_value_digest = Some(String::from("abc"));
        }
        let same_semantics = MigrationRecord::new(
            String::from("left-copy"),
            right_bytes.clone(),
            vec![9, 9, 9],
            left_src_prof,
            left_dst_prof,
            String::from("other-converter"),
            String::from("9.9.9"),
            alt_params,
            1_800_000_000,
            alt_props,
            src.clone(),
        )
        .map_err(|e| TestCaseError::fail(format!("same_semantics build failed: {e}")))?;

        let refl = left.compare_normalized(&left);
        prop_assert!(refl.equivalent);
        prop_assert!(refl.profiles_match);
        prop_assert!(refl.differences.is_empty());
        prop_assert!(!refl.claims_pixel_identity);

        let meta_cmp = left.compare_normalized(&same_semantics);
        prop_assert!(meta_cmp.equivalent);
        prop_assert!(meta_cmp.profiles_match);
        prop_assert!(meta_cmp.differences.is_empty());
        prop_assert!(!meta_cmp.claims_pixel_identity);

        let right = build_valid_record(
            String::from("right"),
            right_bytes.clone(),
            right_bytes,
            right_src_prof,
            right_dst_prof,
            right_props,
            src,
        )
        .map_err(|e| TestCaseError::fail(format!("right build failed: {e}")))?;

        let lr = left.compare_normalized(&right);
        let rl = right.compare_normalized(&left);
        prop_assert_eq!(lr.equivalent, rl.equivalent);
        prop_assert_eq!(lr.profiles_match, rl.profiles_match);
        prop_assert!(!lr.claims_pixel_identity);
        prop_assert!(!rl.claims_pixel_identity);
        prop_assert_eq!(lr.differences.len(), rl.differences.len());

        let differences_sorted = lr.differences.windows(2).all(|w| match (w.first(), w.get(1)) {
            (Some(a), Some(b)) => a.property < b.property,
            _ => true,
        });
        prop_assert!(differences_sorted);
        for (dl, dr) in lr.differences.iter().zip(rl.differences.iter()) {
            prop_assert_eq!(&dl.property, &dr.property);
            prop_assert_eq!(dl.left, dr.right);
            prop_assert_eq!(dl.right, dr.left);
        }
    }

    #[test]
    fn serde_round_trip_and_deny_unknown_fields(
        record_id in token_strategy(),
        orig in prop::collection::vec(any::<u8>(), 0..=32),
        res in prop::collection::vec(any::<u8>(), 0..=32),
        src_prof in token_strategy(),
        dst_prof in token_strategy(),
        props in unique_properties_strategy(),
        src in source_ref_strategy(true),
    ) {
        let rec = build_valid_record(record_id, orig, res, src_prof, dst_prof, props, src.clone())
            .map_err(|e| TestCaseError::fail(format!("record build failed: {e}")))?;

        let rec_json = serde_json::to_string(&rec)
            .map_err(|e| TestCaseError::fail(format!("serialize record: {e}")))?;
        let decoded: MigrationRecord = serde_json::from_str(&rec_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize record: {e}")))?;
        prop_assert_eq!(&decoded, &rec);

        let mut rec_val: serde_json::Value = serde_json::from_str(&rec_json)
            .map_err(|e| TestCaseError::fail(format!("parse record json: {e}")))?;
        prop_assert!(insert_unknown_field(&mut rec_val));
        prop_assert!(serde_json::from_value::<MigrationRecord>(rec_val).is_err());

        let mut src_val = serde_json::to_value(&src)
            .map_err(|e| TestCaseError::fail(format!("value source: {e}")))?;
        prop_assert!(insert_unknown_field(&mut src_val));
        prop_assert!(serde_json::from_value::<SourceReference>(src_val).is_err());

        let mut view_val = serde_json::to_value(src.reader_view())
            .map_err(|e| TestCaseError::fail(format!("value view: {e}")))?;
        prop_assert!(insert_unknown_field(&mut view_val));
        prop_assert!(serde_json::from_value::<ReaderSourceView>(view_val).is_err());

        if let Some(first_prop) = rec.properties.first() {
            let mut prop_val = serde_json::to_value(first_prop)
                .map_err(|e| TestCaseError::fail(format!("value prop: {e}")))?;
            prop_assert!(insert_unknown_field(&mut prop_val));
            prop_assert!(serde_json::from_value::<PropertyRecord>(prop_val).is_err());
        }

        let cmp = rec.compare_normalized(&rec);
        let mut cmp_val = serde_json::to_value(&cmp)
            .map_err(|e| TestCaseError::fail(format!("value cmp: {e}")))?;
        prop_assert!(insert_unknown_field(&mut cmp_val));
        prop_assert!(serde_json::from_value::<SemanticComparison>(cmp_val).is_err());

        let diff = PropertyDifference {
            property: String::from("cell_order"),
            left: Some(PropertyOutcome::Preserved),
            right: Some(PropertyOutcome::Lost),
        };
        let mut diff_val = serde_json::to_value(&diff)
            .map_err(|e| TestCaseError::fail(format!("value diff: {e}")))?;
        prop_assert!(insert_unknown_field(&mut diff_val));
        prop_assert!(serde_json::from_value::<PropertyDifference>(diff_val).is_err());
    }
}

#[test]
fn next_slice_note_and_empty_digest_anchor() {
    assert!(!NEXT_SLICE_NOTE.is_empty());
    assert!(NEXT_SLICE_NOTE.contains("#22041"));
    assert!(NEXT_SLICE_NOTE.contains("#22177"));
    assert!(NEXT_SLICE_NOTE.contains("#22243"));
    assert_eq!(
        digest_hex(&[]),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
}
