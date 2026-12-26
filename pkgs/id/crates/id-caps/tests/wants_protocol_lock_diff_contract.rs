//! Contract tests pinning `id_caps::lock_diff` (#21488) against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, where `lock_diff` currently
//! has zero specification mentions.

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, LockRef, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use std::collections::BTreeSet;

fn role(name: &str) -> LockExpr {
    LockExpr::Role(String::from(name))
}

fn tag(name: &str) -> LockExpr {
    LockExpr::Tag(String::from(name))
}

fn facts_with_roles(names: &[&str]) -> AdmissionFacts {
    let mut roles = BTreeSet::new();
    for name in names {
        roles.insert(String::from(*name));
    }
    AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    }
}

fn facts_with_tags(names: &[&str]) -> AdmissionFacts {
    let mut tags = BTreeSet::new();
    for name in names {
        tags.insert(String::from(*name));
    }
    AdmissionFacts {
        tags,
        ..AdmissionFacts::default()
    }
}

fn locks(entries: &[(Verb, LockExpr)]) -> DomainLocks {
    entries.iter().cloned().collect()
}

#[test]
fn diff_locks_emits_changes_in_declared_verb_order_and_omits_unchanged() {
    let before = locks(&[
        (Verb::Delegate, role("owner")),
        (Verb::Build, role("builder")),
        (Verb::Speak, role("member")),
        (Verb::Enter, LockExpr::Const(true)),
    ]);
    let after = locks(&[
        (Verb::Build, role("builder")),
        (Verb::Speak, role("moderator")),
        (
            Verb::Use,
            LockExpr::AllOf(vec![role("member"), LockExpr::Not(Box::new(tag("muted")))]),
        ),
    ]);

    let changes = diff_locks(&before, &after);
    assert_eq!(changes.len(), 4);

    // Declared Verb order: Enter, Use, Speak, Build, Delegate.
    assert_eq!(
        changes[0],
        LockChange::Removed {
            verb: Verb::Enter,
            nodes: 1,
            depth: 1,
        }
    );
    assert_eq!(
        changes[1],
        LockChange::Added {
            verb: Verb::Use,
            nodes: 4,
            depth: 3,
        }
    );
    assert_eq!(
        changes[2],
        LockChange::Changed {
            verb: Verb::Speak,
            before_nodes: 1,
            after_nodes: 1,
            before_depth: 1,
            after_depth: 1,
        }
    );
    assert_eq!(
        changes[3],
        LockChange::Removed {
            verb: Verb::Delegate,
            nodes: 1,
            depth: 1,
        }
    );

    assert!(diff_locks(&before, &before).is_empty());
    assert!(diff_locks(&DomainLocks::new(), &DomainLocks::new()).is_empty());
}

#[test]
fn lock_change_predicates_kind_names_and_dimension_accessors() {
    let added = LockChange::Added {
        verb: Verb::Use,
        nodes: 4,
        depth: 3,
    };
    assert_eq!(added.verb(), Verb::Use);
    assert!(added.is_added());
    assert!(!added.is_removed());
    assert!(!added.is_changed());
    assert_eq!(added.kind_name(), "added");
    assert_eq!(added.before_nodes(), None);
    assert_eq!(added.after_nodes(), Some(4));
    assert_eq!(added.before_depth(), None);
    assert_eq!(added.after_depth(), Some(3));

    let removed = LockChange::Removed {
        verb: Verb::Delegate,
        nodes: 2,
        depth: 2,
    };
    assert_eq!(removed.verb(), Verb::Delegate);
    assert!(!removed.is_added());
    assert!(removed.is_removed());
    assert!(!removed.is_changed());
    assert_eq!(removed.kind_name(), "removed");
    assert_eq!(removed.before_nodes(), Some(2));
    assert_eq!(removed.after_nodes(), None);
    assert_eq!(removed.before_depth(), Some(2));
    assert_eq!(removed.after_depth(), None);

    let changed = LockChange::Changed {
        verb: Verb::Build,
        before_nodes: 1,
        after_nodes: 5,
        before_depth: 1,
        after_depth: 3,
    };
    assert_eq!(changed.verb(), Verb::Build);
    assert!(!changed.is_added());
    assert!(!changed.is_removed());
    assert!(changed.is_changed());
    assert_eq!(changed.kind_name(), "changed");
    assert_eq!(changed.before_nodes(), Some(1));
    assert_eq!(changed.after_nodes(), Some(5));
    assert_eq!(changed.before_depth(), Some(1));
    assert_eq!(changed.after_depth(), Some(3));
}

#[test]
fn lock_effect_predicates_and_stable_labels() {
    assert!(LockEffect::Widens.is_widening());
    assert!(!LockEffect::Widens.is_narrowing());
    assert!(!LockEffect::Widens.is_neutral());
    assert_eq!(LockEffect::Widens.as_str(), "widens");

    assert!(!LockEffect::Narrows.is_widening());
    assert!(LockEffect::Narrows.is_narrowing());
    assert!(!LockEffect::Narrows.is_neutral());
    assert_eq!(LockEffect::Narrows.as_str(), "narrows");

    assert!(LockEffect::Mixed.is_widening());
    assert!(LockEffect::Mixed.is_narrowing());
    assert!(!LockEffect::Mixed.is_neutral());
    assert_eq!(LockEffect::Mixed.as_str(), "mixed");

    assert!(!LockEffect::Neutral.is_widening());
    assert!(!LockEffect::Neutral.is_narrowing());
    assert!(LockEffect::Neutral.is_neutral());
    assert_eq!(LockEffect::Neutral.as_str(), "neutral");
}

#[test]
fn assess_effect_missing_lock_is_always_passing_and_empty_probes_are_neutral() {
    let open = DomainLocks::new();
    let gated = locks(&[(Verb::Speak, role("moderator"))]);
    let always_pass = locks(&[(Verb::Speak, LockExpr::Const(true))]);
    let empty_all_of = locks(&[(Verb::Speak, LockExpr::AllOf(Vec::new()))]);
    let empty_any_of = locks(&[(Verb::Speak, LockExpr::AnyOf(Vec::new()))]);

    let probes = vec![
        facts_with_roles(&["moderator"]),
        facts_with_roles(&["guest"]),
    ];

    assert_eq!(
        assess_effect(&open, &gated, Verb::Speak, &probes),
        LockEffect::Narrows
    );
    assert_eq!(
        assess_effect(&gated, &open, Verb::Speak, &probes),
        LockEffect::Widens
    );
    assert_eq!(
        assess_effect(&open, &always_pass, Verb::Speak, &probes),
        LockEffect::Neutral
    );
    assert_eq!(
        assess_effect(&open, &empty_all_of, Verb::Speak, &probes),
        LockEffect::Neutral
    );
    assert_eq!(
        assess_effect(&open, &empty_any_of, Verb::Speak, &probes),
        LockEffect::Narrows
    );
    assert_eq!(
        assess_effect(&open, &gated, Verb::Speak, &[]),
        LockEffect::Neutral
    );
}

#[test]
fn assess_effect_distinguishes_structural_reorder_from_semantic_mixed_change() {
    let before_any = locks(&[(
        Verb::Enter,
        LockExpr::AnyOf(vec![role("alpha"), role("beta")]),
    )]);
    let after_any = locks(&[(
        Verb::Enter,
        LockExpr::AnyOf(vec![role("beta"), role("alpha")]),
    )]);

    let structural_diff = diff_locks(&before_any, &after_any);
    assert_eq!(structural_diff.len(), 1);
    assert!(structural_diff[0].is_changed());

    let probes = vec![
        facts_with_roles(&["alpha"]),
        facts_with_roles(&["beta"]),
        facts_with_roles(&["gamma"]),
    ];
    assert_eq!(
        assess_effect(&before_any, &after_any, Verb::Enter, &probes),
        LockEffect::Neutral
    );

    let only_alpha = locks(&[(Verb::Build, role("alpha"))]);
    let only_beta = locks(&[(Verb::Build, role("beta"))]);
    assert_eq!(
        assess_effect(&only_alpha, &only_beta, Verb::Build, &probes),
        LockEffect::Mixed
    );
}

#[test]
fn assess_effect_handles_negated_tags_and_indirect_locks_fail_closed() {
    let open = DomainLocks::new();
    let block_muted = locks(&[(Verb::Speak, LockExpr::Not(Box::new(tag("muted"))))]);
    let tag_probes = vec![facts_with_tags(&["muted"]), facts_with_tags(&["verified"])];

    assert_eq!(
        assess_effect(&open, &block_muted, Verb::Speak, &tag_probes),
        LockEffect::Narrows
    );
    assert_eq!(
        assess_effect(&block_muted, &open, Verb::Speak, &tag_probes),
        LockEffect::Widens
    );

    // Indirect locks are evaluated with `NoLocks` and therefore fail closed locally.
    let indirect = locks(&[(
        Verb::Enter,
        LockExpr::Lock(LockRef {
            domain: String::from("parcel:stage"),
            verb: Verb::Enter,
        }),
    )]);
    let const_false = locks(&[(Verb::Enter, LockExpr::Const(false))]);

    assert_eq!(
        assess_effect(&open, &indirect, Verb::Enter, &tag_probes),
        LockEffect::Narrows
    );
    assert_eq!(
        assess_effect(&const_false, &indirect, Verb::Enter, &tag_probes),
        LockEffect::Neutral
    );
}

#[test]
fn lock_or_pass_defaults_absent_verbs_to_const_true() {
    let configured = locks(&[(Verb::Delegate, role("owner"))]);

    assert_eq!(
        lock_or_pass(&configured, Verb::Enter),
        LockExpr::Const(true)
    );
    assert_eq!(lock_or_pass(&configured, Verb::Use), LockExpr::Const(true));
    assert_eq!(
        lock_or_pass(&configured, Verb::Speak),
        LockExpr::Const(true)
    );
    assert_eq!(
        lock_or_pass(&configured, Verb::Build),
        LockExpr::Const(true)
    );
    assert_eq!(lock_or_pass(&configured, Verb::Delegate), role("owner"));
}
