//! ConfigMap subPath / immutable lint tests (issue
//! #25127). Oracle: the Kubernetes ConfigMap contract —
//! subPath mounts never receive ConfigMap updates after
//! pod start, and static config belongs in
//! `immutable: true` ConfigMaps.

use idp_provider::configmap_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn deployment(mounts: serde_json::Value, volumes: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": {"name": "web", "namespace": "prod"},
        "spec": {"template": {"spec": {
            "containers": [{"name": "app", "image": "app:1", "volumeMounts": mounts}],
            "volumes": volumes,
        }}},
    })
}

fn configmap_volume() -> serde_json::Value {
    json!([{"name": "cfg", "configMap": {"name": "web-config"}}])
}

#[test]
fn subpath_mount_of_configmap_volume_is_flagged() {
    let render = json!([deployment(
        json!([{"name": "cfg", "mountPath": "/etc/app/config.yaml", "subPath": "config.yaml"}]),
        configmap_volume(),
    )]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "Deployment".to_string(),
            namespace: "prod".to_string(),
            name: "web".to_string(),
            problems: vec![Problem::ConfigMapSubPathMount("cfg".to_string())],
        }]
    );
}

#[test]
fn whole_volume_configmap_mount_passes() {
    let render = json!([deployment(
        json!([{"name": "cfg", "mountPath": "/etc/app"}]),
        configmap_volume(),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn subpath_mount_of_non_configmap_volume_is_left_alone() {
    let render = json!([deployment(
        json!([{"name": "data", "mountPath": "/data/file", "subPath": "file"}]),
        json!([{"name": "data", "emptyDir": {}}]),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn subpath_expr_in_init_container_is_flagged() {
    let mut pod = deployment(json!([]), configmap_volume());
    pod["spec"]["template"]["spec"]["initContainers"] = json!([{
        "name": "init",
        "image": "app:1",
        "volumeMounts": [{"name": "cfg", "mountPath": "/seed", "subPathExpr": "$(FILE)"}],
    }]);
    let findings = evaluate(&json!([pod]));
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].problems,
        vec![Problem::ConfigMapSubPathMount("cfg".to_string())]
    );
}

#[test]
fn mutable_configmap_is_flagged_immutable_passes() {
    let mutable = json!({
        "apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": "settings", "namespace": "prod"},
        "data": {"k": "v"},
    });
    let immutable = json!({
        "apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": "settings-abc123", "namespace": "prod"},
        "immutable": true,
        "data": {"k": "v"},
    });
    assert_eq!(
        evaluate(&json!([mutable])),
        vec![Finding {
            kind: "ConfigMap".to_string(),
            namespace: "prod".to_string(),
            name: "settings".to_string(),
            problems: vec![Problem::ConfigMapNotImmutable("settings".to_string())],
        }]
    );
    assert_eq!(evaluate(&json!([immutable])), Vec::<Finding>::new());
    // Explicit immutable: false is still mutable.
    let explicit_false = json!({
        "apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": "settings"},
        "immutable": false,
    });
    assert_eq!(evaluate(&json!([explicit_false])).len(), 1);
}

#[test]
fn cronjob_pod_template_is_checked() {
    let cronjob = json!({
        "apiVersion": "batch/v1", "kind": "CronJob",
        "metadata": {"name": "job", "namespace": "batch"},
        "spec": {"jobTemplate": {"spec": {"template": {"spec": {
            "containers": [{"name": "run", "image": "app:1",
                "volumeMounts": [{"name": "cfg", "mountPath": "/c.yaml", "subPath": "c.yaml"}]}],
            "volumes": [{"name": "cfg", "configMap": {"name": "job-config"}}],
            "restartPolicy": "Never",
        }}}}},
    });
    let findings = evaluate(&json!([cronjob]));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].kind, "CronJob");
}

#[test]
fn empty_render_passes() {
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
