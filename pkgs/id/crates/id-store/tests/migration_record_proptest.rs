//! Property-based tests for `id_store::migration_record` (Refs #22585, #4405, #20785).
//!
//! Validates PREMIS v3 migration record invariants:
//! - BLAKE3 hex digest determinism, length, lowercase encoding, and mutation sensitivity.
//! - Canonical property sorting (permutation independence) and JSON persistence round-trips.
//! - Source grant redaction: denied `SourceReference::reader_view` never leaks titles or private fields.
//! - Validation error paths for empty required fields, digest tampering, empty/duplicate/malformed properties.
//! - Algebraic properties of `MigrationRecord::compare_normalized`: reflexivity, symmetry,
//!   sorted differences, byte/parameter/timestamp independence, and `claims_pixel_identity == false`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};

fn arb_non_empty_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.-]{1,32}"
}

fn arb_outcome() -> impl Strategy<Value = PropertyOutcome> {
    prop_oneof![
        Just(PropertyOutcome::Preserved),
        Just(PropertyOutcome::Lost),
        Just(PropertyOutcome::Unsupported),
        Just(PropertyOutcome::Unknown),
    ]
}

fn arb_property_with_name(name: String) -> impl Strategy<Value = PropertyRecord> {
    (
        arb_outcome(),
        "[a-zA-Z0-9 _.:-]{1,48}",
        proptest::option::of("[0-9a-f]{8,16}"),
        proptest::option::of("[0-9a-f]{8,16}"),
    )
        .prop_map(
            move |(outcome, evidence, source_value_digest, result_value_digest)| PropertyRecord {
                name: name.clone(),
                outcome,
                evidence,
                source_value_digest,
                result_value_digest,
            },
        )
}

fn arb_unique_properties() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_set(arb_non_empty_token(), 1..8).prop_flat_map(|names| {
        names
            .into_iter()
            .map(arb_property_with_name)
            .collect::<Vec<_>>()
    })
}

fn arb_source_reference() -> impl Strategy<Value = SourceReference> {
    (
        arb_non_empty_token(),
        any::<bool>(),
        proptest::option::of("[a-zA-Z0-9 _-]{1,32}"),
        prop::collection::btree_map(arb_non_empty_token(), "[a-zA-Z0-9 _-]{0,32}", 0..6),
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

fn arb_valid_record() -> impl Strategy<Value = MigrationRecord> {
    (
        arb_non_empty_token(),
        prop::collection::vec(any::<u8>(), 0..128),
        prop::collection::vec(any::<u8>(), 0..128),
        arb_non_empty_token(),
        arb_non_empty_token(),
        arb_non_empty_token(),
        arb_non_empty_token(),
        prop::collection::btree_map(arb_non_empty_token(), "[a-zA-Z0-9_.-]{0,24}", 0..5),
        any::<i64>(),
        arb_unique_properties(),
        arb_source_reference(),
    )
        .prop_map(
            |(
                record_id,
                original_bytes,
                result_bytes,
                source_profile,
                destination_profile,
                converter_name,
                converter_version,
                parameters,
                converted_at_unix,
                properties,
                source,
            )| {
                MigrationRecord::new(
                    record_id,
                    original_bytes,
                    result_bytes,
                    source_profile,
                    destination_profile,
                    converter_name,
                    converter_version,
                    parameters,
                    converted_at_unix,
                    properties,
                    source,
                )
                .unwrap()
            },
        )
}

proptest! {
    #[test]
    fn digest_hex_is_64_lowercase_hex_and_sensitive_to_mutation(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in 0usize..256,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let d1 = digest_hex(&bytes);
        let d2 = digest_hex(&bytes);
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        if !bytes.is_empty() {
            let mut mutated = bytes.clone();
            let idx = flip_idx % mutated.len();
            mutated[idx] ^= flip_mask;
            prop_assert_ne!(digest_hex(&mutated), d1);
        }
    }

    #[test]
    fn source_reference_reader_view_redacts_when_denied(source in arb_source_reference()) {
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
    fn valid_record_json_roundtrips_and_sorts_properties(record in arb_valid_record()) {
        prop_assert!(record.validate().is_ok());
        prop_assert!(record.traces_result(&record.result_digest));
        prop_assert!(!record.traces_result(""));
        prop_assert!(record.properties.windows(2).all(|w| w[0].name < w[1].name));

        let json = serde_json::to_string(&record).unwrap();
        let decoded: MigrationRecord = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &record);
        prop_assert!(decoded.validate().is_ok());
    }

    #[test]
    fn property_input_permutation_produces_identical_record(
        record in arb_valid_record(),
    ) {
        let mut reversed = record.properties.clone();
        reversed.reverse();
        let rebuilt = MigrationRecord::new(
            record.record_id.clone(),
            record.original_bytes.clone(),
            record.result_bytes.clone(),
            record.source_profile.clone(),
            record.destination_profile.clone(),
            record.converter_name.clone(),
            record.converter_version.clone(),
            record.parameters.clone(),
            record.converted_at_unix,
            reversed,
            record.source.clone(),
        )
        .unwrap();
        prop_assert_eq!(rebuilt, record);
    }

    #[test]
    fn compare_normalized_is_reflexive_symmetric_and_never_claims_pixel_identity(
        left in arb_valid_record(),
        right in arb_valid_record(),
    ) {
        let self_cmp = left.compare_normalized(&left);
        prop_assert!(self_cmp.equivalent);
        prop_assert!(self_cmp.profiles_match);
        prop_assert!(!self_cmp.claims_pixel_identity);
        prop_assert!(self_cmp.differences.is_empty());

        let lr = left.compare_normalized(&right);
        let rl = right.compare_normalized(&left);
        prop_assert!(!lr.claims_pixel_identity);
        prop_assert!(!rl.claims_pixel_identity);
        prop_assert_eq!(lr.equivalent, rl.equivalent);
        prop_assert_eq!(lr.profiles_match, rl.profiles_match);
        prop_assert_eq!(lr.differences.len(), rl.differences.len());
        prop_assert!(lr.differences.windows(2).all(|w| w[0].property < w[1].property));
        for (a, b) in lr.differences.iter().zip(rl.differences.iter()) {
            prop_assert_eq!(&a.property, &b.property);
            prop_assert_eq!(a.left, b.right);
            prop_assert_eq!(a.right, b.left);
        }
    }

    #[test]
    fn compare_normalized_ignores_bytes_parameters_and_timestamp(
        record in arb_valid_record(),
        other_orig in prop::collection::vec(any::<u8>(), 0..64),
        other_res in prop::collection::vec(any::<u8>(), 0..64),
        other_ts in any::<i64>(),
        other_params in prop::collection::btree_map(arb_non_empty_token(), "[a-z0-9]{0,16}", 0..4),
    ) {
        let other = MigrationRecord::new(
            format!("{}-host-b", record.record_id),
            other_orig,
            other_res,
            record.source_profile.clone(),
            record.destination_profile.clone(),
            record.converter_name.clone(),
            record.converter_version.clone(),
            other_params,
            other_ts,
            record.properties.clone(),
            record.source.clone(),
        )
        .unwrap();
        let cmp = record.compare_normalized(&other);
        prop_assert!(cmp.equivalent);
        prop_assert!(cmp.profiles_match);
        prop_assert!(!cmp.claims_pixel_identity);
        prop_assert!(cmp.differences.is_empty());
    }

    #[test]
    fn validation_rejects_tampered_digests_and_broken_invariants(
        record in arb_valid_record(),
        empty_which in 0u8..6,
    ) {
        let mut empty_field = record.clone();
        let expected_field = match empty_which {
            0 => {
                empty_field.record_id.clear();
                "record_id"
            }
            1 => {
                empty_field.source_profile.clear();
                "source_profile"
            }
            2 => {
                empty_field.destination_profile.clear();
                "destination_profile"
            }
            3 => {
                empty_field.converter_name.clear();
                "converter_name"
            }
            4 => {
                empty_field.converter_version.clear();
                "converter_version"
            }
            _ => {
                empty_field.source.source_id.clear();
                "source_id"
            }
        };
        prop_assert_eq!(
            empty_field.validate(),
            Err(MigrationRecordError::EmptyField(expected_field))
        );

        let mut bad_orig = record.clone();
        bad_orig.original_digest = "0".repeat(64);
        if bad_orig.original_digest != digest_hex(&bad_orig.original_bytes) {
            prop_assert_eq!(
                bad_orig.validate(),
                Err(MigrationRecordError::DigestMismatch("original"))
            );
        }

        let mut bad_res = record.clone();
        bad_res.result_digest = "f".repeat(64);
        if bad_res.result_digest != digest_hex(&bad_res.result_bytes) {
            prop_assert_eq!(
                bad_res.validate(),
                Err(MigrationRecordError::DigestMismatch("result"))
            );
        }

        let mut no_props = record.clone();
        no_props.properties.clear();
        prop_assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

        let mut dup_prop = record.clone();
        let first = dup_prop.properties[0].clone();
        let dup_name = first.name.clone();
        dup_prop.properties.push(first);
        prop_assert_eq!(
            dup_prop.validate(),
            Err(MigrationRecordError::DuplicateProperty(dup_name))
        );

        let mut empty_evidence = record;
        let prop_name = empty_evidence.properties[0].name.clone();
        empty_evidence.properties[0].evidence.clear();
        prop_assert_eq!(
            empty_evidence.validate(),
            Err(MigrationRecordError::BadProperty(prop_name))
        );
    }
}
