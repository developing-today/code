#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{artifact_id, canonical_json, project};
use serde_json::json;

const CID: &str =
    "content/raw-blake3-256.5555555555555555555555555555555555555555555555555555555555555555";

#[test]
fn canonical_json_and_artifact_id_are_invariant_to_key_order() {
    let a = json!({"z": 1, "a": {"d": true, "b": [3, 2, 1]}});
    let b = json!({"a": {"b": [3, 2, 1], "d": true}, "z": 1});
    assert_eq!(canonical_json(&a), canonical_json(&b));

    let id_a = artifact_id(&a);
    let id_b = artifact_id(&b);
    assert_eq!(id_a, id_b);
    assert!(id_a.starts_with("sha256:"));
    assert_eq!(id_a.len(), "sha256:".len() + 64);
}

#[test]
fn view_to_json_reports_json_and_identity_reflect_locator_changes() {
    let rec1 = json!({
        "schema_version": 1,
        "fields": {
            "content_id": CID,
            "locator": "laptop/h1/old/path.txt",
            "namespace": "atlas",
            "tenant_scope": "t1",
            "observed_at": 500,
            "access_class": "public",
            "signer": "s1",
            "extra_hint": "kept"
        }
    });
    let rec2 = json!({
        "schema_version": 1,
        "fields": {
            "content_id": CID,
            "locator": "laptop/h1/new/path.txt",
            "namespace": "atlas",
            "tenant_scope": "t1",
            "observed_at": 500,
            "access_class": "public",
            "signer": "s1"
        }
    });

    let p1 = project(&rec1);
    let p2 = project(&rec2);
    assert!(p1.projectable && p2.projectable);
    assert_ne!(p1.identity().unwrap(), p2.identity().unwrap());

    let view_json = p1.view.as_ref().unwrap().to_json();
    assert_eq!(view_json.get("locator_type"), Some(&json!("laptop")));
    assert_eq!(view_json.get("access_class"), Some(&json!("public")));
    assert_eq!(view_json.get("filename"), Some(&json!("path.txt")));

    assert_eq!(
        p1.reports_json(),
        json!([{"path": "extra_hint", "reason": "unknown-field"}])
    );
}
