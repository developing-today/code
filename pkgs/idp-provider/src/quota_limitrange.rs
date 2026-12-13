//! ResourceQuota ⇒ LimitRange policy contract (issue #24980).
//! Oracles: the Kubernetes ResourceQuota and LimitRange
//! contracts — in a namespace with a compute ResourceQuota,
//! admission rejects any pod whose containers do not carry
//! resource requests/limits; a LimitRange in the same namespace
//! is what supplies them automatically, via the `default`
//! (limit) and `defaultRequest` values of its Container entry.
//! A namespace that quotas compute but defines no such
//! LimitRange is therefore a namespace where every pod must be
//! hand-annotated or be rejected — the exact misconfiguration
//! Helm/Kustomize renders should be policy-tested against.
//!
//! The policy: for every namespace carrying a ResourceQuota
//! whose `spec.hard` constrains compute (cpu or memory, in
//! either the `requests.*`/`limits.*` or the legacy bare form),
//! the same namespace must define a LimitRange whose Container
//! entry (the default LimitRange item type) provides both
//! `default` and `defaultRequest`, each with a cpu and a memory
//! value. Non-compute quotas (object counts such as `pods` or
//! `services`) impose no per-container requirement and are out
//! of scope. The module is deliberately transport-free: it
//! evaluates already-rendered manifests as JSON values (YAML is
//! a JSON superset, and render pipelines emit JSON directly),
//! so the contract can be tested in the crate's normal test
//! path.

use std::collections::BTreeMap;

use serde_json::Value;

/// `spec.hard` keys that constrain compute resources. Object
/// count keys (`pods`, `services`, `secrets`, …) are not here:
/// they do not force per-container requests/limits.
pub const COMPUTE_QUOTA_KEYS: [&str; 6] = [
    "cpu",
    "memory",
    "requests.cpu",
    "requests.memory",
    "limits.cpu",
    "limits.memory",
];

/// The pieces a qualifying LimitRange must provide, as named in
/// [`Violation::missing`] when absent.
pub const REQUIRED_PIECES: [&str; 4] = [
    "default.cpu",
    "default.memory",
    "defaultrequest.cpu",
    "defaultrequest.memory",
];

/// One namespace in violation of the policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Violation {
    /// The namespace carrying the compute ResourceQuota.
    pub namespace: String,
    /// The ResourceQuota object's name.
    pub quota: String,
    /// What the namespace lacks: `["limitrange"]` when it
    /// defines no LimitRange at all, otherwise the subset of
    /// [`REQUIRED_PIECES`] no Container entry provides.
    pub missing: Vec<&'static str>,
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

fn kind_of(doc: &Value) -> Option<&str> {
    doc.get("kind").and_then(Value::as_str)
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

/// True when a ResourceQuota's `spec.hard` constrains compute.
fn quota_is_compute(doc: &Value) -> bool {
    let hard = doc
        .get("spec")
        .and_then(|s| s.get("hard"))
        .and_then(Value::as_object);
    match hard {
        Some(hard) => COMPUTE_QUOTA_KEYS.iter().any(|k| hard.contains_key(*k)),
        None => false,
    }
}

/// A resource value counts as provided when it is a non-empty
/// string or a number (renderers emit both forms: `"500m"`,
/// `"128Mi"`, `1`, `0.5`).
fn value_present(map: &serde_json::Map<String, Value>, key: &str) -> bool {
    match map.get(key) {
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(_)) => true,
        _ => false,
    }
}

/// Which of the required pieces one LimitRange document's
/// Container entries provide. An item with no `type` counts as
/// Container — that is the Kubernetes default for LimitRange
/// items.
fn limitrange_pieces(doc: &Value) -> [bool; 4] {
    let mut have = [false; 4];
    let limits = doc
        .get("spec")
        .and_then(|s| s.get("limits"))
        .and_then(Value::as_array);
    if let Some(limits) = limits {
        for item in limits {
            let is_container = match item.get("type").and_then(Value::as_str) {
                None => true,
                Some(t) => t == "Container",
            };
            if !is_container {
                continue;
            }
            if let Some(default) = item.get("default").and_then(Value::as_object) {
                have[0] |= value_present(default, "cpu");
                have[1] |= value_present(default, "memory");
            }
            if let Some(req) = item.get("defaultRequest").and_then(Value::as_object) {
                have[2] |= value_present(req, "cpu");
                have[3] |= value_present(req, "memory");
            }
        }
    }
    have
}

/// Evaluate the policy over a rendered manifest set. Returns
/// one [`Violation`] per (namespace, compute ResourceQuota)
/// whose namespace lacks a qualifying LimitRange, in namespace
/// then quota-name order; an empty result means the render
/// satisfies the policy.
pub fn evaluate(doc: &Value) -> Vec<Violation> {
    let docs = documents(doc);
    // namespace → merged LimitRange coverage + whether any
    // LimitRange exists there at all.
    let mut coverage: BTreeMap<String, ([bool; 4], bool)> = BTreeMap::new();
    for d in &docs {
        if kind_of(d) == Some("LimitRange") {
            let entry = coverage
                .entry(namespace_of(d))
                .or_insert(([false; 4], false));
            entry.1 = true;
            let pieces = limitrange_pieces(d);
            for i in 0..4 {
                entry.0[i] |= pieces[i];
            }
        }
    }
    let mut violations = Vec::new();
    for d in &docs {
        if kind_of(d) != Some("ResourceQuota") || !quota_is_compute(d) {
            continue;
        }
        let namespace = namespace_of(d);
        let missing: Vec<&'static str> = match coverage.get(&namespace) {
            None => vec!["limitrange"],
            Some((have, _)) => REQUIRED_PIECES
                .iter()
                .zip(have.iter())
                .filter(|(_, h)| !**h)
                .map(|(name, _)| *name)
                .collect(),
        };
        if !missing.is_empty() {
            violations.push(Violation {
                namespace,
                quota: name_of(d),
                missing,
            });
        }
    }
    violations.sort_by(|a, b| (&a.namespace, &a.quota).cmp(&(&b.namespace, &b.quota)));
    violations
}
