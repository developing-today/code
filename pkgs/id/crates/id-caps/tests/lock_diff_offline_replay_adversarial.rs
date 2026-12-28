//! Defensive offline-replay and adversarial boundary tests for
//! [`id_caps::lock_diff`].
//!
//! Covers deterministic verb-ordered structural diffing, accurate widening vs
//! narrowing vs mixed vs neutral classification over probe sets, empty-probe
//! neutrality, fail-open default lock semantics (`lock_or_pass`), and
//! replay order invariance (Refs #21488).

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};

fn role(name: &str) -> LockExpr {
    LockExpr::Role(name.to_owned())
}

fn facts_with_roles(names: &[&str]) -> AdmissionFacts {
    let roles: BTreeSet<String> = names.iter().map(|s| (*s).to_owned()).collect();
    AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    }
}

fn locks(pairs: &[(Verb, LockExpr)]) -> DomainLocks {
    pairs.iter().cloned().collect()
}

#[test]
fn removing_lock_widens_and_adding_restrictive_lock_narrows_with_exact_metadata() {
    let open = locks(&[]);
    let restricted = locks(&[(
        Verb::Speak,
        LockExpr::AllOf(vec![role("member"), role("verified")]),
    )]);

    let add_diff = diff_locks(&open, &restricted);
    assert_eq!(add_diff.len(), 1);
    let added = &add_diff[0];
    assert_eq!(added.verb(), Verb::Speak);
    assert!(added.is_added());
    assert!(!added.is_removed());
    assert!(!added.is_changed());
    assert_eq!(added.kind_name(), "added");
    assert_eq!(added.before_nodes(), None);
    assert_eq!(added.after_nodes(), Some(3));
    assert_eq!(added.before_depth(), None);
    assert_eq!(added.after_depth(), Some(2));

    let remove_diff = diff_locks(&restricted, &open);
    assert_eq!(remove_diff.len(), 1);
    let removed = &remove_diff[0];
    assert!(removed.is_removed());
    assert_eq!(removed.kind_name(), "removed");
    assert_eq!(removed.before_nodes(), Some(3));
    assert_eq!(removed.after_nodes(), None);
    assert_eq!(removed.before_depth(), Some(2));
    assert_eq!(removed.after_depth(), None);

    let probes = vec![
        facts_with_roles(&["member", "verified"]),
        facts_with_roles(&["member"]),
        facts_with_roles(&[]),
    ];
    let narrow_eff = assess_effect(&open, &restricted, Verb::Speak, &probes);
    assert_eq!(narrow_eff, LockEffect::Narrows);
    assert!(narrow_eff.is_narrowing());
    assert!(!narrow_eff.is_widening());
    assert!(!narrow_eff.is_neutral());
    assert_eq!(narrow_eff.as_str(), "narrows");

    let widen_eff = assess_effect(&restricted, &open, Verb::Speak, &probes);
    assert_eq!(widen_eff, LockEffect::Widens);
    assert!(widen_eff.is_widening());
    assert!(!widen_eff.is_narrowing());
    assert_eq!(widen_eff.as_str(), "widens");
}

#[test]
fn role_swap_is_classified_as_mixed_and_reports_both_widening_and_narrowing() {
    let before = locks(&[(Verb::Build, role("architect"))]);
    let after = locks(&[(Verb::Build, role("maintainer"))]);
    let probes = vec![
        facts_with_roles(&["architect"]),
        facts_with_roles(&["maintainer"]),
        facts_with_roles(&["guest"]),
    ];

    let diff = diff_locks(&before, &after);
    assert_eq!(
        diff,
        vec![LockChange::Changed {
            verb: Verb::Build,
            before_nodes: 1,
            after_nodes: 1,
            before_depth: 1,
            after_depth: 1,
        }]
    );
    assert!(diff[0].is_changed());
    assert_eq!(diff[0].kind_name(), "changed");

    let effect = assess_effect(&before, &after, Verb::Build, &probes);
    assert_eq!(effect, LockEffect::Mixed);
    assert!(effect.is_widening());
    assert!(effect.is_narrowing());
    assert!(!effect.is_neutral());
    assert_eq!(effect.as_str(), "mixed");
}

#[test]
fn empty_probe_set_and_semantically_equivalent_reordering_report_neutral() {
    let before = locks(&[(
        Verb::Enter,
        LockExpr::AnyOf(vec![role("alpha"), role("beta")]),
    )]);
    let after = locks(&[(
        Verb::Enter,
        LockExpr::AnyOf(vec![role("beta"), role("alpha")]),
    )]);

    // Structural change is detected, but semantic effect over exhaustive probes is Neutral.
    assert_eq!(diff_locks(&before, &after).len(), 1);
    let probes = vec![
        facts_with_roles(&["alpha"]),
        facts_with_roles(&["beta"]),
        facts_with_roles(&["alpha", "beta"]),
        facts_with_roles(&[]),
    ];
    let eff = assess_effect(&before, &after, Verb::Enter, &probes);
    assert_eq!(eff, LockEffect::Neutral);
    assert!(eff.is_neutral());
    assert!(!eff.is_widening());
    assert!(!eff.is_narrowing());
    assert_eq!(eff.as_str(), "neutral");

    // Empty probe slice is always Neutral even for a strict narrowing lock.
    let closed = locks(&[(Verb::Enter, LockExpr::Const(false))]);
    assert_eq!(
        assess_effect(&locks(&[]), &closed, Verb::Enter, &[]),
        LockEffect::Neutral
    );
}

#[test]
fn lock_or_pass_defaults_unconfigured_verbs_to_const_true_and_preserves_configured_locks() {
    let configured = locks(&[(Verb::Use, role("operator"))]);
    assert_eq!(lock_or_pass(&configured, Verb::Use), role("operator"));
    assert_eq!(
        lock_or_pass(&configured, Verb::Enter),
        LockExpr::Const(true)
    );
    assert_eq!(
        lock_or_pass(&configured, Verb::Speak),
        LockExpr::Const(true)
    );

    // Replacing an absent lock with Const(true) is a structural Addition but semantically Neutral.
    let explicit_open = locks(&[(Verb::Enter, LockExpr::Const(true))]);
    assert_eq!(diff_locks(&locks(&[]), &explicit_open).len(), 1);
    assert_eq!(
        assess_effect(
            &locks(&[]),
            &explicit_open,
            Verb::Enter,
            &[facts_with_roles(&[]), facts_with_roles(&["operator"])],
        ),
        LockEffect::Neutral
    );
}

#[test]
fn diff_locks_is_deterministic_and_invariant_across_repeated_offline_replays() {
    let before_1 = locks(&[
        (Verb::Build, role("builder")),
        (Verb::Enter, role("member")),
    ]);
    let before_2 = locks(&[
        (Verb::Enter, role("member")),
        (Verb::Build, role("builder")),
    ]);
    let after_1 = locks(&[
        (Verb::Speak, role("mod")),
        (Verb::Enter, LockExpr::Const(false)),
    ]);
    let after_2 = locks(&[
        (Verb::Enter, LockExpr::Const(false)),
        (Verb::Speak, role("mod")),
    ]);

    let d1 = diff_locks(&before_1, &after_1);
    let d2 = diff_locks(&before_2, &after_2);
    assert_eq!(d1, d2);
    assert_eq!(d1.len(), 3);
    // Strict verb ordering: Enter, Speak, Build.
    assert_eq!(d1[0].verb(), Verb::Enter);
    assert_eq!(d1[1].verb(), Verb::Speak);
    assert_eq!(d1[2].verb(), Verb::Build);
}
