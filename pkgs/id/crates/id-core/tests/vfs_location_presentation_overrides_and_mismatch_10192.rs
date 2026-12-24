#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{Reason, project};
use serde_json::{Map, Value, json};

const CID: &str =
    "content/raw-blake3-256.2222222222222222222222222222222222222222222222222222222222222222";

fn base_fields() -> Map<String, Value> {
    let Value::Object(m) = json!({
        "content_id": CID,
        "locator": "laptop/workstation-7/var/data/report.pdf",
        "namespace": "atlas",
        "tenant_scope": "tenant:eng",
        "observed_at": 42,
        "access_class": "scope",
        "signer": "ingest",
    }) else {
        unreachable!()
    };
    m
}

#[test]
fn matching_host_and_filename_produce_zero_reports() {
    let mut f = base_fields();
    f.insert("host".to_owned(), json!("workstation-7"));
    f.insert("filename".to_owned(), json!("report.pdf"));
    f.insert("produced_by".to_owned(), json!("scanner-v1"));
    let proj = project(&json!({"schema_version": 1, "fields": f}));
    assert!(proj.projectable);
    assert_eq!(proj.reports, [] as [id_core::vfs_location::Report; 0]);
    let view = proj.view.unwrap();
    assert_eq!(view.host.as_deref(), Some("workstation-7"));
    assert_eq!(view.filename.as_deref(), Some("report.pdf"));
    assert_eq!(view.produced_by.as_deref(), Some("scanner-v1"));
}

#[test]
fn disagreeing_host_filename_and_bad_display_path_relocate_without_blocking() {
    let mut f = base_fields();
    f.insert("host".to_owned(), json!("spoofed-host"));
    f.insert("filename".to_owned(), json!("spoofed.exe"));
    f.insert("display_path".to_owned(), json!("relative/not-abs.pdf"));
    f.insert("produced_by".to_owned(), json!(999));

    let proj = project(&json!({"schema_version": 1, "fields": f}));
    assert!(proj.projectable);

    let view = proj.view.as_ref().unwrap();
    assert_eq!(view.host.as_deref(), Some("workstation-7"));
    assert_eq!(view.display_path.as_deref(), Some("/var/data/report.pdf"));
    assert_eq!(view.filename.as_deref(), Some("report.pdf"));
    assert_eq!(view.produced_by, None);

    let pairs: Vec<(&str, Reason)> = proj
        .reports
        .iter()
        .map(|r| (r.path.as_str(), r.reason))
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("produced_by", Reason::TypeMismatch),
            ("display_path", Reason::TypeMismatch),
            ("host", Reason::Unconvertible),
            ("filename", Reason::Unconvertible),
        ]
    );
}

#[test]
fn display_path_containing_member_separator_is_relocated() {
    let mut f = base_fields();
    f.insert("display_path".to_owned(), json!("/a.tar!/b.txt"));
    let proj = project(&json!({"schema_version": 1, "fields": f}));
    assert!(proj.projectable);
    assert_eq!(proj.reports.len(), 1);
    assert_eq!(proj.reports[0].path, "display_path");
    assert_eq!(proj.reports[0].reason, Reason::TypeMismatch);
}
