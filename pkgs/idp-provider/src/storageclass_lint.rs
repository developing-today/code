//! StorageClass lint contract (issue #25080). Oracles:
//! the Kubernetes storage contract for stateful
//! workloads — `volumeBindingMode:
//! WaitForFirstConsumer` delays binding until a pod is
//! scheduled, so the volume is provisioned in the zone
//! the pod actually lands in (the default
//! `Immediate` mode can strand a pod whose node is in a
//! different zone than its volume); `reclaimPolicy`
//! decides whether data survives its PVC, so for
//! stateful data it must be an explicit choice in the
//! manifest, never the provisioner default nobody
//! reviewed; and `allowVolumeExpansion` can only be
//! enabled when the class is created — a class without
//! it can never grow a stateful volume online, only
//! replace it.
//!
//! The lint evaluates already-rendered manifests as
//! JSON values. It applies to every StorageClass in the
//! render: these three properties are the fleet default
//! for stateful storage, and a class that wants an
//! exception carries it as a finding to adjudicate, not
//! as a silent default. Transport-free, like the other
//! manifest lints.

use serde_json::Value;

/// One way a StorageClass fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// `volumeBindingMode` is not
    /// `WaitForFirstConsumer`; carries the value as
    /// written (`""` when the field is absent, which
    /// Kubernetes treats as `Immediate`).
    BindingModeNotWaitForFirstConsumer(String),
    /// `reclaimPolicy` is absent, so the provisioner
    /// default applies unreviewed.
    MissingReclaimPolicy,
    /// `allowVolumeExpansion` is not `true`; carries
    /// the value found (`false` both for an explicit
    /// false and for an absent field, which defaults
    /// to false and cannot be enabled later).
    ExpansionNotAllowed(bool),
}

/// One StorageClass's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// Always `"StorageClass"`.
    pub kind: String,
    /// The StorageClass name.
    pub name: String,
    /// Every problem found, in field order (binding
    /// mode, reclaim policy, expansion).
    pub problems: Vec<Problem>,
}

/// Iterate the manifest documents in a rendered output:
/// a top-level array, a `{"items": [...]}` list object,
/// or a single document.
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

/// Evaluate the lint over a rendered manifest set.
/// Returns one [`Finding`] per non-compliant
/// StorageClass, in name order; an empty result means
/// every StorageClass in the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for d in documents(doc) {
        if d.get("kind").and_then(Value::as_str) != Some("StorageClass") {
            continue;
        }
        let name = d
            .get("metadata")
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut problems: Vec<Problem> = Vec::new();
        let mode = d
            .get("volumeBindingMode")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if mode != "WaitForFirstConsumer" {
            problems.push(Problem::BindingModeNotWaitForFirstConsumer(mode));
        }
        if d.get("reclaimPolicy").and_then(Value::as_str).is_none() {
            problems.push(Problem::MissingReclaimPolicy);
        }
        let expansion = d
            .get("allowVolumeExpansion")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !expansion {
            problems.push(Problem::ExpansionNotAllowed(expansion));
        }
        if !problems.is_empty() {
            findings.push(Finding {
                kind: "StorageClass".to_string(),
                name,
                problems,
            });
        }
    }
    findings.sort_by(|a, b| a.name.cmp(&b.name));
    findings
}
