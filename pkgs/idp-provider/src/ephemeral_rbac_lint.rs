//! Kubernetes ephemeral-containers RBAC audit lint
//! contract (issue #25203). Oracles: the Kubernetes
//! ephemeral-containers contract — `kubectl debug` writes
//! to the `pods/ephemeralcontainers` subresource, and
//! because an ephemeral container runs with the pod's
//! namespaces and service account, patch/update on that
//! subresource is effectively pod exec: it belongs to
//! named break-glass roles only, never to general
//! workload roles, and never through wildcard grants
//! (a `*` verb or `*` resource rule silently includes it
//! even when nobody wrote its name).
//!
//! The lint evaluates already-rendered RBAC manifests
//! as JSON values. A role is a break-glass role iff its
//! name contains `break-glass` (the fleet naming
//! convention the audit documents); every grant of
//! patch/update — explicit or via wildcard — on
//! `pods/ephemeralcontainers` from any other role is a
//! finding, and a wildcard grant is a finding even on a
//! break-glass role, because a wildcard cannot be
//! audited to the one subresource it was meant for.
//! Transport-free, like the other manifest lints.

use serde_json::Value;

/// The subresource this audit guards.
pub const GUARDED_RESOURCE: &str = "pods/ephemeralcontainers";

/// One way a rendered RBAC manifest set fails the audit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A non-break-glass role grants patch/update on
    /// `pods/ephemeralcontainers`; carries the verbs as
    /// written.
    GrantOutsideBreakGlassRole(Vec<String>),
    /// A rule grants the guarded subresource through a
    /// wildcard verb (`*`); carries the role name.
    WildcardVerbGrant(String),
    /// A rule reaches the guarded subresource through a
    /// wildcard resource (`*` or `pods/*`); carries the
    /// role name.
    WildcardResourceGrant(String),
}

/// One role's audit findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// `Role` or `ClusterRole`.
    pub kind: String,
    /// The role's namespace (`""` for a ClusterRole,
    /// `"default"` when a Role omits one).
    pub namespace: String,
    /// The role's name.
    pub name: String,
    /// Every problem found, in rule order.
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

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a rule's resources reach the guarded
/// subresource, and whether they do so by wildcard.
fn resource_reach(rule: &Value) -> (bool, bool) {
    let resources = strings(rule.get("resources"));
    let exact = resources.iter().any(|r| r == GUARDED_RESOURCE);
    let wildcard = resources
        .iter()
        .any(|r| r == "*" || r == "pods/*" || r == "pods/ephemeralcontainers/*");
    (exact || wildcard, wildcard)
}

/// The mutating verbs a rule grants on the guarded
/// subresource: explicit `patch`/`update`, plus the
/// wildcard-verb case reported separately.
fn mutating_verbs(rule: &Value) -> (Vec<String>, bool) {
    let verbs = strings(rule.get("verbs"));
    let wildcard = verbs.iter().any(|v| v == "*");
    let explicit: Vec<String> = verbs
        .into_iter()
        .filter(|v| v == "patch" || v == "update")
        .collect();
    (explicit, wildcard)
}

fn is_break_glass(name: &str) -> bool {
    name.contains("break-glass")
}

/// Evaluate the audit over a rendered manifest set.
/// Returns one [`Finding`] per non-compliant role, in
/// kind, namespace, then name order; an empty result
/// means ephemeral-container mutation is restricted to
/// named break-glass roles with no wildcard grants.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for d in documents(doc) {
        let kind = d
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if kind != "Role" && kind != "ClusterRole" {
            continue;
        }
        let name = d
            .get("metadata")
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let namespace = if kind == "ClusterRole" {
            String::new()
        } else {
            d.get("metadata")
                .and_then(|m| m.get("namespace"))
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string()
        };
        let mut problems: Vec<Problem> = Vec::new();
        if let Some(Value::Array(rules)) = d.get("rules") {
            for rule in rules {
                // The guarded subresource lives in the
                // core API group; a rule naming other
                // groups only cannot reach it.
                let groups = strings(rule.get("apiGroups"));
                if !groups.iter().any(|g| g.is_empty() || g == "*") {
                    continue;
                }
                let (reaches, wildcard_resource) = resource_reach(rule);
                if !reaches {
                    continue;
                }
                let (verbs, wildcard_verb) = mutating_verbs(rule);
                if verbs.is_empty() && !wildcard_verb {
                    continue;
                }
                if wildcard_resource {
                    problems.push(Problem::WildcardResourceGrant(name.clone()));
                }
                if wildcard_verb {
                    problems.push(Problem::WildcardVerbGrant(name.clone()));
                }
                if !is_break_glass(&name) {
                    let mut granted = verbs;
                    if wildcard_verb && !granted.iter().any(|v| v == "*") {
                        granted.push("*".to_string());
                    }
                    problems.push(Problem::GrantOutsideBreakGlassRole(granted));
                }
            }
        }
        if !problems.is_empty() {
            findings.push(Finding {
                kind,
                namespace,
                name,
                problems,
            });
        }
    }
    findings
        .sort_by(|a, b| (&a.kind, &a.namespace, &a.name).cmp(&(&b.kind, &b.namespace, &b.name)));
    findings
}
