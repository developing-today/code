#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use id_worlds::world_owner_report::{
    Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError, ReportLimits, ReportRequest,
    ReportWindow, UnavailableReason, check_schema_version, project,
};
use serde_json::json;

#[test]
fn schema_version_and_measured_helpers() {
    assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
    assert_eq!(
        check_schema_version(&json!({ "schema_version": 1 })),
        Ok(1)
    );
    assert_eq!(
        check_schema_version(&json!({ "schema_version": 99 })),
        Err(Some(99))
    );
    assert_eq!(check_schema_version(&json!({})), Err(None));

    let known = Measured::Known(7u64);
    assert_eq!(known.value(), Some(&7));
    assert_eq!(known.reason(), None);

    let unavail: Measured<u64> = Measured::Unavailable(UnavailableReason::NoJoins);
    assert_eq!(unavail.value(), None);
    assert_eq!(unavail.reason(), Some(UnavailableReason::NoJoins));
    assert!(!UnavailableReason::NoJoins.describe().is_empty());
}

#[test]
fn project_rejects_inverted_window_and_projects_empty_journal() {
    let bad_window = ReportRequest {
        world_id: "lobby".to_owned(),
        generated_at_unix_ms: 2_000,
        window: ReportWindow {
            from_unix_ms: 2_000,
            to_unix_ms: 1_000,
        },
        limits: ReportLimits::default(),
    };
    let err = project(Cursor::new(Vec::<u8>::new()), &bad_window, None).unwrap_err();
    assert!(matches!(err, OwnerReportError::InvalidWindow));

    let ok_window = ReportRequest {
        world_id: "lobby".to_owned(),
        generated_at_unix_ms: 2_000,
        window: ReportWindow {
            from_unix_ms: 1_000,
            to_unix_ms: 2_000,
        },
        limits: ReportLimits::default(),
    };
    let report = project(Cursor::new(Vec::<u8>::new()), &ok_window, None).unwrap();
    assert_eq!(report.journal.entries, 0);
    assert_eq!(report.journal.header_version, None);
}
