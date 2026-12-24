//! ownerReferences / finalizer hygiene lint tests
//! (issue #25092). Oracle: the Kubernetes garbage
//! collection contract — owners must be same-namespace,
//! stateful dependents require blockOwnerDeletion, and
//! foreground deletion requires its finalizer.

use idp_provider::owner_ref_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn dependent(
    kind: &str,
    metadata_extra: serde_json::Value,
    owners: serde_json::Value,
) -> serde_json::Value {
    let mut metadata = json!({"name": "dep", "namespace": "prod", "ownerReferences": owners});
    if let (Some(m), Some(e)) = (metadata.as_object_mut(), metadata_extra.as_object()) {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    json!({"apiVersion": "apps/v1", "kind": kind, "metadata": metadata})
}

fn owner(name: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut o = json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "name": name, "uid": "uid-1",
    });
    if let (Some(m), Some(e)) = (o.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    o
}

#[test]
fn compliant_references_pass() {
    let render = json!([dependent(
        "StatefulSet",
        json!({}),
        json!([owner("parent", json!({"blockOwnerDeletion": true}))]),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn cross_namespace_owner_is_flagged() {
    let render = json!([dependent(
        "ConfigMap",
        json!({}),
        json!([owner("parent", json!({"namespace": "other"}))]),
    )]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "ConfigMap".to_string(),
            namespace: "prod".to_string(),
            name: "dep".to_string(),
            problems: vec![Problem::CrossNamespaceOwnerReference("parent".to_string())],
        }]
    );
    // Same-namespace and namespace-less (cluster-scoped)
    // owners are legal shapes.
    let ok = json!([dependent(
        "ConfigMap",
        json!({}),
        json!([
            owner("a", json!({"namespace": "prod"})),
            owner("b", json!({})),
        ]),
    )]);
    assert_eq!(evaluate(&ok), Vec::<Finding>::new());
}

#[test]
fn stateful_dependent_requires_block_owner_deletion() {
    for kind in ["StatefulSet", "PersistentVolumeClaim"] {
        let render = json!([dependent(
            kind,
            json!({}),
            json!([owner("parent", json!({}))])
        )]);
        let findings = evaluate(&render);
        assert_eq!(findings.len(), 1, "{kind} must be flagged");
        assert_eq!(
            findings[0].problems,
            vec![Problem::BlockOwnerDeletionNotSet("parent".to_string())]
        );
        // Explicit false is not set.
        let render = json!([dependent(
            kind,
            json!({}),
            json!([owner("parent", json!({"blockOwnerDeletion": false}))]),
        )]);
        assert_eq!(evaluate(&render).len(), 1, "{kind} false must be flagged");
    }
    // A non-stateful dependent does not carry the rule.
    let render = json!([dependent(
        "ConfigMap",
        json!({}),
        json!([owner("parent", json!({}))]),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn deleting_object_without_foreground_finalizer_is_flagged() {
    let render = json!([dependent(
        "Deployment",
        json!({"deletionTimestamp": "2026-12-13T00:00:00Z", "finalizers": ["other.io/keep"]}),
        json!([owner("parent", json!({}))]),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::MissingForegroundDeletionFinalizer]
    );
    let ok = json!([dependent(
        "Deployment",
        json!({
            "deletionTimestamp": "2026-12-13T00:00:00Z",
            "finalizers": ["foregroundDeletion"],
        }),
        json!([owner("parent", json!({}))]),
    )]);
    assert_eq!(evaluate(&ok), Vec::<Finding>::new());
    // Not deleting: no finalizer requirement.
    let alive = json!([dependent(
        "Deployment",
        json!({}),
        json!([owner("parent", json!({}))]),
    )]);
    assert_eq!(evaluate(&alive), Vec::<Finding>::new());
}

#[test]
fn documents_without_owner_references_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c", "namespace": "prod"}},
        {"apiVersion": "v1", "kind": "Secret", "metadata": {"name": "s", "ownerReferences": []}},
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
