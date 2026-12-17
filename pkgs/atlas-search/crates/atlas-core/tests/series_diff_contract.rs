#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::series_diff::{
    VERSION_FIELDS, archive_report, parse_archived_answer, report_from_archive, report_text,
};
use serde_json::json;

#[test]
fn series_diff_constants_and_empty_archive_reports() {
    assert_eq!(VERSION_FIELDS.len(), 5);
    assert!(parse_archived_answer(&json!({})).is_none());

    let empty_report = archive_report(&[]);
    assert!(empty_report.is_object());

    let from_json = report_from_archive(&[]);
    assert!(from_json.is_object());

    let text = report_text(&[]);
    assert!(!text.is_empty());
}
