//! Service traffic-distribution lint contract (issue #24776).
//! Oracles: the Kubernetes Service contract —
//! `spec.trafficDistribution` is the field that replaced the
//! alpha-era `service.kubernetes.io/topology-mode: Auto`
//! annotation as the way a Service asks the data plane to
//! prefer endpoints topologically close to the client. The
//! field's original value, `PreferClose`, was renamed before
//! the field stabilised: the defined values are
//! `PreferSameZone` (prefer endpoints in the client's zone)
//! and `PreferSameNode` (prefer endpoints on the client's
//! node, for node-local workloads). A render that still
//! carries `PreferClose` names a value the API no longer
//! defines, and a render that still carries the legacy
//! annotation is running two mechanisms at once, with the
//! annotation silently ignored wherever the field is read.
//!
//! The lint: every Service in a rendered manifest set must
//! set `trafficDistribution` explicitly to one of the two
//! defined values, and must not carry the legacy
//! `service.kubernetes.io/topology-mode` annotation. Which
//! Services are eligible for topology preference at all —
//! multi-zone backends, node-local workloads — and the
//! `topologySpreadConstraints` / per-zone capacity alerts
//! the issue pairs with the migration are properties of the
//! workload and the cluster, not decidable from one Service
//! document; the enforceable lint is explicitness on the
//! current field and absence of the deprecated mechanisms.
//! The module is deliberately transport-free: it evaluates
//! already-rendered manifests as JSON values, so the
//! contract can be tested in the crate's normal test path.

use serde_json::Value;

/// The two `trafficDistribution` values the Kubernetes API
/// defines; a compliant Service names one explicitly.
pub const TRAFFIC_DISTRIBUTIONS: [&str; 2] = ["PreferSameZone", "PreferSameNode"];

/// The pre-field topology mechanism: an annotation the field
/// superseded. Any value is a finding — the migration the
/// issue asks for removes the annotation, it does not tune it.
pub const LEGACY_TOPOLOGY_MODE_ANNOTATION: &str = "service.kubernetes.io/topology-mode";

/// One way a Service fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// `spec.trafficDistribution` is absent (so endpoint
    /// placement carries no stated topology preference).
    MissingTrafficDistribution,
    /// `spec.trafficDistribution` is the renamed-away
    /// `PreferClose`: the value the API no longer defines.
    DeprecatedPreferClose,
    /// `spec.trafficDistribution` names no defined value;
    /// carries the offending value's JSON rendering.
    UnknownTrafficDistribution(String),
    /// The legacy `service.kubernetes.io/topology-mode`
    /// annotation is still present; carries its value's JSON
    /// rendering.
    LegacyTopologyModeAnnotation(String),
}

/// One Service's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The Service's namespace (`"default"` when unset).
    pub namespace: String,
    /// The Service's name.
    pub name: String,
    /// Every problem found, distribution problems first.
    pub problems: Vec<Problem>,
}

/// Iterate the manifest documents in a rendered output: a
/// top-level array, a `{"items": [...]}` list object, or a
/// single document.
fn documents(doc: &Value) -> Vec<&Value> {
    match doc {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => match map.get("items") {
            Some(Value::Array(items)) => items.iter().collect(),
            _ => vec![doc],
        },
        _ => Vec::new(),
    }
}

/// Lint one Service document; `None` when it is compliant.
fn lint_service(doc: &Value) -> Option<Finding> {
    let metadata = doc.get("metadata");
    let namespace = metadata
        .and_then(|m| m.get("namespace"))
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let name = metadata
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let spec = doc.get("spec");
    let mut problems = Vec::new();
    match spec.and_then(|s| s.get("trafficDistribution")) {
        None => problems.push(Problem::MissingTrafficDistribution),
        Some(Value::String(s)) if TRAFFIC_DISTRIBUTIONS.contains(&s.as_str()) => {}
        Some(Value::String(s)) if s.as_str() == "PreferClose" => {
            problems.push(Problem::DeprecatedPreferClose)
        }
        Some(other) => problems.push(Problem::UnknownTrafficDistribution(other.to_string())),
    }
    if let Some(annotation) = metadata
        .and_then(|m| m.get("annotations"))
        .and_then(|a| a.get(LEGACY_TOPOLOGY_MODE_ANNOTATION))
    {
        problems.push(Problem::LegacyTopologyModeAnnotation(
            annotation.to_string(),
        ));
    }
    if problems.is_empty() {
        None
    } else {
        Some(Finding {
            namespace,
            name,
            problems,
        })
    }
}

/// Evaluate the lint over a rendered manifest set. Returns one
/// [`Finding`] per non-compliant Service, in namespace then
/// name order; non-Service documents are ignored, and an empty
/// result means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = documents(doc)
        .into_iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("Service"))
        .filter_map(lint_service)
        .collect();
    findings.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    findings
}
