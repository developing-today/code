//! DRA claim manifest lint contract (issue #24738). Oracles:
//! the Kubernetes Dynamic Resource Allocation contract — a
//! pod template claims devices through `spec.resourceClaims`,
//! and each entry's `source` names either a
//! `resourceClaimTemplateName` (the durable form: the
//! controller creates a per-workload ResourceClaim from the
//! template and owns its lifecycle) or a `resourceClaimName`
//! (a standalone, pre-created ResourceClaim the workload
//! merely references: shared across consumers, owned by no
//! one, and dangling the moment its creator deletes it). For
//! GPU/accelerator workloads the template is the form that
//! survives the workload, so a render that sources a claim by
//! name carries the fragile form. A template reference is
//! only as good as the template: a render that references a
//! template it does not contain cannot be applied as drawn.
//!
//! The lint: every pod template in a rendered manifest set
//! (Pod, Deployment, StatefulSet, DaemonSet, Job, CronJob)
//! must source each of its resource claims from a template,
//! and every referenced template must be present in the same
//! render. The read-only DeviceClass permissions a workload's
//! service account needs to resolve those claims are carried
//! below as the lint's documented RBAC output
//! ([`REQUIRED_DEVICECLASS_RBAC`]): `get`/`list`/`watch` on
//! `deviceclasses` in `resource.k8s.io` — read-only, because
//! a workload consumes device classes, it never writes them.
//! Whether a given cluster binds those rules for a given
//! service account is a property of the cluster's RBAC
//! render, which may live outside this manifest set; the
//! lint documents the requirement, it does not invent the
//! binding. The module is deliberately transport-free: it
//! evaluates already-rendered manifests as JSON values, so
//! the contract can be tested in the crate's normal test
//! path.

use serde_json::Value;

/// The read-only DeviceClass RBAC rules the lint documents
/// for a DRA workload's service account: (apiGroup, resource,
/// verbs). Read-only by design — see the module doc.
pub const REQUIRED_DEVICECLASS_RBAC: [(&str, &str, [&str; 3]); 1] =
    [("resource.k8s.io", "deviceclasses", ["get", "list", "watch"])];

/// One way a workload fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A `resourceClaims` entry sources a standalone
    /// ResourceClaim by name instead of a template; carries
    /// the claim's name.
    StandaloneClaimReference(String),
    /// A `resourceClaims` entry names a template that no
    /// ResourceClaimTemplate document in the render defines;
    /// carries the template's name.
    MissingClaimTemplate(String),
}

/// One workload's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The workload's namespace (`"default"` when unset).
    pub namespace: String,
    /// The workload's name.
    pub name: String,
    /// The workload's kind (Pod, Deployment, …).
    pub kind: String,
    /// Every problem found, in resourceClaims order.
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

/// The pod spec of a workload document, wherever its kind
/// nests it; `None` for kinds that carry no pod template.
fn pod_spec(doc: &Value) -> Option<&Value> {
    match doc.get("kind").and_then(Value::as_str)? {
        "Pod" => doc.get("spec"),
        "Deployment" | "StatefulSet" | "DaemonSet" | "Job" => doc
            .get("spec")
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec")),
        "CronJob" => doc
            .get("spec")
            .and_then(|s| s.get("jobTemplate"))
            .and_then(|j| j.get("spec"))
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec")),
        _ => None,
    }
}

/// Lint one workload document against the render's template
/// names; `None` when it carries no claim problems (including
/// when it claims no devices at all).
fn lint_workload(doc: &Value, templates: &[String]) -> Option<Finding> {
    let spec = pod_spec(doc)?;
    let claims = spec.get("resourceClaims").and_then(Value::as_array)?;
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
    let kind = doc
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut problems = Vec::new();
    for claim in claims {
        let Some(source) = claim.get("source") else {
            continue;
        };
        if let Some(standalone) = source.get("resourceClaimName").and_then(Value::as_str) {
            problems.push(Problem::StandaloneClaimReference(standalone.to_string()));
        }
        if let Some(template) = source
            .get("resourceClaimTemplateName")
            .and_then(Value::as_str)
        {
            if !templates.iter().any(|t| t.as_str() == template) {
                problems.push(Problem::MissingClaimTemplate(template.to_string()));
            }
        }
    }
    if problems.is_empty() {
        None
    } else {
        Some(Finding {
            namespace,
            name,
            kind,
            problems,
        })
    }
}

/// Evaluate the lint over a rendered manifest set. Returns
/// one [`Finding`] per offending workload, in namespace then
/// name order; workloads claiming no devices and
/// non-workload documents are ignored, and an empty result
/// means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let docs = documents(doc);
    let templates: Vec<String> = docs
        .iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("ResourceClaimTemplate"))
        .filter_map(|d| {
            d.get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let mut findings: Vec<Finding> = docs
        .iter()
        .filter_map(|d| lint_workload(d, &templates))
        .collect();
    findings.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    findings
}
