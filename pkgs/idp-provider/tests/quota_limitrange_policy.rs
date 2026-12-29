//! ResourceQuota ⇒ LimitRange policy tests (issue #24980).
//! Oracle: the Kubernetes ResourceQuota/LimitRange contract —
//! a namespace with a compute ResourceQuota rejects pods whose
//! containers lack requests/limits, and a LimitRange's
//! Container `default` + `defaultRequest` values are what
//! supply them automatically; a quota'd namespace without one
//! is a policy violation.

use idp_provider::quota_limitrange::{Violation, evaluate};
use serde_json::json;

fn quota(namespace: &str, name: &str, hard: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "v1",
        "kind": "ResourceQuota",
        "metadata": {"name": name, "namespace": namespace},
        "spec": {"hard": hard},
    })
}

fn limitrange(namespace: &str, limits: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "v1",
        "kind": "LimitRange",
        "metadata": {"name": "defaults", "namespace": namespace},
        "spec": {"limits": limits},
    })
}

fn complete_limitrange(namespace: &str) -> serde_json::Value {
    limitrange(
        namespace,
        json!([{
            "type": "Container",
            "default": {"cpu": "500m", "memory": "256Mi"},
            "defaultRequest": {"cpu": "100m", "memory": "128Mi"},
        }]),
    )
}

#[test]
fn quota_with_complete_limitrange_passes() {
    let render = json!({"items": [
        quota("apps", "compute", json!({"requests.cpu": "10", "requests.memory": "32Gi"})),
        complete_limitrange("apps"),
    ]});
    assert_eq!(evaluate(&render), Vec::<Violation>::new());
}

#[test]
fn quota_without_any_limitrange_is_a_violation() {
    let render = json!([quota(
        "apps",
        "compute",
        json!({"limits.cpu": "20", "limits.memory": "64Gi"})
    ),]);
    assert_eq!(
        evaluate(&render),
        vec![Violation {
            namespace: "apps".to_string(),
            quota: "compute".to_string(),
            missing: vec!["limitrange"],
        }]
    );
}

#[test]
fn limitrange_missing_default_request_is_a_violation() {
    let render = json!({"items": [
        quota("apps", "compute", json!({"cpu": "10", "memory": "32Gi"})),
        limitrange("apps", json!([{
            "type": "Container",
            "default": {"cpu": "500m", "memory": "256Mi"},
        }])),
    ]});
    assert_eq!(
        evaluate(&render),
        vec![Violation {
            namespace: "apps".to_string(),
            quota: "compute".to_string(),
            missing: vec!["defaultrequest.cpu", "defaultrequest.memory"],
        }]
    );
}

#[test]
fn limitrange_missing_one_value_names_that_piece() {
    let render = json!({"items": [
        quota("apps", "compute", json!({"requests.memory": "32Gi"})),
        limitrange("apps", json!([{
            "type": "Container",
            "default": {"cpu": "500m"},
            "defaultRequest": {"cpu": "100m", "memory": "128Mi"},
        }])),
    ]});
    let violations = evaluate(&render);
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].missing, vec!["default.memory"]);
}

#[test]
fn non_compute_quota_needs_no_limitrange() {
    // Object-count quotas do not force per-container values.
    let render = json!({"items": [
        quota("apps", "objects", json!({"pods": "50", "services": "20", "secrets": "100"})),
    ]});
    assert_eq!(evaluate(&render), Vec::<Violation>::new());
}

#[test]
fn limitrange_in_another_namespace_does_not_cover() {
    let render = json!({"items": [
        quota("apps", "compute", json!({"requests.cpu": "10"})),
        complete_limitrange("other"),
    ]});
    let violations = evaluate(&render);
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].namespace, "apps");
    assert_eq!(violations[0].missing, vec!["limitrange"]);
}

#[test]
fn non_container_limitrange_items_do_not_count() {
    // A Pod-type entry sets pod-level bounds, not the container
    // defaults admission relies on.
    let render = json!({"items": [
        quota("apps", "compute", json!({"requests.cpu": "10", "requests.memory": "8Gi"})),
        limitrange("apps", json!([{
            "type": "Pod",
            "default": {"cpu": "2", "memory": "2Gi"},
            "defaultRequest": {"cpu": "1", "memory": "1Gi"},
        }])),
    ]});
    let violations = evaluate(&render);
    assert_eq!(violations.len(), 1);
    assert_eq!(
        violations[0].missing,
        vec![
            "default.cpu",
            "default.memory",
            "defaultrequest.cpu",
            "defaultrequest.memory"
        ]
    );
}

#[test]
fn untyped_item_counts_as_container_and_numbers_count_as_values() {
    // `type` absent defaults to Container; numeric resource
    // values are as good as quantity strings.
    let render = json!({"items": [
        quota("apps", "compute", json!({"cpu": 10, "memory": "32Gi"})),
        limitrange("apps", json!([{
            "default": {"cpu": 1, "memory": "256Mi"},
            "defaultRequest": {"cpu": 0.5, "memory": "128Mi"},
        }])),
    ]});
    assert_eq!(evaluate(&render), Vec::<Violation>::new());
}

#[test]
fn single_document_and_empty_renders() {
    // A lone quota document (no list wrapper) still evaluates.
    let single = quota("solo", "compute", json!({"memory": "8Gi"}));
    assert_eq!(evaluate(&single).len(), 1);
    // Nothing rendered → nothing violated.
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Violation>::new());
    assert_eq!(evaluate(&json!([])), Vec::<Violation>::new());
}
