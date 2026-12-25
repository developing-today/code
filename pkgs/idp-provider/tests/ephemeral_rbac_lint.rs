//! Ephemeral-containers RBAC audit tests (issue
//! #25203). Oracle: patch/update on
//! `pods/ephemeralcontainers` is pod-exec-equivalent and
//! belongs to named break-glass roles only, with no
//! wildcard grants.

use idp_provider::ephemeral_rbac_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn role(name: &str, rules: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "ClusterRole",
        "metadata": {"name": name},
        "rules": rules,
    })
}

fn guarded_rule(verbs: serde_json::Value) -> serde_json::Value {
    json!([{
        "apiGroups": [""],
        "resources": ["pods/ephemeralcontainers"],
        "verbs": verbs,
    }])
}

#[test]
fn break_glass_role_with_exact_grant_passes() {
    let render = json!([role(
        "sre-break-glass-debug",
        guarded_rule(json!(["get", "patch", "update"])),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn general_role_grant_is_flagged() {
    let render = json!([role("developer", guarded_rule(json!(["patch", "update"])),)]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "ClusterRole".to_string(),
            namespace: String::new(),
            name: "developer".to_string(),
            problems: vec![Problem::GrantOutsideBreakGlassRole(vec![
                "patch".to_string(),
                "update".to_string(),
            ])],
        }]
    );
}

#[test]
fn read_only_access_is_not_a_mutation_grant() {
    let render = json!([role(
        "viewer",
        guarded_rule(json!(["get", "list", "watch"])),
    )]);
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn wildcard_verb_is_flagged_even_on_break_glass() {
    let render = json!([role("sre-break-glass-debug", guarded_rule(json!(["*"])),)]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            kind: "ClusterRole".to_string(),
            namespace: String::new(),
            name: "sre-break-glass-debug".to_string(),
            problems: vec![Problem::WildcardVerbGrant(
                "sre-break-glass-debug".to_string()
            )],
        }]
    );
}

#[test]
fn wildcard_resource_reach_is_flagged() {
    let render = json!([role(
        "platform-admin",
        json!([{
            "apiGroups": [""],
            "resources": ["pods/*"],
            "verbs": ["update"],
        }]),
    )]);
    let findings = evaluate(&render);
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].problems,
        vec![
            Problem::WildcardResourceGrant("platform-admin".to_string()),
            Problem::GrantOutsideBreakGlassRole(vec!["update".to_string()]),
        ]
    );
}

#[test]
fn namespaced_role_and_other_groups_are_handled() {
    let namespaced = json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "Role",
        "metadata": {"name": "deployer", "namespace": "prod"},
        "rules": [{
            "apiGroups": [""],
            "resources": ["pods/ephemeralcontainers"],
            "verbs": ["patch"],
        }],
    });
    // A rule in a non-core API group cannot reach the
    // core subresource and is left alone.
    let other_group = role(
        "deployer",
        json!([{
            "apiGroups": ["apps"],
            "resources": ["pods/ephemeralcontainers"],
            "verbs": ["patch"],
        }]),
    );
    let findings = evaluate(&json!([namespaced, other_group]));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].kind, "Role");
    assert_eq!(findings[0].namespace, "prod");
}

#[test]
fn empty_render_passes() {
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
