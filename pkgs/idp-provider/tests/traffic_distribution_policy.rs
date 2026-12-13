//! Service traffic-distribution lint tests (issue #24776).
//! Oracle: the Kubernetes Service contract —
//! `spec.trafficDistribution` carries the topology preference
//! on the field (defined values `PreferSameZone` /
//! `PreferSameNode`); `PreferClose` is the renamed-away value
//! and `service.kubernetes.io/topology-mode` is the legacy
//! annotation the field superseded.

use idp_provider::traffic_distribution::{evaluate, Finding, Problem};
use serde_json::json;

fn service(name: &str, spec: serde_json::Value) -> serde_json::Value {
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": {"name": name, "namespace": "prod"},
        "spec": spec,
    })
}

fn compliant(name: &str) -> serde_json::Value {
    service(
        name,
        json!({
            "selector": {"app": "web"},
            "ports": [{"port": 443}],
            "trafficDistribution": "PreferSameZone",
        }),
    )
}

#[test]
fn compliant_service_passes() {
    let render = json!({"items": [compliant("web")]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
}

#[test]
fn every_defined_value_passes_when_explicit() {
    for value in ["PreferSameZone", "PreferSameNode"] {
        let render = json!([service(
            "svc",
            json!({"trafficDistribution": value}),
        )]);
        assert_eq!(
            evaluate(&render),
            Vec::<Finding>::new(),
            "explicit {value} must pass",
        );
    }
}

#[test]
fn missing_distribution_is_reported() {
    let render = json!([service("bare", json!({"selector": {"app": "web"}}))]);
    assert_eq!(
        evaluate(&render),
        vec![Finding {
            namespace: "prod".to_string(),
            name: "bare".to_string(),
            problems: vec![Problem::MissingTrafficDistribution],
        }]
    );
}

#[test]
fn prefer_close_is_reported_as_deprecated() {
    let render = json!([service(
        "old",
        json!({"trafficDistribution": "PreferClose"}),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::DeprecatedPreferClose]
    );
}

#[test]
fn unknown_distribution_is_reported_with_its_value() {
    let render = json!([service(
        "odd",
        json!({"trafficDistribution": "PreferFar"}),
    )]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::UnknownTrafficDistribution(
            "\"PreferFar\"".to_string()
        )]
    );
}

#[test]
fn non_string_distribution_is_reported_with_its_rendering() {
    let render = json!([service("num", json!({"trafficDistribution": 42}))]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::UnknownTrafficDistribution("42".to_string())]
    );
}

#[test]
fn legacy_annotation_is_reported_even_with_a_valid_field() {
    let mut doc = compliant("web");
    doc["metadata"]["annotations"] = json!({"service.kubernetes.io/topology-mode": "Auto"});
    let render = json!([doc]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![Problem::LegacyTopologyModeAnnotation(
            "\"Auto\"".to_string()
        )]
    );
}

#[test]
fn legacy_annotation_and_missing_field_are_both_reported_in_order() {
    let mut doc = service("bare", json!({"selector": {"app": "web"}}));
    doc["metadata"]["annotations"] = json!({"service.kubernetes.io/topology-mode": "Auto"});
    let render = json!([doc]);
    assert_eq!(
        evaluate(&render)[0].problems,
        vec![
            Problem::MissingTrafficDistribution,
            Problem::LegacyTopologyModeAnnotation("\"Auto\"".to_string()),
        ]
    );
}

#[test]
fn non_service_documents_are_ignored() {
    let render = json!({"items": [
        {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c", "namespace": "prod"}},
        compliant("ok"),
    ]});
    assert_eq!(evaluate(&render), Vec::<Finding>::new());
    assert_eq!(evaluate(&json!({"items": []})), Vec::<Finding>::new());
}

#[test]
fn findings_are_sorted_by_namespace_then_name() {
    let render = json!([
        service("zeta", json!({})),
        service("alpha", json!({})),
    ]);
    let names: Vec<String> = evaluate(&render).into_iter().map(|f| f.name).collect();
    assert_eq!(names, vec!["alpha".to_string(), "zeta".to_string()]);
}
