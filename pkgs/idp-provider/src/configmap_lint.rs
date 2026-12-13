//! ConfigMap subPath / immutable lint contract (issue
//! #25127). Oracles: the Kubernetes ConfigMap contract —
//! a volume mount that uses `subPath` (or `subPathExpr`)
//! pins the file as it existed at pod start: the kubelet
//! never propagates later ConfigMap updates into a
//! subPath mount, so a workload that expects live reload
//! silently runs stale config forever. And a ConfigMap
//! without `immutable: true` stays mutable in place, so
//! its contents can drift from the rendered manifest that
//! supposedly pins them; static configuration belongs in
//! immutable ConfigMaps (renamed — conventionally with a
//! content hash — when the content changes).
//!
//! The enforceable lint is therefore twofold: no pod
//! template may mount a ConfigMap-backed volume through
//! subPath, and every ConfigMap in the render must set
//! `immutable: true` explicitly. Whether a given name
//! carries a content hash is a naming convention of the
//! renderer, not decidable from the manifest; the lint
//! enforces the two properties the manifest itself
//! decides. The module is deliberately transport-free:
//! it evaluates already-rendered manifests as JSON
//! values, so the contract can be tested in the crate's
//! normal test path.

use serde_json::Value;

/// One way a rendered manifest set fails the ConfigMap
/// lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A container mounts a ConfigMap-backed volume with
    /// `subPath`/`subPathExpr`, freezing the file at pod
    /// start; carries the volume name.
    ConfigMapSubPathMount(String),
    /// A ConfigMap does not set `immutable: true`;
    /// carries the ConfigMap name.
    ConfigMapNotImmutable(String),
}

/// One resource's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The resource kind that produced the finding.
    pub kind: String,
    /// The resource's namespace (`"default"` when unset).
    pub namespace: String,
    /// The resource's name.
    pub name: String,
    /// Every problem found, in document order.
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

fn namespace_of(doc: &Value) -> String {
    doc.get("metadata")
        .and_then(|m| m.get("namespace"))
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string()
}

fn name_of(doc: &Value) -> String {
    doc.get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// The pod spec of a workload document, wherever the kind
/// nests it; `None` for kinds with no pod template.
fn pod_spec(doc: &Value) -> Option<&Value> {
    match doc.get("kind").and_then(Value::as_str) {
        Some("Pod") => doc.get("spec"),
        Some("Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet" | "Job") => doc
            .get("spec")
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec")),
        Some("CronJob") => doc
            .get("spec")
            .and_then(|s| s.get("jobTemplate"))
            .and_then(|j| j.get("spec"))
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec")),
        _ => None,
    }
}

/// Lint one pod spec: every volumeMount, in any container
/// or initContainer, that subPath-mounts a ConfigMap
/// volume.
fn lint_pod_spec(spec: &Value) -> Vec<Problem> {
    let configmap_volumes: Vec<String> = spec
        .get("volumes")
        .and_then(Value::as_array)
        .map(|volumes| {
            volumes
                .iter()
                .filter(|v| v.get("configMap").is_some())
                .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if configmap_volumes.is_empty() {
        return Vec::new();
    }
    let mut problems = Vec::new();
    for field in ["containers", "initContainers"] {
        if let Some(Value::Array(containers)) = spec.get(field) {
            for container in containers {
                if let Some(Value::Array(mounts)) = container.get("volumeMounts") {
                    for mount in mounts {
                        let uses_subpath =
                            mount.get("subPath").is_some() || mount.get("subPathExpr").is_some();
                        let volume = mount
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if uses_subpath && configmap_volumes.contains(&volume) {
                            problems.push(Problem::ConfigMapSubPathMount(volume));
                        }
                    }
                }
            }
        }
    }
    problems
}

/// Evaluate the lint over a rendered manifest set.
/// Returns one [`Finding`] per non-compliant resource, in
/// kind, namespace, then name order; an empty result
/// means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for d in documents(doc) {
        let kind = d
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if kind == "ConfigMap" {
            if d.get("immutable").and_then(Value::as_bool) != Some(true) {
                findings.push(Finding {
                    kind,
                    namespace: namespace_of(d),
                    name: name_of(d),
                    problems: vec![Problem::ConfigMapNotImmutable(name_of(d))],
                });
            }
            continue;
        }
        if let Some(spec) = pod_spec(d) {
            let problems = lint_pod_spec(spec);
            if !problems.is_empty() {
                findings.push(Finding {
                    kind,
                    namespace: namespace_of(d),
                    name: name_of(d),
                    problems,
                });
            }
        }
    }
    findings.sort_by(|a, b| {
        (&a.kind, &a.namespace, &a.name).cmp(&(&b.kind, &b.namespace, &b.name))
    });
    findings
}
