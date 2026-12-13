//! DRA claim lint tests (issue #24738). Oracle: the
//! Kubernetes Dynamic Resource Allocation contract — pod
//! templates source device claims from a
//! ResourceClaimTemplate (the durable, controller-owned
//! form), not from a standalone ResourceClaim by name, and a
//! referenced template must exist in the render. The
//! workload's service account needs read-only DeviceClass
//! access, carried in the lint's documented RBAC output.

use idp_provider::dra_claims::{Finding, Problem, REQUIRED_DEVICECLASS_RBAC, evaluate};
use serde_json::json;

fn template(name: &str) -> serde_json::Value {
    json!({
        "apiVersion": "resource.k8s.io/v1",
        "kind": "ResourceClaimTemplate",
        "metadata": {"name": name, "namespace": "gpu"},
        "spec": {"spec": {"devices": {"requests": [{"name": "gpu", "deviceClassName": "gpu.nvidia.com"}]}}},
    })
}

fn deployment(name: &str, resource_claims: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": {"name": name, "namespace": "gpu"},
        "spec": {"template": {"spec": {
            "containers": [],
            "resourceClaims": resource_claims,
        }}},
    })
}

#[test]
fn template_sourced_claim_with_template_present_passes() {
    let render = json!({"items": [
        template("gpu-claim"),
        deployment("train", json!([
            {"name": "gpu", "source": {"resourceClaimTemplateName": "gpu-claim"}},
        ])),
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn standalone_claim_reference_is_flagged() {
    let render = json!([deployment(
        "train",
        json!([{"name": "gpu", "source": {"resourceClaimName": "shared-gpu-claim"}}]),
    )]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            namespace: "gpu".to_string(),
            name: "train".to_string(),
            kind: "Deployment".to_string(),
            problems: vec![Problem::StandaloneClaimReference(
                "shared-gpu-claim".to_string()
            )],
        }]
    );
}

#[test]
fn referenced_template_missing_from_the_render_is_flagged() {
    let render = json!([deployment(
        "train",
        json!([{"name": "gpu", "source": {"resourceClaimTemplateName": "ghost"}}]),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::MissingClaimTemplate("ghost".to_string())]
    );
}

#[test]
fn pod_and_cronjob_pod_templates_are_linted() {
    let pod = json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": {"name": "one-shot", "namespace": "gpu"},
        "spec": {"containers": [], "resourceClaims": [
            {"name": "gpu", "source": {"resourceClaimName": "loose"}},
        ]},
    });
    let cronjob = json!({
        "apiVersion": "batch/v1",
        "kind": "CronJob",
        "metadata": {"name": "nightly", "namespace": "gpu"},
        "spec": {"jobTemplate": {"spec": {"template": {"spec": {
            "containers": [], "restartPolicy": "Never", "resourceClaims": [
                {"name": "gpu", "source": {"resourceClaimName": "loose"}},
            ],
        }}}}},
    });
    let render = json!([pod, cronjob]);
    let kinds: Vec<String> = evaluate(&render).into_iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec!["CronJob".to_string(), "Pod".to_string()]);
}

#[test]
fn workloads_without_claims_and_other_documents_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c", "namespace": "gpu"}},
        deployment("plain", json!([])),
        template("gpu-claim"),
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}

#[test]
fn documented_deviceclass_rbac_is_read_only() {
    assert_eq!(REQUIRED_DEVICECLASS_RBAC.len(), 1);
    let (group, resource, verbs) = REQUIRED_DEVICECLASS_RBAC[0];
    assert_eq!(group, "resource.k8s.io");
    assert_eq!(resource, "deviceclasses");
    assert_eq!(verbs, ["get", "list", "watch"]);
}
