//! ValidatingAdmissionPolicy migration audit (issue
//! #25177). Oracles: the Kubernetes admission contract —
//! a `ValidatingWebhookConfiguration` webhook that only
//! performs stateless validation (it declares
//! `sideEffects: None` or `NoneOnDryRun`, and its rules
//! cover only CREATE/UPDATE operations) does not need an
//! external webhook service at all: the same check runs
//! in-process as a CEL `ValidatingAdmissionPolicy` with a
//! `ValidatingAdmissionPolicyBinding`, removing a network
//! hop, a failurePolicy blast radius, and a service to
//! operate. A webhook with side effects, or one matching
//! DELETE/CONNECT/other operations, is not a migration
//! candidate and is left alone.
//!
//! The rollout contract for a migrated policy is staged:
//! the binding's `validationActions` must include `Warn`
//! and `Audit` so the policy is observed before it may
//! `Deny`; a binding that goes straight to `Deny`, and a
//! policy with no binding at all (it can never enforce
//! anything), are audit findings. The module is
//! deliberately transport-free: it evaluates
//! already-rendered manifests as JSON values, so the
//! contract can be tested in the crate's normal test path.

use serde_json::Value;

/// One way a rendered admission configuration fails the
/// migration audit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A webhook performs only stateless validation and
    /// is a ValidatingAdmissionPolicy migration
    /// candidate; carries the webhook's name.
    StatelessValidationWebhook(String),
    /// A `ValidatingAdmissionPolicy` has no
    /// `ValidatingAdmissionPolicyBinding` in the render,
    /// so it can never act; carries the policy name.
    PolicyWithoutBinding(String),
    /// A binding's `validationActions` omits `Warn`, so
    /// the staged rollout has no warn stage; carries the
    /// binding name.
    BindingLacksWarn(String),
    /// A binding's `validationActions` omits `Audit`, so
    /// the staged rollout has no audit stage; carries the
    /// binding name.
    BindingLacksAudit(String),
    /// A binding references a policy that is not in the
    /// render; carries the referenced policy name.
    BindingReferencesUnknownPolicy(String),
}

/// One resource's audit findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The resource kind that produced the finding.
    pub kind: String,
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

fn name_of(doc: &Value) -> String {
    doc.get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// A webhook is a migration candidate when it declares no
/// side effects and every rule matches only CREATE/UPDATE.
fn webhook_is_stateless_validation(webhook: &Value) -> bool {
    match webhook.get("sideEffects").and_then(Value::as_str) {
        Some("None") | Some("NoneOnDryRun") => {}
        _ => return false,
    }
    let rules = match webhook.get("rules") {
        Some(Value::Array(rules)) if !rules.is_empty() => rules,
        _ => return false,
    };
    rules.iter().all(|rule| {
        match rule.get("operations") {
            Some(Value::Array(ops)) if !ops.is_empty() => ops
                .iter()
                .all(|op| matches!(op.as_str(), Some("CREATE") | Some("UPDATE"))),
            _ => false,
        }
    })
}

/// Evaluate the migration audit over a rendered manifest
/// set. Returns one [`Finding`] per non-compliant
/// resource, in kind then name order; an empty result
/// means nothing stateless is left on webhooks and every
/// policy is bound with a staged rollout.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let docs = documents(doc);
    let mut findings: Vec<Finding> = Vec::new();

    let policy_names: Vec<String> = docs
        .iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("ValidatingAdmissionPolicy"))
        .map(|d| name_of(d))
        .collect();
    let bindings: Vec<&Value> = docs
        .iter()
        .filter(|d| {
            d.get("kind").and_then(Value::as_str) == Some("ValidatingAdmissionPolicyBinding")
        })
        .copied()
        .collect();
    let bound_policies: Vec<String> = bindings
        .iter()
        .filter_map(|b| {
            b.get("spec")
                .and_then(|s| s.get("policyName"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();

    for d in &docs {
        match d.get("kind").and_then(Value::as_str) {
            Some("ValidatingWebhookConfiguration") => {
                let mut problems = Vec::new();
                if let Some(Value::Array(webhooks)) = d.get("webhooks") {
                    for webhook in webhooks {
                        if webhook_is_stateless_validation(webhook) {
                            problems.push(Problem::StatelessValidationWebhook(
                                webhook
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            ));
                        }
                    }
                }
                if !problems.is_empty() {
                    findings.push(Finding {
                        kind: "ValidatingWebhookConfiguration".to_string(),
                        name: name_of(d),
                        problems,
                    });
                }
            }
            Some("ValidatingAdmissionPolicy") => {
                let name = name_of(d);
                if !bound_policies.contains(&name) {
                    findings.push(Finding {
                        kind: "ValidatingAdmissionPolicy".to_string(),
                        name: name.clone(),
                        problems: vec![Problem::PolicyWithoutBinding(name)],
                    });
                }
            }
            Some("ValidatingAdmissionPolicyBinding") => {
                let name = name_of(d);
                let mut problems = Vec::new();
                let referenced = d
                    .get("spec")
                    .and_then(|s| s.get("policyName"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !policy_names.contains(&referenced) {
                    problems.push(Problem::BindingReferencesUnknownPolicy(referenced));
                }
                let actions: Vec<&str> = d
                    .get("spec")
                    .and_then(|s| s.get("validationActions"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if !actions.contains(&"Warn") {
                    problems.push(Problem::BindingLacksWarn(name.clone()));
                }
                if !actions.contains(&"Audit") {
                    problems.push(Problem::BindingLacksAudit(name.clone()));
                }
                if !problems.is_empty() {
                    findings.push(Finding {
                        kind: "ValidatingAdmissionPolicyBinding".to_string(),
                        name,
                        problems,
                    });
                }
            }
            _ => {}
        }
    }
    findings.sort_by(|a, b| (&a.kind, &a.name).cmp(&(&b.kind, &b.name)));
    findings
}
