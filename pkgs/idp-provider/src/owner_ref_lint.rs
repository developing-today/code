//! ownerReferences / finalizer hygiene lint contract
//! (issue #25092). Oracles: the Kubernetes garbage
//! collection contract — an ownerReference may only point
//! at an owner in the *same* namespace as the dependent
//! (a namespaced owner in a different namespace is
//! treated as absent and the dependent is garbage
//! collected; a cluster-scoped owner is the only legal
//! cross-namespace shape, and it carries no namespace);
//! a dependent whose owner sets no
//! `blockOwnerDeletion: true` can outlive — or be deleted
//! ahead of — an owner that still needs it, which for
//! stateful dependents (StatefulSets,
//! PersistentVolumeClaims) loses the ordering the owner
//! exists to provide; and an object being deleted in the
//! foreground must carry the `foregroundDeletion`
//! finalizer until its dependents are gone — its absence
//! on a deleting object with ownerReferences means the
//! cascade ordering was bypassed.
//!
//! The module is deliberately transport-free: it
//! evaluates already-rendered manifests (or rendered live
//! objects, for the deletion check) as JSON values, so
//! the contract can be tested in the crate's normal test
//! path.

use serde_json::Value;

/// Dependent kinds whose deletion ordering is stateful:
/// an ownerReference on one of these must set
/// `blockOwnerDeletion: true`.
pub const STATEFUL_DEPENDENT_KINDS: [&str; 2] = ["StatefulSet", "PersistentVolumeClaim"];

/// The finalizer the garbage collector maintains on an
/// object undergoing foreground deletion.
pub const FOREGROUND_DELETION_FINALIZER: &str = "foregroundDeletion";

/// One way a document fails the hygiene lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// An ownerReference names a namespace different from
    /// the dependent's; carries the owner's name.
    CrossNamespaceOwnerReference(String),
    /// A stateful dependent's ownerReference does not set
    /// `blockOwnerDeletion: true`; carries the owner's
    /// name.
    BlockOwnerDeletionNotSet(String),
    /// The document is being deleted, has
    /// ownerReferences, and does not carry the
    /// `foregroundDeletion` finalizer.
    MissingForegroundDeletionFinalizer,
}

/// One document's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The dependent's kind.
    pub kind: String,
    /// The dependent's namespace (`"default"` when unset).
    pub namespace: String,
    /// The dependent's name.
    pub name: String,
    /// Every problem found, in ownerReference order.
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

/// Lint one document; `None` when it is compliant or has
/// no ownerReferences.
fn lint_document(doc: &Value) -> Option<Finding> {
    let metadata = doc.get("metadata")?;
    let owners = metadata.get("ownerReferences").and_then(Value::as_array)?;
    if owners.is_empty() {
        return None;
    }
    let kind = doc
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let namespace = metadata
        .get("namespace")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let name = metadata
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut problems = Vec::new();
    for owner in owners {
        let owner_name = owner
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(owner_ns) = owner.get("namespace").and_then(Value::as_str) {
            if owner_ns != namespace {
                problems.push(Problem::CrossNamespaceOwnerReference(owner_name.clone()));
            }
        }
        if STATEFUL_DEPENDENT_KINDS.contains(&kind.as_str())
            && owner.get("blockOwnerDeletion").and_then(Value::as_bool) != Some(true)
        {
            problems.push(Problem::BlockOwnerDeletionNotSet(owner_name));
        }
    }
    if metadata.get("deletionTimestamp").is_some() {
        let has_finalizer = metadata
            .get("finalizers")
            .and_then(Value::as_array)
            .map(|f| {
                f.iter()
                    .any(|v| v.as_str() == Some(FOREGROUND_DELETION_FINALIZER))
            })
            .unwrap_or(false);
        if !has_finalizer {
            problems.push(Problem::MissingForegroundDeletionFinalizer);
        }
    }
    if problems.is_empty() {
        None
    } else {
        Some(Finding {
            kind,
            namespace,
            name,
            problems,
        })
    }
}

/// Evaluate the lint over a rendered manifest set.
/// Returns one [`Finding`] per non-compliant document,
/// in kind, namespace, then name order; an empty result
/// means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = documents(doc)
        .into_iter()
        .filter_map(lint_document)
        .collect();
    findings.sort_by(|a, b| {
        (&a.kind, &a.namespace, &a.name).cmp(&(&b.kind, &b.namespace, &b.name))
    });
    findings
}
