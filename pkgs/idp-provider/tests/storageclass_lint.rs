//! StorageClass lint tests (issue #25080). Oracle:
//! stateful storage binds with `WaitForFirstConsumer`,
//! carries an explicit `reclaimPolicy`, and allows
//! volume expansion from creation.

use idp_provider::storageclass_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn storage_class(extra: serde_json::Value) -> serde_json::Value {
    let mut doc = json!({
        "apiVersion": "storage.k8s.io/v1",
        "kind": "StorageClass",
        "metadata": {"name": "stateful"},
        "provisioner": "kubernetes.io/no-provisioner",
    });
    for (k, v) in extra.as_object().unwrap() {
        doc[k] = v.clone();
    }
    doc
}

fn compliant() -> serde_json::Value {
    storage_class(json!({
        "volumeBindingMode": "WaitForFirstConsumer",
        "reclaimPolicy": "Retain",
        "allowVolumeExpansion": true,
    }))
}

#[test]
fn compliant_storage_class_passes() {
    assert_eq!(evaluate(&json!([compliant()])), Vec::<Finding>::new());
}

#[test]
fn immediate_binding_is_flagged_with_its_value() {
    let mut doc = compliant();
    doc["volumeBindingMode"] = json!("Immediate");
    assert_eq!(
        evaluate(&json!([doc])),
        vec![Finding {
            kind: "StorageClass".to_string(),
            name: "stateful".to_string(),
            problems: vec![Problem::BindingModeNotWaitForFirstConsumer(
                "Immediate".to_string()
            )],
        }]
    );
}

#[test]
fn absent_binding_mode_defaults_to_immediate_and_is_flagged() {
    let doc = storage_class(json!({
        "reclaimPolicy": "Retain",
        "allowVolumeExpansion": true,
    }));
    assert_eq!(
        evaluate(&json!([doc]))[0].problems,
        vec![Problem::BindingModeNotWaitForFirstConsumer(String::new())]
    );
}

#[test]
fn missing_reclaim_policy_is_flagged_explicit_delete_passes() {
    let missing = storage_class(json!({
        "volumeBindingMode": "WaitForFirstConsumer",
        "allowVolumeExpansion": true,
    }));
    assert_eq!(
        evaluate(&json!([missing]))[0].problems,
        vec![Problem::MissingReclaimPolicy]
    );
    // An explicit Delete is a reviewed choice and is
    // not the lint's business.
    let mut explicit = compliant();
    explicit["reclaimPolicy"] = json!("Delete");
    assert_eq!(evaluate(&json!([explicit])), Vec::<Finding>::new());
}

#[test]
fn expansion_must_be_enabled_at_creation() {
    let mut explicit_false = compliant();
    explicit_false["allowVolumeExpansion"] = json!(false);
    assert_eq!(
        evaluate(&json!([explicit_false]))[0].problems,
        vec![Problem::ExpansionNotAllowed(false)]
    );
    let absent = storage_class(json!({
        "volumeBindingMode": "WaitForFirstConsumer",
        "reclaimPolicy": "Retain",
    }));
    assert_eq!(
        evaluate(&json!([absent]))[0].problems,
        vec![Problem::ExpansionNotAllowed(false)]
    );
}

#[test]
fn bare_class_reports_all_three_problems_in_field_order() {
    let bare = storage_class(json!({}));
    assert_eq!(
        evaluate(&json!([bare]))[0].problems,
        vec![
            Problem::BindingModeNotWaitForFirstConsumer(String::new()),
            Problem::MissingReclaimPolicy,
            Problem::ExpansionNotAllowed(false),
        ]
    );
}

#[test]
fn non_storageclass_documents_are_ignored() {
    let render = json!([
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c"}},
        compliant(),
    ]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
