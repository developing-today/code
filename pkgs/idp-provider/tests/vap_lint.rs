//! ValidatingAdmissionPolicy migration audit tests
//! (issue #25177). Oracle: the Kubernetes admission
//! contract — stateless validation webhooks (sideEffects
//! None/NoneOnDryRun, CREATE/UPDATE rules only) belong
//! in-process as CEL ValidatingAdmissionPolicy, and a
//! binding's staged rollout must include Warn and Audit
//! before Deny.

use idp_provider::vap_lint::{evaluate, Finding, Problem};
use serde_json::json;

fn webhook_config(webhooks: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingWebhookConfiguration",
        "metadata": {"name": "validators"},
        "webhooks": webhooks,
    })
}

fn stateless_webhook(name: &str) -> serde_json::Value {
    json!({
        "name": name,
        "sideEffects": "None",
        "failurePolicy": "Fail",
        "rules": [{
            "apiGroups": [""],
            "apiVersions": ["v1"],
            "operations": ["CREATE", "UPDATE"],
            "resources": ["pods"],
        }],
        "clientConfig": {"service": {"name": "validator", "namespace": "system"}},
    })
}

fn policy(name: &str) -> serde_json::Value {
    json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingAdmissionPolicy",
        "metadata": {"name": name},
        "spec": {
            "failurePolicy": "Fail",
            "validations": [{"expression": "object.spec.replicas >= 1"}],
        },
    })
}

fn binding(name: &str, policy: &str, actions: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingAdmissionPolicyBinding",
        "metadata": {"name": name},
        "spec": {"policyName": policy, "validationActions": actions},
    })
}

#[test]
fn stateless_validation_webhook_is_a_migration_candidate() {
    let render = json!([webhook_config(json!([stateless_webhook("pods.example.com")]))]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "ValidatingWebhookConfiguration".to_string(),
            name: "validators".to_string(),
            problems: vec![Problem::StatelessValidationWebhook(
                "pods.example.com".to_string()
            )],
        }]
    );
}

#[test]
fn webhook_with_side_effects_or_mutating_operations_is_left_alone() {
    let mut with_effects = stateless_webhook("stateful.example.com");
    with_effects["sideEffects"] = json!("NoneOnDryRun");
    with_effects["rules"][0]["operations"] = json!(["CREATE", "DELETE"]);
    let mut unknown_effects = stateless_webhook("opaque.example.com");
    unknown_effects
        .as_object_mut()
        .unwrap()
        .remove("sideEffects");
    let render = json!([webhook_config(json!([with_effects, unknown_effects]))]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn staged_rollout_binding_passes() {
    let render = json!({
        "items": [
            policy("min-replicas"),
            binding("min-replicas-binding", "min-replicas", json!(["Warn", "Audit", "Deny"])),
        ]
    });
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn deny_only_binding_lacks_both_stages() {
    let render = json!([
        policy("min-replicas"),
        binding("b", "min-replicas", json!(["Deny"])),
    ]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "ValidatingAdmissionPolicyBinding".to_string(),
            name: "b".to_string(),
            problems: vec![
                Problem::BindingLacksWarn("b".to_string()),
                Problem::BindingLacksAudit("b".to_string()),
            ],
        }]
    );
}

#[test]
fn unbound_policy_and_dangling_binding_are_reported() {
    let render = json!([
        policy("orphan"),
        binding("dangling", "ghost", json!(["Warn", "Audit"])),
    ]);
    let findings = evaluate(&render);
    assert_eq!(findings.len(), 2);
    assert!(findings.contains(&Finding {
        kind: "ValidatingAdmissionPolicy".to_string(),
        name: "orphan".to_string(),
        problems: vec![Problem::PolicyWithoutBinding("orphan".to_string())],
    }));
    assert!(findings.contains(&Finding {
        kind: "ValidatingAdmissionPolicyBinding".to_string(),
        name: "dangling".to_string(),
        problems: vec![Problem::BindingReferencesUnknownPolicy(
            "ghost".to_string()
        )],
    }));
}

#[test]
fn unrelated_documents_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c"}},
        {"apiVersion": "apps/v1", "kind": "Deployment", "metadata": {"name": "d"}},
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
