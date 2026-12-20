//! DaemonSet rollout-policy lint contract (issue #25112).
//! Oracles: the Kubernetes DaemonSet contract — a
//! `RollingUpdate` DaemonSet rolls one node at a time bounded
//! by `maxUnavailable` / `maxSurge`; when neither is set in the
//! rendered manifest the roll budget is whatever the API
//! default happens to be, not a choice the render made, and
//! when both are zero the roll can never progress. A surge pod
//! is a second copy on the same node, so `maxSurge > 0` cannot
//! work for pods that bind a static `hostPort` — the surge copy
//! can never bind the port and the roll stalls. And a roll is
//! only observable as ready when the pod template carries
//! readiness probes and the DaemonSet sets a positive
//! `minReadySeconds`, so a new pod counts as available only
//! after it has stayed ready for that long.
//!
//! The lint is explicitness-based, like the CronJob lint
//! ([`crate::cronjob_lint`]): it evaluates already-rendered
//! manifests as JSON values, so the contract can be tested in
//! the crate's normal test path. `OnDelete` DaemonSets have no
//! rolling update, so the budget and surge rules do not apply
//! to them; the readiness rules apply to every DaemonSet.

use serde_json::Value;

/// One way a DaemonSet fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// `spec.updateStrategy.rollingUpdate` sets neither
    /// `maxUnavailable` nor `maxSurge`.
    MissingRolloutBudget,
    /// Both rollout budget fields are present-or-absent and
    /// every one set is zero, so no pod may ever be replaced.
    ZeroRolloutBudget,
    /// `maxSurge` is positive while a template container binds
    /// a `hostPort`; the surge copy cannot bind the same port.
    SurgeOnHostPortPod,
    /// A template container has no `readinessProbe`; carries
    /// the container name.
    MissingReadinessProbe(String),
    /// `spec.minReadySeconds` is absent or zero, so readiness
    /// is counted the instant a probe first succeeds.
    MissingMinReadySeconds,
}

/// One DaemonSet's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The DaemonSet's namespace (`"default"` when unset).
    pub namespace: String,
    /// The DaemonSet's name.
    pub name: String,
    /// Every problem found, budget problems first.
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

/// Parse an IntOrString rollout value (`1`, `"25%"`, `"2"`)
/// into its numeric magnitude; `None` when unparseable.
fn budget_value(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => {
            let s = s.trim().trim_end_matches('%');
            s.parse().ok()
        }
        _ => None,
    }
}

/// Lint one DaemonSet document; `None` when it is compliant.
fn lint_daemonset(doc: &Value) -> Option<Finding> {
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

    let strategy = spec.and_then(|s| s.get("updateStrategy"));
    let strategy_type = strategy
        .and_then(|s| s.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("RollingUpdate");
    if strategy_type != "OnDelete" {
        let rolling = strategy.and_then(|s| s.get("rollingUpdate"));
        let max_unavailable = rolling
            .and_then(|r| r.get("maxUnavailable"))
            .and_then(budget_value);
        let max_surge = rolling
            .and_then(|r| r.get("maxSurge"))
            .and_then(budget_value);
        match (max_unavailable, max_surge) {
            (None, None) => problems.push(Problem::MissingRolloutBudget),
            (mu, ms) if mu.unwrap_or(0) == 0 && ms.unwrap_or(0) == 0 => {
                problems.push(Problem::ZeroRolloutBudget)
            }
            _ => {}
        }
        // A surge copy must bind the same hostPort on the same
        // node, which is impossible; flag the combination.
        let template_spec = spec
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec"));
        let binds_host_port = template_spec
            .and_then(|t| t.get("containers"))
            .and_then(Value::as_array)
            .map(|containers| {
                containers.iter().any(|c| {
                    c.get("ports")
                        .and_then(Value::as_array)
                        .map(|ports| ports.iter().any(|p| p.get("hostPort").is_some()))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if max_surge.unwrap_or(0) > 0 && binds_host_port {
            problems.push(Problem::SurgeOnHostPortPod);
        }
    }

    let containers = spec
        .and_then(|s| s.get("template"))
        .and_then(|t| t.get("spec"))
        .and_then(|t| t.get("containers"))
        .and_then(Value::as_array);
    if let Some(containers) = containers {
        for container in containers {
            if container.get("readinessProbe").is_none() {
                problems.push(Problem::MissingReadinessProbe(
                    container
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                ));
            }
        }
    }

    match spec
        .and_then(|s| s.get("minReadySeconds"))
        .and_then(Value::as_i64)
    {
        Some(secs) if secs > 0 => {}
        _ => problems.push(Problem::MissingMinReadySeconds),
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
/// [`Finding`] per non-compliant DaemonSet, in namespace then
/// name order; non-DaemonSet documents are ignored, and an
/// empty result means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = documents(doc)
        .into_iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("DaemonSet"))
        .filter_map(lint_daemonset)
        .collect();
    findings.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    findings
}
