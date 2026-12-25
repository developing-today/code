//! CronJob lint tests (issue #24830). Oracle: the Kubernetes
//! CronJob contract — `startingDeadlineSeconds` bounds the
//! missed-schedule window and must be set deliberately (lint
//! range [15, 300]: the issue title's floor, the issue body's
//! ceiling), and `concurrencyPolicy` must be an explicit
//! choice, never the silent `Allow` default.

use idp_provider::cronjob_lint::{Finding, Problem, evaluate};
use serde_json::json;

fn cronjob(name: &str, spec: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "batch/v1",
        "kind": "CronJob",
        "metadata": {"name": name, "namespace": "jobs"},
        "spec": spec,
    })
}

fn compliant(name: &str) -> serde_json::Value {
    cronjob(
        name,
        json!({
            "schedule": "*/15 * * * *",
            "startingDeadlineSeconds": 60,
            "concurrencyPolicy": "Forbid",
            "jobTemplate": {"spec": {"template": {"spec": {"containers": [], "restartPolicy": "Never"}}}},
        }),
    )
}

#[test]
fn compliant_cronjob_passes() {
    let render = json!({"items": [compliant("backup")]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn missing_deadline_and_policy_are_both_reported() {
    let render = json!([cronjob("bare", json!({"schedule": "0 * * * *"}))]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            namespace: "jobs".to_string(),
            name: "bare".to_string(),
            problems: vec![
                Problem::MissingStartingDeadline,
                Problem::MissingConcurrencyPolicy,
            ],
        }]
    );
}

#[test]
fn deadline_bounds_are_enforced_inclusively() {
    for (value, ok) in [
        (14, false),
        (15, true),
        (300, true),
        (301, false),
        (0, false),
    ] {
        let render = json!([cronjob(
            "j",
            json!({"startingDeadlineSeconds": value, "concurrencyPolicy": "Replace"}),
        )]);
        let findings = evaluate(&render);
        if ok {
            assert_eq!(
                findings,
                Vec::<Finding>::new(),
                "deadline {value} must pass"
            );
        } else {
            assert_eq!(
                findings[0].problems,
                vec![Problem::StartingDeadlineOutOfRange(value)],
                "deadline {value} must fail",
            );
        }
    }
}

#[test]
fn non_integer_deadline_is_reported() {
    let render = json!([cronjob(
        "j",
        json!({"startingDeadlineSeconds": "60", "concurrencyPolicy": "Allow"}),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::StartingDeadlineNotInteger]
    );
}

#[test]
fn every_defined_policy_passes_when_explicit() {
    for policy in ["Allow", "Forbid", "Replace"] {
        let render = json!([cronjob(
            "j",
            json!({"startingDeadlineSeconds": 120, "concurrencyPolicy": policy}),
        )]);
        assert_eq!(
            evaluate(&render),
            Vec::<Finding>::new(),
            "explicit {policy} must pass",
        );
    }
}

#[test]
fn unknown_policy_is_reported_with_its_value() {
    let render = json!([cronjob(
        "j",
        json!({"startingDeadlineSeconds": 120, "concurrencyPolicy": "Sometimes"}),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::UnknownConcurrencyPolicy(
            "\"Sometimes\"".to_string()
        )]
    );
}

#[test]
fn non_cronjob_documents_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c", "namespace": "jobs"}},
        compliant("ok"),
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}
