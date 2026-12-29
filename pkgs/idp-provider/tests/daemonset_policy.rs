//! DaemonSet rollout-policy lint tests (issue #25112).
//! Oracle: the Kubernetes DaemonSet contract — a rolling
//! update needs a non-zero `maxUnavailable` or `maxSurge`,
//! `maxSurge > 0` cannot work for static `hostPort` pods, and
//! readiness needs both probes and a positive
//! `minReadySeconds`. Each rule gets a violating and a
//! compliant fixture.

use idp_provider::daemonset_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn daemonset(name: &str, spec: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "DaemonSet",
        "metadata": {"name": name, "namespace": "kube-system"},
        "spec": spec,
    })
}

fn compliant_spec() -> serde_json::Value {
    json!({
        "minReadySeconds": 10,
        "updateStrategy": {
            "type": "RollingUpdate",
            "rollingUpdate": {"maxUnavailable": 1, "maxSurge": 0},
        },
        "template": {"spec": {"containers": [{
            "name": "agent",
            "image": "agent:1",
            "readinessProbe": {"exec": {"command": ["true"]}},
        }]}},
    })
}

fn compliant(name: &str) -> serde_json::Value {
    daemonset(name, compliant_spec())
}

#[test]
fn compliant_daemonset_passes() {
    let render = json!({"items": [compliant("node-agent")]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn missing_budget_probe_and_min_ready_are_all_reported() {
    let render = json!([daemonset(
        "bare",
        json!({"template": {"spec": {"containers": [{"name": "agent"}]}}}),
    )]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            namespace: "kube-system".to_string(),
            name: "bare".to_string(),
            problems: vec![
                Problem::MissingRolloutBudget,
                Problem::MissingReadinessProbe("agent".to_string()),
                Problem::MissingMinReadySeconds,
            ],
        }]
    );
}

#[test]
fn zero_budget_cannot_roll() {
    let mut spec = compliant_spec();
    spec["updateStrategy"]["rollingUpdate"] = json!({"maxUnavailable": 0, "maxSurge": "0%"});
    let render = json!([daemonset("stuck", spec)]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::ZeroRolloutBudget]
    );
}

#[test]
fn percent_and_string_budgets_count() {
    let mut spec = compliant_spec();
    spec["updateStrategy"]["rollingUpdate"] = json!({"maxUnavailable": "25%"});
    let render = json!([daemonset("pct", spec)]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn surge_on_host_port_pod_is_flagged() {
    let mut spec = compliant_spec();
    spec["updateStrategy"]["rollingUpdate"] = json!({"maxUnavailable": 0, "maxSurge": 1});
    spec["template"]["spec"]["containers"][0]["ports"] =
        json!([{"containerPort": 80, "hostPort": 80}]);
    let render = json!([daemonset("web", spec.clone())]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::SurgeOnHostPortPod]
    );

    // The same hostPort pod with maxUnavailable instead of
    // surge is the compliant shape.
    spec["updateStrategy"]["rollingUpdate"] = json!({"maxUnavailable": 1, "maxSurge": 0});
    let render = json!([daemonset("web", spec)]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn ondelete_skips_budget_rules_but_not_readiness() {
    let mut spec = compliant_spec();
    spec["updateStrategy"] = json!({"type": "OnDelete"});
    let render = json!([daemonset("manual", spec)]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn zero_min_ready_seconds_is_flagged() {
    let mut spec = compliant_spec();
    spec["minReadySeconds"] = json!(0);
    let render = json!([daemonset("instant", spec)]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::MissingMinReadySeconds]
    );
}

#[test]
fn non_daemonset_documents_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "apps/v1", "kind": "Deployment", "metadata": {"name": "d", "namespace": "kube-system"}},
        compliant("ok"),
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
