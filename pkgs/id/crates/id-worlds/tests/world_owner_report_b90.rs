#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_owner_report::{
    Measured, OWNER_REPORT_SCHEMA_VERSION, ReportLimits, UnavailableReason,
};

#[test]
fn owner_report_schema_version_and_limits_defaults() {
    assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
    let limits = ReportLimits::default();
    assert!(limits.max_line_bytes > 0);
    assert!(limits.max_participants > 0);
    assert!(limits.sample_limit > 0);
}

#[test]
fn unavailable_reasons_have_non_empty_descriptions() {
    let reasons = [
        UnavailableReason::JoinTimeNotRecorded,
        UnavailableReason::RevokeTimeNotRecorded,
        UnavailableReason::NoJoins,
        UnavailableReason::LiveStateNotProvided,
        UnavailableReason::ProgramRunsNotRecorded,
        UnavailableReason::StorageNotMeasured,
    ];
    for reason in reasons {
        assert!(!reason.describe().trim().is_empty());
    }
}

#[test]
fn measured_known_and_unavailable_serialize_expected_json_shape() {
    let known: Measured<u64> = Measured::Known(42);
    assert_eq!(known.value(), Some(&42));
    assert_eq!(known.reason(), None);
    let known_json: serde_json::Value = serde_json::to_value(&known).unwrap();
    assert_eq!(known_json["value"], 42);

    let missing: Measured<u64> = Measured::Unavailable(UnavailableReason::StorageNotMeasured);
    assert_eq!(missing.value(), None);
    assert_eq!(
        missing.reason(),
        Some(UnavailableReason::StorageNotMeasured)
    );
    let missing_json: serde_json::Value = serde_json::to_value(&missing).unwrap();
    assert!(missing_json["value"].is_null());
    assert!(missing_json["reason"].is_string());
}
