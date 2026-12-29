#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{ArchiveMember, Reason, project};
use serde_json::{Map, Value, json};

const CID: &str =
    "content/raw-blake3-256.3333333333333333333333333333333333333333333333333333333333333333";

fn fields_with(locator: &str, member: &Value) -> Map<String, Value> {
    let Value::Object(m) = json!({
        "content_id": CID,
        "locator": locator,
        "namespace": "atlas",
        "tenant_scope": "tenant:1",
        "observed_at": 100,
        "access_class": "scope",
        "signer": "ingest",
        "archive_member": member,
    }) else {
        unreachable!()
    };
    m
}

#[test]
fn r2_archive_member_extends_display_path_and_serializes_to_json() {
    let f = fields_with(
        "r2/acct/archives/2026.tar",
        &json!({"path": "docs/readme.md", "offset": 1024, "length": 512}),
    );
    let proj = project(&json!({"schema_version": 1, "fields": f}));
    assert!(proj.projectable);
    assert_eq!(proj.reports, [] as [id_core::vfs_location::Report; 0]);
    let view = proj.view.unwrap();
    assert_eq!(
        view.display_path.as_deref(),
        Some("/2026.tar!/docs/readme.md")
    );
    assert_eq!(view.filename.as_deref(), Some("readme.md"));
    let expected = ArchiveMember {
        path: "docs/readme.md".to_owned(),
        offset: 1024,
        length: 512,
    };
    assert_eq!(view.archive_member.as_ref(), Some(&expected));
    assert_eq!(
        expected.to_json(),
        json!({"path": "docs/readme.md", "offset": 1024, "length": 512})
    );
}

#[test]
fn invalid_archive_member_shapes_relocate_with_expected_reasons() {
    let unconvertible_cases = [
        json!({"path": "/abs.txt", "offset": 0, "length": 1}),
        json!({"path": "", "offset": 0, "length": 1}),
        json!({"path": "a\nb.txt", "offset": 0, "length": 1}),
        json!({"path": "a.txt", "offset": 0, "length": 1, "extra": true}),
    ];
    for bad in unconvertible_cases {
        let f = fields_with("laptop/h1/archive.tar", &bad);
        let proj = project(&json!({"schema_version": 1, "fields": f}));
        assert!(proj.projectable);
        assert_eq!(proj.reports[0].path, "archive_member");
        assert_eq!(proj.reports[0].reason, Reason::Unconvertible);
    }

    let f_non_obj = fields_with("laptop/h1/archive.tar", &json!("not-an-object"));
    let proj_non_obj = project(&json!({"schema_version": 1, "fields": f_non_obj}));
    assert!(proj_non_obj.projectable);
    assert_eq!(proj_non_obj.reports[0].path, "archive_member");
    assert_eq!(proj_non_obj.reports[0].reason, Reason::TypeMismatch);
}
