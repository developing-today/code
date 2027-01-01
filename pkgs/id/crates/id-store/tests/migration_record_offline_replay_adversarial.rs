//! Defensive offline-replay verification tests for `id_store::migration_record` (Refs #22585).
//!
//! Exercises offline digest tamper detection, provenance and duplicate/malformed
//! property rejection, fail-closed `#[serde(deny_unknown_fields)]` wire decoding
//! across all public record types, denied `SourceReference::reader_view()`
//! redaction, cross-host `compare_normalized` symmetry and divergence detection,
//! and pre-epoch clock-skew round-trip determinism.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyDifference, PropertyOutcome, PropertyRecord,
    ReaderSourceView, SemanticComparison, SourceReference, digest_hex,
};

fn sample_properties() -> Vec<PropertyRecord> {
    vec![
        PropertyRecord {
            name: "cell_order".to_owned(),
            outcome: PropertyOutcome::Preserved,
            evidence: "cells retain canonical sequence order".to_owned(),
            source_value_digest: Some(digest_hex(b"src-cell-order")),
            result_value_digest: Some(digest_hex(b"dst-cell-order")),
        },
        PropertyRecord {
            name: "date_timezone".to_owned(),
            outcome: PropertyOutcome::Lost,
            evidence: "target schema stores naive timestamps".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        },
        PropertyRecord {
            name: "embedded_ref".to_owned(),
            outcome: PropertyOutcome::Unsupported,
            evidence: "target schema has no embed slot".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        },
    ]
}

fn sample_source(authorized: bool) -> SourceReference {
    let mut private_fields = BTreeMap::new();
    private_fields.insert(
        "custody_note".to_owned(),
        "restricted-offline-note".to_owned(),
    );
    private_fields.insert("author_hint".to_owned(), "alice-private".to_owned());
    SourceReference {
        source_id: "src-artefact-101".to_owned(),
        authorized,
        title: Some("Confidential Migration Source".to_owned()),
        private_fields,
    }
}

fn build_record(
    original: &[u8],
    result: &[u8],
    converted_at_unix: i64,
    authorized: bool,
) -> MigrationRecord {
    let mut params = BTreeMap::new();
    params.insert("mode".to_owned(), "strict".to_owned());
    params.insert("locale".to_owned(), "C".to_owned());
    MigrationRecord::new(
        "mig-rec-172".to_owned(),
        original.to_vec(),
        result.to_vec(),
        "schema-v1".to_owned(),
        "schema-v2".to_owned(),
        "id-migrator".to_owned(),
        "2.1.0".to_owned(),
        params,
        converted_at_unix,
        sample_properties(),
        sample_source(authorized),
    )
    .expect("sample migration record must be valid")
}

#[test]
fn offline_replay_rejects_tampered_original_and_result_bytes_and_uppercase_digests() {
    let base = build_record(b"orig-payload-v1", b"dest-payload-v2", 1_735_475_641, true);
    assert_eq!(base.validate(), Ok(()));

    // Single-bit tamper on retained original bytes fails with original DigestMismatch.
    let mut bad_orig = base.clone();
    bad_orig.original_bytes[0] ^= 0x01;
    assert_eq!(
        bad_orig.validate(),
        Err(MigrationRecordError::DigestMismatch("original"))
    );

    // Single-bit tamper on retained result bytes fails with result DigestMismatch.
    let mut bad_res = base.clone();
    bad_res.result_bytes[0] ^= 0x80;
    assert_eq!(
        bad_res.validate(),
        Err(MigrationRecordError::DigestMismatch("result"))
    );

    // Uppercase hex digest is non-canonical and must fail validation.
    let mut upper_orig = base.clone();
    upper_orig.original_digest = upper_orig.original_digest.to_ascii_uppercase();
    assert_eq!(
        upper_orig.validate(),
        Err(MigrationRecordError::DigestMismatch("original"))
    );

    let mut upper_res = base;
    upper_res.result_digest = upper_res.result_digest.to_ascii_uppercase();
    assert_eq!(
        upper_res.validate(),
        Err(MigrationRecordError::DigestMismatch("result"))
    );
}

#[test]
fn offline_replay_rejects_empty_provenance_and_malformed_or_duplicate_properties() {
    let base = build_record(b"orig", b"dest", 1_700_000_000, true);

    let empty_cases: [(&str, fn(&mut MigrationRecord)); 6] = [
        ("record_id", |r| r.record_id.clear()),
        ("source_profile", |r| r.source_profile.clear()),
        ("destination_profile", |r| r.destination_profile.clear()),
        ("converter_name", |r| r.converter_name.clear()),
        ("converter_version", |r| r.converter_version.clear()),
        ("source_id", |r| r.source.source_id.clear()),
    ];
    for (expected_field, mutate) in empty_cases {
        let mut mutated = base.clone();
        mutate(&mut mutated);
        assert_eq!(
            mutated.validate(),
            Err(MigrationRecordError::EmptyField(expected_field))
        );
    }

    let mut no_props = base.clone();
    no_props.properties.clear();
    assert_eq!(no_props.validate(), Err(MigrationRecordError::NoProperties));

    let mut empty_name = base.clone();
    empty_name.properties[0].name.clear();
    assert_eq!(
        empty_name.validate(),
        Err(MigrationRecordError::BadProperty(String::new()))
    );

    let mut empty_evidence = base.clone();
    let prop_name = empty_evidence.properties[1].name.clone();
    empty_evidence.properties[1].evidence.clear();
    assert_eq!(
        empty_evidence.validate(),
        Err(MigrationRecordError::BadProperty(prop_name))
    );

    // Non-adjacent duplicate property after deserialization must fail closed.
    let mut dup = base;
    let first = dup.properties[0].clone();
    let dup_name = first.name.clone();
    dup.properties.push(first);
    let wire = serde_json::to_vec(&dup).expect("serialize duplicate record");
    let decoded: MigrationRecord =
        serde_json::from_slice(&wire).expect("deserialize duplicate record");
    assert_eq!(
        decoded.validate(),
        Err(MigrationRecordError::DuplicateProperty(dup_name))
    );
}

#[test]
fn offline_replay_rejects_unknown_fields_across_all_wire_structs() {
    let record = build_record(b"orig", b"dest", 1_700_000_000, true);
    let mut record_val = serde_json::to_value(&record).expect("serialize MigrationRecord");
    record_val
        .as_object_mut()
        .expect("object")
        .insert("extra_wire_field".to_owned(), serde_json::json!(1));
    assert!(serde_json::from_value::<MigrationRecord>(record_val).is_err());

    let mut prop_val =
        serde_json::to_value(&record.properties[0]).expect("serialize PropertyRecord");
    prop_val
        .as_object_mut()
        .expect("object")
        .insert("injected".to_owned(), serde_json::json!("x"));
    assert!(serde_json::from_value::<PropertyRecord>(prop_val).is_err());

    let mut src_val = serde_json::to_value(&record.source).expect("serialize SourceReference");
    src_val
        .as_object_mut()
        .expect("object")
        .insert("bypass".to_owned(), serde_json::json!(true));
    assert!(serde_json::from_value::<SourceReference>(src_val).is_err());

    let view: ReaderSourceView = record.source.reader_view();
    let mut view_val = serde_json::to_value(&view).expect("serialize ReaderSourceView");
    view_val
        .as_object_mut()
        .expect("object")
        .insert("leaked".to_owned(), serde_json::json!("secret"));
    assert!(serde_json::from_value::<ReaderSourceView>(view_val).is_err());

    let diff = PropertyDifference {
        property: "cell_order".to_owned(),
        left: Some(PropertyOutcome::Preserved),
        right: Some(PropertyOutcome::Lost),
    };
    let mut diff_val = serde_json::to_value(&diff).expect("serialize PropertyDifference");
    diff_val
        .as_object_mut()
        .expect("object")
        .insert("extra".to_owned(), serde_json::json!(0));
    assert!(serde_json::from_value::<PropertyDifference>(diff_val).is_err());

    let cmp = record.compare_normalized(&record);
    let mut cmp_val = serde_json::to_value(&cmp).expect("serialize SemanticComparison");
    cmp_val
        .as_object_mut()
        .expect("object")
        .insert("extra".to_owned(), serde_json::json!(false));
    assert!(serde_json::from_value::<SemanticComparison>(cmp_val).is_err());
}

#[test]
fn offline_replay_denied_source_reader_view_redacts_title_and_private_fields() {
    let denied_record = build_record(b"orig", b"dest", 1_700_000_000, false);
    let denied_view = denied_record.source.reader_view();
    assert_eq!(denied_view.source_id, "src-artefact-101");
    assert_eq!(denied_view.title, None);
    assert!(denied_view.private_fields.is_empty());

    let json = serde_json::to_string(&denied_view).expect("serialize denied view");
    assert!(!json.contains("Confidential Migration Source"));
    assert!(!json.contains("restricted-offline-note"));
    assert!(!json.contains("alice-private"));
    assert!(!json.contains("title"));
    assert!(!json.contains("private_fields"));

    let granted_view = build_record(b"orig", b"dest", 1_700_000_000, true)
        .source
        .reader_view();
    assert_eq!(
        granted_view.title.as_deref(),
        Some("Confidential Migration Source")
    );
    assert_eq!(granted_view.private_fields.len(), 2);
}

#[test]
fn offline_replay_compare_normalized_is_order_independent_symmetric_and_never_claims_pixel_identity()
 {
    let host_a = build_record(
        b"host-a-orig-bytes",
        b"host-a-dest-bytes",
        1_700_000_010,
        true,
    );
    let mut reversed_props = sample_properties();
    reversed_props.reverse();
    let host_b = MigrationRecord::new(
        "mig-rec-host-b".to_owned(),
        b"host-b-orig-bytes".to_vec(),
        b"host-b-dest-bytes-different-encoding".to_vec(),
        "schema-v1".to_owned(),
        "schema-v2".to_owned(),
        "other-migrator".to_owned(),
        "9.9.9".to_owned(),
        BTreeMap::new(),
        1_700_000_999,
        reversed_props,
        sample_source(false),
    )
    .expect("host_b record valid");

    let ab = host_a.compare_normalized(&host_b);
    let ba = host_b.compare_normalized(&host_a);
    assert_eq!(ab, ba);
    assert!(ab.equivalent);
    assert!(ab.profiles_match);
    assert!(ab.differences.is_empty());
    assert!(!ab.claims_pixel_identity);
}

#[test]
fn offline_replay_compare_normalized_detects_profile_divergence_and_asymmetric_property_sets() {
    let host_a = build_record(b"orig", b"dest", 1_700_000_000, true);

    // Destination profile mismatch breaks equivalence even with identical properties.
    let mut diff_profile = host_a.clone();
    diff_profile.destination_profile = "schema-v3".to_owned();
    let profile_cmp = host_a.compare_normalized(&diff_profile);
    assert!(!profile_cmp.equivalent);
    assert!(!profile_cmp.profiles_match);
    assert!(profile_cmp.differences.is_empty());
    assert!(!profile_cmp.claims_pixel_identity);

    // Extra property on right, missing property on right, and outcome disagreement are sorted by name.
    let mut host_b_props = vec![
        PropertyRecord {
            name: "alpha_extra".to_owned(),
            outcome: PropertyOutcome::Unknown,
            evidence: "only reported by host B".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        },
        PropertyRecord {
            name: "cell_order".to_owned(),
            outcome: PropertyOutcome::Lost,
            evidence: "host B dropped cell order".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        },
        PropertyRecord {
            name: "date_timezone".to_owned(),
            outcome: PropertyOutcome::Lost,
            evidence: "same outcome as host A".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        },
    ];
    host_b_props.reverse();
    let host_b = MigrationRecord::new(
        "mig-rec-host-b-div".to_owned(),
        b"orig".to_vec(),
        b"dest".to_vec(),
        "schema-v1".to_owned(),
        "schema-v2".to_owned(),
        "id-migrator".to_owned(),
        "2.1.0".to_owned(),
        BTreeMap::new(),
        1_700_000_000,
        host_b_props,
        sample_source(true),
    )
    .expect("host_b valid");

    let cmp = host_a.compare_normalized(&host_b);
    assert!(!cmp.equivalent);
    assert!(cmp.profiles_match);
    assert!(!cmp.claims_pixel_identity);
    let names: Vec<&str> = cmp
        .differences
        .iter()
        .map(|d| d.property.as_str())
        .collect();
    assert_eq!(names, vec!["alpha_extra", "cell_order", "embedded_ref"]);
    assert_eq!(cmp.differences[0].left, None);
    assert_eq!(cmp.differences[0].right, Some(PropertyOutcome::Unknown));
    assert_eq!(cmp.differences[1].left, Some(PropertyOutcome::Preserved));
    assert_eq!(cmp.differences[1].right, Some(PropertyOutcome::Lost));
    assert_eq!(cmp.differences[2].left, Some(PropertyOutcome::Unsupported));
    assert_eq!(cmp.differences[2].right, None);
}

#[test]
fn offline_replay_traces_result_case_sensitivity_and_empty_bytes_digest_binding() {
    let empty_rec = build_record(b"", b"", 0, true);
    assert_eq!(empty_rec.validate(), Ok(()));
    let empty_hash = digest_hex(b"");
    assert_eq!(empty_hash.len(), 64);
    assert!(empty_rec.traces_result(&empty_hash));
    assert!(!empty_rec.traces_result(&empty_hash.to_ascii_uppercase()));
    assert!(!empty_rec.traces_result(""));

    let distinct = build_record(b"original-only", b"result-only", 42, true);
    assert!(distinct.traces_result(&digest_hex(b"result-only")));
    assert!(!distinct.traces_result(&digest_hex(b"original-only")));
}

#[test]
fn offline_replay_serde_round_trip_preserves_canonical_validation_and_negative_unix_clock_skew() {
    // Pre-epoch / negative unix timestamps (clock skew) must serialize and validate deterministically.
    let skewed = build_record(b"skew-orig", b"skew-dest", -86_400, true);
    assert_eq!(skewed.validate(), Ok(()));

    let encoded = serde_json::to_vec(&skewed).expect("encode skewed record");
    let decoded: MigrationRecord = serde_json::from_slice(&encoded).expect("decode skewed record");
    assert_eq!(decoded, skewed);
    assert_eq!(decoded.validate(), Ok(()));
    assert_eq!(decoded.converted_at_unix, -86_400);

    // Property sorting established by MigrationRecord::new survives serde round-trip.
    let prop_names: Vec<&str> = decoded.properties.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        prop_names,
        vec!["cell_order", "date_timezone", "embedded_ref"]
    );
}
