#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{MAX_LABEL_BYTES, Reason, project};
use serde_json::{Map, Value, json};

fn base_fields() -> Map<String, Value> {
    let Value::Object(m) = json!({
        "content_id": "content/atlas-chunk-sha256-utf8.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "locator": "r2/acct/bkt/k.txt",
        "namespace": "atlas",
        "tenant_scope": "tenant:home",
        "observed_at": 123,
        "access_class": "public",
        "signer": "s1",
    }) else {
        unreachable!()
    };
    m
}

#[test]
fn accepts_both_content_id_profiles_and_rejects_malformed_content_ids() {
    let ok = project(&json!({"schema_version": 1, "fields": base_fields()}));
    assert!(ok.projectable);
    assert_eq!(ok.reports, [] as [id_core::vfs_location::Report; 0]);

    let bad_cids = [
        "content/raw-blake3-256.ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "content/raw-blake3-256.0123",
        "content/unknown-profile.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "blob/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ];
    for cid in bad_cids {
        let mut f = base_fields();
        f.insert("content_id".to_owned(), json!(cid));
        let proj = project(&json!({"schema_version": 1, "fields": f}));
        assert!(!proj.projectable, "cid={cid}");
        assert_eq!(proj.reports[0].path, "content_id");
        assert_eq!(proj.reports[0].reason, Reason::TypeMismatch);
        assert_eq!(proj.extras.unwrap().get("content_id"), Some(&json!(cid)));
    }
}

#[test]
fn label_bounds_and_control_characters_enforced_on_core_and_optional_fields() {
    let max_ok = "a".repeat(MAX_LABEL_BYTES);
    let too_long = "a".repeat(MAX_LABEL_BYTES + 1);

    let mut ok_fields = base_fields();
    ok_fields.insert("namespace".to_owned(), json!(max_ok));
    ok_fields.insert("occurrence_ref".to_owned(), json!("occ-1"));
    ok_fields.insert("source_version_ref".to_owned(), json!("ver-1"));
    let ok = project(&json!({"schema_version": 1, "fields": ok_fields}));
    assert!(ok.projectable);
    let view = ok.view.unwrap();
    assert_eq!(view.occurrence_ref.as_deref(), Some("occ-1"));
    assert_eq!(view.source_version_ref.as_deref(), Some("ver-1"));

    for bad in [
        "   ",
        "bad\u{0007}bell",
        "bad\u{007f}del",
        too_long.as_str(),
    ] {
        let mut f = base_fields();
        f.insert("tenant_scope".to_owned(), json!(bad));
        let proj = project(&json!({"schema_version": 1, "fields": f}));
        assert!(!proj.projectable);
        assert_eq!(proj.reports[0].path, "tenant_scope");
        assert_eq!(proj.reports[0].reason, Reason::TypeMismatch);
    }

    let mut bad_opt = base_fields();
    bad_opt.insert("occurrence_ref".to_owned(), json!("   "));
    let proj_opt = project(&json!({"schema_version": 1, "fields": bad_opt}));
    assert!(proj_opt.projectable);
    assert_eq!(proj_opt.reports[0].path, "occurrence_ref");
    assert_eq!(proj_opt.reports[0].reason, Reason::TypeMismatch);
}
