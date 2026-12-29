//! Complementary property-based audit tests for `id_store::migration_record`
//! (`pkgs/id/crates/id-store/src/migration_record.rs`, Refs #22585, #4405).
//!
//! Focuses on invariants not covered by `migration_record_proptest.rs` or
//! `audit_093337_migration_record_proptest.rs`:
//! - `PropertyOutcome` total order and `snake_case` JSON serde contract.
//! - `deny_unknown_fields` and `skip_serializing_if` omission across all five
//!   serde structs (`ReaderSourceView`, `MigrationRecord`, `PropertyDifference`,
//!   `SemanticComparison`, `PropertyRecord`, `SourceReference`).
//! - Exact set-theoretic characterization, profile-mismatch behavior,
//!   transitivity, and metadata-invariance of `MigrationRecord::compare_normalized`.
//! - Validation edge cases: empty `property.name` (`BadProperty`), uppercase hex
//!   digest rejection (`DigestMismatch`), unsorted deserialized `properties`,
//!   empty-byte BLAKE3 digests, and `MigrationRecordError` `Display`/`Error`.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as StdError;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, NEXT_SLICE_NOTE, PropertyDifference, PropertyOutcome,
    PropertyRecord, ReaderSourceView, SemanticComparison, SourceReference, digest_hex,
};
use proptest::prelude::*;

fn arb_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.-]{1,24}"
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
        "[a-zA-Z0-9 _.:-]{1,40}",
        prop::option::of("[0-9a-f]{8,16}"),
        prop::option::of("[0-9a-f]{8,16}"),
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

fn arb_properties() -> impl Strategy<Value = Vec<PropertyRecord>> {
    prop::collection::btree_set(arb_token(), 1..=6).prop_flat_map(|names| {
        names
            .into_iter()
            .map(arb_property_with_name)
            .collect::<Vec<_>>()
    })
}

fn arb_source_reference() -> impl Strategy<Value = SourceReference> {
    (
        arb_token(),
        any::<bool>(),
        prop::option::of("[a-zA-Z0-9 _-]{1,28}"),
        prop::collection::btree_map(arb_token(), "[a-zA-Z0-9 _-]{0,24}", 0..=4),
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

fn build_record(
    record_id: String,
    original_bytes: Vec<u8>,
    result_bytes: Vec<u8>,
    source_profile: String,
    destination_profile: String,
    converter_name: String,
    converter_version: String,
    parameters: BTreeMap<String, String>,
    converted_at_unix: i64,
    properties: Vec<PropertyRecord>,
    source: SourceReference,
) -> Result<MigrationRecord, TestCaseError> {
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
    .map_err(|err| TestCaseError::fail(format!("unexpected MigrationRecord::new error: {err}")))
}

fn arb_valid_record() -> impl Strategy<Value = MigrationRecord> {
    (
        arb_token(),
        prop::collection::vec(any::<u8>(), 0..64),
        prop::collection::vec(any::<u8>(), 0..64),
        arb_token(),
        arb_token(),
        arb_token(),
        arb_token(),
        prop::collection::btree_map(arb_token(), "[a-zA-Z0-9_.-]{0,16}", 0..=3),
        any::<i64>(),
        arb_properties(),
        arb_source_reference(),
    )
        .prop_filter_map(
            "valid migration record",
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
                .ok()
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `compare_normalized` differences are the exact symmetric difference of
    /// `normalized_semantics()` maps, sorted by property name, with every
    /// entry having `left != right` and at least one side `Some`.
    #[test]
    fn compare_normalized_matches_set_theoretic_difference_and_roundtrips_json(
        left in arb_valid_record(),
        right in arb_valid_record(),
    ) {
        let cmp = left.compare_normalized(&right);
        prop_assert!(!cmp.claims_pixel_identity);

        let left_map = left.normalized_semantics();
        let right_map = right.normalized_semantics();
        let all_keys: BTreeSet<&String> = left_map.keys().chain(right_map.keys()).collect();

        let expected_diffs: Vec<PropertyDifference> = all_keys
            .into_iter()
            .filter_map(|key| {
                let l_val = left_map.get(key).copied();
                let r_val = right_map.get(key).copied();
                (l_val != r_val).then(|| PropertyDifference {
                    property: key.clone(),
                    left: l_val,
                    right: r_val,
                })
            })
            .collect();

        prop_assert_eq!(&cmp.differences, &expected_diffs);
        for diff in &cmp.differences {
            prop_assert_ne!(diff.left, diff.right);
            prop_assert!(diff.left.is_some() || diff.right.is_some());
        }

        let expected_profiles = left.source_profile == right.source_profile
            && left.destination_profile == right.destination_profile;
        prop_assert_eq!(cmp.profiles_match, expected_profiles);
        prop_assert_eq!(cmp.equivalent, expected_diffs.is_empty() && expected_profiles);

        let Ok(json) = serde_json::to_string(&cmp) else {
            return Err(TestCaseError::fail("SemanticComparison should serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<SemanticComparison>(&json) else {
            return Err(TestCaseError::fail("SemanticComparison should deserialize"));
        };
        prop_assert_eq!(&decoded, &cmp);

        let Ok(mut val) = serde_json::to_value(&cmp) else {
            return Err(TestCaseError::fail("SemanticComparison should convert to Value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("smuggled".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<SemanticComparison>(val).is_err());
    }

    /// Changing either `source_profile` or `destination_profile` while keeping
    /// all properties identical yields `profiles_match == false`,
    /// `differences.is_empty()`, and `equivalent == false`.
    #[test]
    fn compare_normalized_detects_profile_mismatch_with_identical_properties(
        record in arb_valid_record(),
        flip_source in any::<bool>(),
    ) {
        let mut other = record.clone();
        if flip_source {
            other.source_profile = format!("{}-alt", other.source_profile);
        } else {
            other.destination_profile = format!("{}-alt", other.destination_profile);
        }
        let cmp = record.compare_normalized(&other);
        prop_assert!(!cmp.profiles_match);
        prop_assert!(cmp.differences.is_empty());
        prop_assert!(!cmp.equivalent);
        prop_assert!(!cmp.claims_pixel_identity);
    }

    /// `compare_normalized` is invariant to converter identity/version,
    /// property evidence/value digests, and source authorization/private fields,
    /// and is transitive across three equivalent records.
    #[test]
    fn compare_normalized_is_metadata_invariant_and_transitive(
        base in arb_valid_record(),
        conv_b in arb_token(),
        ver_b in arb_token(),
        conv_c in arb_token(),
        ver_c in arb_token(),
        source_b in arb_source_reference(),
        source_c in arb_source_reference(),
    ) {
        let props_b: Vec<PropertyRecord> = base
            .properties
            .iter()
            .rev()
            .map(|p| PropertyRecord {
                name: p.name.clone(),
                outcome: p.outcome,
                evidence: format!("host-b: {}", p.evidence),
                source_value_digest: Some("deadbeef".to_owned()),
                result_value_digest: None,
            })
            .collect();
        let props_c: Vec<PropertyRecord> = base
            .properties
            .iter()
            .map(|p| PropertyRecord {
                name: p.name.clone(),
                outcome: p.outcome,
                evidence: format!("host-c: {}", p.evidence),
                source_value_digest: None,
                result_value_digest: Some("cafebabe".to_owned()),
            })
            .collect();

        let rec_b = build_record(
            format!("{}-b", base.record_id),
            b"host-b-orig".to_vec(),
            b"host-b-res".to_vec(),
            base.source_profile.clone(),
            base.destination_profile.clone(),
            conv_b,
            ver_b,
            BTreeMap::new(),
            base.converted_at_unix.wrapping_add(1),
            props_b,
            source_b,
        )?;
        let rec_c = build_record(
            format!("{}-c", base.record_id),
            b"host-c-orig".to_vec(),
            b"host-c-res".to_vec(),
            base.source_profile.clone(),
            base.destination_profile.clone(),
            conv_c,
            ver_c,
            BTreeMap::new(),
            base.converted_at_unix.wrapping_sub(1),
            props_c,
            source_c,
        )?;

        let ab = base.compare_normalized(&rec_b);
        let bc = rec_b.compare_normalized(&rec_c);
        let ac = base.compare_normalized(&rec_c);
        prop_assert!(ab.equivalent);
        prop_assert!(bc.equivalent);
        prop_assert!(ac.equivalent);
        prop_assert!(!ac.claims_pixel_identity);
    }

    /// `ReaderSourceView` omits absent optional fields in JSON, rejects unknown
    /// fields on deserialization, and round-trips cleanly.
    #[test]
    fn reader_source_view_json_skips_empty_fields_and_denies_unknown(
        source in arb_source_reference(),
    ) {
        let view = source.reader_view();
        let Ok(val) = serde_json::to_value(&view) else {
            return Err(TestCaseError::fail("ReaderSourceView should convert to Value"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("ReaderSourceView JSON should be an object"));
        };
        prop_assert_eq!(obj.contains_key("title"), view.title.is_some());
        prop_assert_eq!(
            obj.contains_key("private_fields"),
            !view.private_fields.is_empty()
        );
        if !source.authorized {
            prop_assert_eq!(obj.len(), 1);
            prop_assert!(obj.contains_key("source_id"));
        }

        let Ok(roundtrip) = serde_json::from_value::<ReaderSourceView>(val.clone()) else {
            return Err(TestCaseError::fail("ReaderSourceView should deserialize"));
        };
        prop_assert_eq!(&roundtrip, &view);

        let mut smuggled = val;
        if let Some(map) = smuggled.as_object_mut() {
            map.insert("extra".to_owned(), serde_json::json!("nope"));
        }
        prop_assert!(serde_json::from_value::<ReaderSourceView>(smuggled).is_err());
    }

    /// Validation rejects uppercase hex digests, rejects empty `property.name`,
    /// accepts unsorted property lists after deserialization, and rejects
    /// unknown fields on `MigrationRecord`.
    #[test]
    fn validation_edge_cases_and_unknown_field_rejection(
        record in arb_valid_record(),
    ) {
        let mut reversed = record.clone();
        reversed.properties.reverse();
        prop_assert_eq!(reversed.validate(), Ok(()));
        prop_assert_eq!(reversed.normalized_semantics(), record.normalized_semantics());

        let upper_orig = record.original_digest.to_ascii_uppercase();
        if upper_orig != record.original_digest {
            let mut bad = record.clone();
            bad.original_digest = upper_orig;
            prop_assert_eq!(
                bad.validate(),
                Err(MigrationRecordError::DigestMismatch("original"))
            );
        }

        let upper_res = record.result_digest.to_ascii_uppercase();
        if upper_res != record.result_digest {
            let mut bad = record.clone();
            bad.result_digest = upper_res.clone();
            prop_assert_eq!(
                bad.validate(),
                Err(MigrationRecordError::DigestMismatch("result"))
            );
            prop_assert!(!record.traces_result(&upper_res));
        }

        let mut empty_prop_name = record.clone();
        empty_prop_name.properties = vec![PropertyRecord {
            name: String::new(),
            outcome: PropertyOutcome::Unknown,
            evidence: "present".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        }];
        prop_assert_eq!(
            empty_prop_name.validate(),
            Err(MigrationRecordError::BadProperty(String::new()))
        );

        let Ok(mut val) = serde_json::to_value(&record) else {
            return Err(TestCaseError::fail("MigrationRecord should convert to Value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("smuggled".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<MigrationRecord>(val).is_err());
    }

    /// Unknown `PropertyOutcome` JSON strings are rejected by serde.
    #[test]
    fn property_outcome_rejects_arbitrary_unknown_strings(
        raw in "[a-z_]{1,20}".prop_filter(
            "not a valid variant",
            |s| !matches!(s.as_str(), "preserved" | "lost" | "unsupported" | "unknown"),
        ),
    ) {
        let json = serde_json::json!(raw);
        prop_assert!(serde_json::from_value::<PropertyOutcome>(json).is_err());
    }
}

#[test]
fn property_outcome_total_order_and_snake_case_serde() -> Result<(), String> {
    let ordered = [
        (PropertyOutcome::Preserved, "\"preserved\""),
        (PropertyOutcome::Lost, "\"lost\""),
        (PropertyOutcome::Unsupported, "\"unsupported\""),
        (PropertyOutcome::Unknown, "\"unknown\""),
    ];

    for pair in ordered.windows(2) {
        if let [first, second] = pair {
            assert!(first.0 < second.0);
        }
    }

    for (variant, expected_json) in ordered {
        let serialized = serde_json::to_string(&variant)
            .map_err(|err| format!("serialize outcome failed: {err}"))?;
        assert_eq!(serialized, expected_json);
        let decoded: PropertyOutcome = serde_json::from_str(&serialized)
            .map_err(|err| format!("deserialize outcome failed: {err}"))?;
        assert_eq!(decoded, variant);
    }
    Ok(())
}

#[test]
fn property_difference_skips_none_sides_and_denies_unknown_fields() -> Result<(), String> {
    let left_only = PropertyDifference {
        property: "cell_order".to_owned(),
        left: Some(PropertyOutcome::Preserved),
        right: None,
    };
    let val = serde_json::to_value(&left_only)
        .map_err(|err| format!("serialize PropertyDifference failed: {err}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "PropertyDifference JSON should be an object".to_owned())?;
    assert!(obj.contains_key("left"));
    assert!(!obj.contains_key("right"));

    let mut smuggled = val.clone();
    if let Some(map) = smuggled.as_object_mut() {
        map.insert("extra".to_owned(), serde_json::json!(42));
    }
    assert!(serde_json::from_value::<PropertyDifference>(smuggled).is_err());
    Ok(())
}

#[test]
fn empty_bytes_record_uses_canonical_blake3_empty_digest_and_errors_format_cleanly()
-> Result<(), String> {
    let empty_blake3 = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";
    assert_eq!(digest_hex(&[]), empty_blake3);

    let record = MigrationRecord::new(
        "mig-empty".to_owned(),
        Vec::new(),
        Vec::new(),
        "v1".to_owned(),
        "v2".to_owned(),
        "conv".to_owned(),
        "0.1.0".to_owned(),
        BTreeMap::new(),
        0,
        vec![PropertyRecord {
            name: "empty_payload".to_owned(),
            outcome: PropertyOutcome::Preserved,
            evidence: "zero-byte input maps to zero-byte output".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        }],
        SourceReference {
            source_id: "src-empty".to_owned(),
            authorized: false,
            title: None,
            private_fields: BTreeMap::new(),
        },
    )
    .map_err(|err| format!("empty-byte record should validate: {err}"))?;

    assert_eq!(record.original_digest, empty_blake3);
    assert_eq!(record.result_digest, empty_blake3);
    assert!(record.traces_result(empty_blake3));
    assert!(!record.traces_result(&empty_blake3[..63]));
    assert!(!NEXT_SLICE_NOTE.is_empty());

    let errors: [(&str, MigrationRecordError); 5] = [
        ("record_id", MigrationRecordError::EmptyField("record_id")),
        ("original", MigrationRecordError::DigestMismatch("original")),
        ("no properties", MigrationRecordError::NoProperties),
        (
            "cell_order",
            MigrationRecordError::DuplicateProperty("cell_order".to_owned()),
        ),
        (
            "date_tz",
            MigrationRecordError::BadProperty("date_tz".to_owned()),
        ),
    ];
    for (needle, err) in errors {
        let rendered = format!("{err}");
        assert!(
            rendered.contains(needle),
            "error display '{rendered}' should mention '{needle}'"
        );
        let as_std_err: &dyn StdError = &err;
        assert!(as_std_err.source().is_none());
    }
    Ok(())
}
