//! Admission-lock change diffs (#21488, IDEA-0548).
//!
//! The lock core ([`crate::admission_lock`]) validates and evaluates
//! the locks one domain holds, and slices in id-worlds journal lock
//! edits and serve them over wire frames. What an operator still
//! cannot see is what a proposed edit *does* before it is journaled.
//! This module answers that, purely:
//!
//! - [`diff_locks`] compares the previous and next [`DomainLocks`] of
//!   one domain and reports, per verb, whether the lock was added,
//!   removed or changed, with before/after node counts and depths.
//! - [`assess_effect`] classifies the effect of one verb's change
//!   against a caller-supplied set of probe [`AdmissionFacts`]: a
//!   change **narrows** when a probe that passed before fails now,
//!   **widens** when a probe that failed before passes now, is
//!   **mixed** when both happen, and **neutral** when every probe
//!   decides the same both ways (for example a reordered `any-of`).
//!
//! Evaluation reuses the core's fail-closed
//! [`evaluate`](crate::admission_lock::evaluate) with a [`NoLocks`]
//! resolver: a probe diff never follows indirect locks, so a change
//! whose effect runs through another domain's lock reports only its
//! local effect. A verb with no lock is treated as an always-passing
//! lock, because the lock leg can only narrow what the host's scope
//! check already allowed. Pure and I/O-free: no journal, wire or CLI
//! change.

use crate::admission_lock::{evaluate, AdmissionFacts, DomainLocks, LockExpr, NoLocks, Verb};

/// How one verb's lock changed between two lock sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockChange {
    /// The verb had no lock before and has one now.
    Added {
        /// The verb.
        verb: Verb,
        /// Node count of the new lock.
        nodes: usize,
        /// Depth of the new lock.
        depth: usize,
    },
    /// The verb had a lock before and has none now.
    Removed {
        /// The verb.
        verb: Verb,
        /// Node count of the removed lock.
        nodes: usize,
        /// Depth of the removed lock.
        depth: usize,
    },
    /// The verb has a lock in both sets and they differ.
    Changed {
        /// The verb.
        verb: Verb,
        /// Node count before.
        before_nodes: usize,
        /// Node count after.
        after_nodes: usize,
        /// Depth before.
        before_depth: usize,
        /// Depth after.
        after_depth: usize,
    },
}

impl LockChange {
    /// The verb this change is about.
    #[must_use]
    pub fn verb(&self) -> Verb {
        match self {
            Self::Added { verb, .. } | Self::Removed { verb, .. } | Self::Changed { verb, .. } => {
                *verb
            }
        }
    }

    /// Whether this change added a lock where none existed before.
    #[must_use]
    pub const fn is_added(&self) -> bool {
        matches!(self, Self::Added { .. })
    }

    /// Whether this change removed a previously configured lock.
    #[must_use]
    pub const fn is_removed(&self) -> bool {
        matches!(self, Self::Removed { .. })
    }

    /// Whether this change modified an existing lock in place.
    #[must_use]
    pub const fn is_changed(&self) -> bool {
        matches!(self, Self::Changed { .. })
    }

    /// Stable machine-readable change kind (`"added"`, `"removed"`, or `"changed"`).
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Added { .. } => "added",
            Self::Removed { .. } => "removed",
            Self::Changed { .. } => "changed",
        }
    }

    /// Node count of the lock before the change, or `None` when added.
    #[must_use]
    pub const fn before_nodes(&self) -> Option<usize> {
        match self {
            Self::Added { .. } => None,
            Self::Removed { nodes, .. } => Some(*nodes),
            Self::Changed { before_nodes, .. } => Some(*before_nodes),
        }
    }

    /// Node count of the lock after the change, or `None` when removed.
    #[must_use]
    pub const fn after_nodes(&self) -> Option<usize> {
        match self {
            Self::Added { nodes, .. } => Some(*nodes),
            Self::Removed { .. } => None,
            Self::Changed { after_nodes, .. } => Some(*after_nodes),
        }
    }

    /// Nesting depth of the lock before the change, or `None` when added.
    #[must_use]
    pub const fn before_depth(&self) -> Option<usize> {
        match self {
            Self::Added { .. } => None,
            Self::Removed { depth, .. } => Some(*depth),
            Self::Changed { before_depth, .. } => Some(*before_depth),
        }
    }

    /// Nesting depth of the lock after the change, or `None` when removed.
    #[must_use]
    pub const fn after_depth(&self) -> Option<usize> {
        match self {
            Self::Added { depth, .. } => Some(*depth),
            Self::Removed { .. } => None,
            Self::Changed { after_depth, .. } => Some(*after_depth),
        }
    }
}

/// Compare two lock sets for one domain.
///
/// The result is in verb order (the [`DomainLocks`] key order) and
/// contains one entry per verb whose lock was added, removed or
/// changed; unchanged verbs are omitted.
#[must_use]
pub fn diff_locks(before: &DomainLocks, after: &DomainLocks) -> Vec<LockChange> {
    let mut verbs: Vec<Verb> = before.keys().chain(after.keys()).copied().collect();
    verbs.sort_unstable();
    verbs.dedup();
    let mut out = Vec::new();
    for verb in verbs {
        match (before.get(&verb), after.get(&verb)) {
            (None, Some(lock)) => out.push(LockChange::Added {
                verb,
                nodes: lock.node_count(),
                depth: lock.depth(),
            }),
            (Some(lock), None) => out.push(LockChange::Removed {
                verb,
                nodes: lock.node_count(),
                depth: lock.depth(),
            }),
            (Some(old), Some(new)) if old != new => out.push(LockChange::Changed {
                verb,
                before_nodes: old.node_count(),
                after_nodes: new.node_count(),
                before_depth: old.depth(),
                after_depth: new.depth(),
            }),
            _ => {}
        }
    }
    out
}

/// The admission effect of one verb's lock change over a probe set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockEffect {
    /// At least one probe now passes that failed before, none reverse.
    Widens,
    /// At least one probe now fails that passed before, none reverse.
    Narrows,
    /// Some probes widen and others narrow.
    Mixed,
    /// Every probe decides the same both ways.
    Neutral,
}

impl LockEffect {
    /// Whether at least one probe that failed before now passes (`Widens` or `Mixed`).
    #[must_use]
    pub const fn is_widening(self) -> bool {
        matches!(self, Self::Widens | Self::Mixed)
    }

    /// Whether at least one probe that passed before now fails (`Narrows` or `Mixed`).
    #[must_use]
    pub const fn is_narrowing(self) -> bool {
        matches!(self, Self::Narrows | Self::Mixed)
    }

    /// Whether every probe decided the same before and after (`Neutral`).
    #[must_use]
    pub const fn is_neutral(self) -> bool {
        matches!(self, Self::Neutral)
    }

    /// Stable machine-readable effect label (`"widens"`, `"narrows"`, `"mixed"`, `"neutral"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Widens => "widens",
            Self::Narrows => "narrows",
            Self::Mixed => "mixed",
            Self::Neutral => "neutral",
        }
    }
}

/// Classify the effect of changing `verb`'s lock from the `before`
/// set to the `after` set, over `probes`.
///
/// A missing lock counts as always passing. Indirect locks are not
/// followed ([`NoLocks`]), matching the module docs.
#[must_use]
pub fn assess_effect(
    before: &DomainLocks,
    after: &DomainLocks,
    verb: Verb,
    probes: &[AdmissionFacts],
) -> LockEffect {
    let admitted = |set: &DomainLocks, facts: &AdmissionFacts| -> bool {
        match set.get(&verb) {
            None => true,
            Some(lock) => evaluate(lock, facts, &NoLocks).admitted,
        }
    };
    let mut widens = false;
    let mut narrows = false;
    for probe in probes {
        match (admitted(before, probe), admitted(after, probe)) {
            (false, true) => widens = true,
            (true, false) => narrows = true,
            _ => {}
        }
    }
    match (widens, narrows) {
        (true, true) => LockEffect::Mixed,
        (true, false) => LockEffect::Widens,
        (false, true) => LockEffect::Narrows,
        (false, false) => LockEffect::Neutral,
    }
}

/// Render a lock for probe-free summaries: the constant expression
/// used when a set has no lock for a verb.
#[must_use]
pub fn lock_or_pass(set: &DomainLocks, verb: Verb) -> LockExpr {
    set.get(&verb).cloned().unwrap_or(LockExpr::Const(true))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::admission_lock::DomainLocks;
    use std::collections::BTreeSet;

    fn role(r: &str) -> LockExpr {
        LockExpr::Role(r.into())
    }

    fn facts_with_role(r: &str) -> AdmissionFacts {
        let mut roles = BTreeSet::new();
        roles.insert(r.to_string());
        AdmissionFacts {
            roles,
            ..AdmissionFacts::default()
        }
    }

    fn set(pairs: &[(Verb, LockExpr)]) -> DomainLocks {
        pairs.iter().cloned().collect()
    }

    #[test]
    fn diff_reports_added_removed_and_changed_in_verb_order() {
        let before = set(&[
            (Verb::Enter, LockExpr::Const(true)),
            (Verb::Speak, role("member")),
            (Verb::Build, role("builder")),
        ]);
        let after = set(&[
            (Verb::Speak, role("moderator")),
            (Verb::Build, role("builder")),
            (Verb::Use, LockExpr::AllOf(vec![role("member"), LockExpr::Const(true)])),
        ]);
        let diff = diff_locks(&before, &after);
        assert_eq!(diff.len(), 3);
        assert_eq!(
            diff[0],
            LockChange::Removed {
                verb: Verb::Enter,
                nodes: 1,
                depth: 1,
            }
        );
        // Verb order is the enum's declared order: Enter, Use, Speak.
        assert_eq!(
            diff[1],
            LockChange::Added {
                verb: Verb::Use,
                nodes: 3,
                depth: 2,
            }
        );
        assert_eq!(
            diff[2],
            LockChange::Changed {
                verb: Verb::Speak,
                before_nodes: 1,
                after_nodes: 1,
                before_depth: 1,
                after_depth: 1,
            }
        );
        assert!(diff_locks(&before, &before).is_empty());
    }

    #[test]
    fn adding_a_role_requirement_narrows_and_removing_it_widens() {
        let open = set(&[]);
        let gated = set(&[(Verb::Speak, role("moderator"))]);
        let probes = vec![facts_with_role("moderator"), facts_with_role("guest")];
        assert_eq!(
            assess_effect(&open, &gated, Verb::Speak, &probes),
            LockEffect::Narrows
        );
        assert_eq!(
            assess_effect(&gated, &open, Verb::Speak, &probes),
            LockEffect::Widens
        );
    }

    #[test]
    fn reordering_an_any_of_is_a_structural_change_but_neutral() {
        let before = set(&[(
            Verb::Enter,
            LockExpr::AnyOf(vec![role("a"), role("b")]),
        )]);
        let after = set(&[(
            Verb::Enter,
            LockExpr::AnyOf(vec![role("b"), role("a")]),
        )]);
        assert_eq!(diff_locks(&before, &after).len(), 1);
        let probes = vec![
            facts_with_role("a"),
            facts_with_role("b"),
            facts_with_role("c"),
        ];
        assert_eq!(
            assess_effect(&before, &after, Verb::Enter, &probes),
            LockEffect::Neutral
        );
    }

    #[test]
    fn swapping_roles_is_mixed_and_lock_or_pass_defaults_open() {
        let before = set(&[(Verb::Build, role("a"))]);
        let after = set(&[(Verb::Build, role("b"))]);
        let probes = vec![facts_with_role("a"), facts_with_role("b")];
        assert_eq!(
            assess_effect(&before, &after, Verb::Build, &probes),
            LockEffect::Mixed
        );
        assert_eq!(lock_or_pass(&before, Verb::Enter), LockExpr::Const(true));
        assert_eq!(lock_or_pass(&before, Verb::Build), role("a"));
    }

    #[test]
    fn change_and_effect_predicates_and_accessors() {
        let added = LockChange::Added {
            verb: Verb::Use,
            nodes: 3,
            depth: 2,
        };
        assert!(added.is_added());
        assert!(!added.is_removed());
        assert!(!added.is_changed());
        assert_eq!(added.kind_name(), "added");
        assert_eq!(added.before_nodes(), None);
        assert_eq!(added.after_nodes(), Some(3));
        assert_eq!(added.before_depth(), None);
        assert_eq!(added.after_depth(), Some(2));

        let removed = LockChange::Removed {
            verb: Verb::Enter,
            nodes: 1,
            depth: 1,
        };
        assert!(removed.is_removed());
        assert_eq!(removed.kind_name(), "removed");
        assert_eq!(removed.before_nodes(), Some(1));
        assert_eq!(removed.after_nodes(), None);
        assert_eq!(removed.before_depth(), Some(1));
        assert_eq!(removed.after_depth(), None);

        let changed = LockChange::Changed {
            verb: Verb::Speak,
            before_nodes: 2,
            after_nodes: 4,
            before_depth: 1,
            after_depth: 3,
        };
        assert!(changed.is_changed());
        assert_eq!(changed.kind_name(), "changed");
        assert_eq!(changed.before_nodes(), Some(2));
        assert_eq!(changed.after_nodes(), Some(4));
        assert_eq!(changed.before_depth(), Some(1));
        assert_eq!(changed.after_depth(), Some(3));

        assert!(LockEffect::Widens.is_widening());
        assert!(!LockEffect::Widens.is_narrowing());
        assert_eq!(LockEffect::Widens.as_str(), "widens");

        assert!(!LockEffect::Narrows.is_widening());
        assert!(LockEffect::Narrows.is_narrowing());
        assert_eq!(LockEffect::Narrows.as_str(), "narrows");

        assert!(LockEffect::Mixed.is_widening());
        assert!(LockEffect::Mixed.is_narrowing());
        assert_eq!(LockEffect::Mixed.as_str(), "mixed");

        assert!(LockEffect::Neutral.is_neutral());
        assert!(!LockEffect::Neutral.is_widening());
        assert!(!LockEffect::Neutral.is_narrowing());
        assert_eq!(LockEffect::Neutral.as_str(), "neutral");
    }
}
