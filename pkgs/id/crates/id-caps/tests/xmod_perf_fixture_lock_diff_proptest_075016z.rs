//! Cross-module property-based tests for `platform_performance_fixture` and
//! `lock_diff` (`Refs #4403`, `Refs #25105`).
//!
//! Verifies deterministic `EcsWorkloadFixture` validation, closed-form batch
//! checksums, SHA-256 digest uniqueness, `diff_locks` symmetry/reversibility,
//! and `assess_effect` monotonicity, duality, and reorder neutrality.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use proptest::prelude::*;

fn facts_with_roles(agent_byte: u8, roles: &[&str]) -> AdmissionFacts {
    AdmissionFacts {
        agent: [agent_byte; 32],
        keys: BTreeSet::new(),
        roles: roles.iter().map(|r| (*r).to_owned()).collect(),
        tags: BTreeSet::new(),
        members: BTreeSet::new(),
        scopes: None,
    }
}

fn verb_from_idx(idx: u8) -> Verb {
    match idx % 5 {
        0 => Verb::Enter,
        1 => Verb::Use,
        2 => Verb::Speak,
        3 => Verb::Build,
        _ => Verb::Delegate,
    }
}

proptest! {
    #[test]
    fn ecs_fixture_validation_closed_form_checksum_and_digest_uniqueness(
        entities in 1u64..128u64,
        updates in 1u64..32u64,
        alt_entities in 1u64..128u64,
        alt_updates in 1u64..32u64,
    ) {
        prop_assert!(!ECS_WORKLOAD_FIXTURE_ID.is_empty());
        prop_assert!(!ECS_WORKLOAD_FIXTURE_VERSION.is_empty());

        // Zero work always fails closed.
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entities, 0), Err(PerformanceFixtureError::ZeroWork));

        // Arithmetic overflow boundaries always fail closed.
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, u64::MAX),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture_res = EcsWorkloadFixture::new(entities, updates);
        prop_assert!(fixture_res.is_ok());
        let Ok(fixture) = fixture_res else { return Ok(()); };

        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        // Digest is 64 lowercase hex chars and deterministic.
        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit()));

        if let Ok(alt) = EcsWorkloadFixture::new(alt_entities, alt_updates) {
            if (entities, updates) != (alt_entities, alt_updates) {
                prop_assert_ne!(d1, alt.digest());
            }
        }

        // Deterministic closed-form batch checksum.
        let expected = (0..entities).fold(0u64, |acc, id| {
            let vel = (id % 17) + 1;
            let final_pos = id.wrapping_add(updates.wrapping_mul(vel));
            acc.wrapping_add(final_pos)
        });
        let r1 = fixture.run_batch();
        let r2 = fixture.run_batch();
        prop_assert_eq!(r1, Ok(expected));
        prop_assert_eq!(r2, Ok(expected));
    }

    #[test]
    fn diff_locks_is_reflexive_and_invertible(
        verb_a in 0u8..5u8,
        verb_b in 0u8..5u8,
        role_a in "[a-z]{2,8}",
        role_b in "[a-z]{2,8}",
        include_before in any::<bool>(),
        include_after in any::<bool>(),
    ) {
        let va = verb_from_idx(verb_a);
        let vb = verb_from_idx(verb_b);

        let mut before: DomainLocks = BTreeMap::new();
        let mut after: DomainLocks = BTreeMap::new();
        if include_before {
            before.insert(va, LockExpr::Role(role_a.clone()));
        }
        if include_after {
            after.insert(
                vb,
                LockExpr::AllOf(vec![
                    LockExpr::Role(role_b.clone()),
                    LockExpr::Const(true),
                ]),
            );
        }

        // Reflexivity: diffing a lock set against itself is always empty.
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        // lock_or_pass falls back to Const(true) iff absent.
        if !before.contains_key(&Verb::Enter) {
            prop_assert_eq!(lock_or_pass(&before, Verb::Enter), LockExpr::Const(true));
        }

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Removed { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_added());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert!(r.is_removed());
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fnodes));
                    prop_assert_eq!(r.before_nodes(), Some(*rnodes));
                    prop_assert_eq!(r.after_nodes(), None);
                }
                (
                    LockChange::Removed { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Added { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_removed());
                    prop_assert!(r.is_added());
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert!(f.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                }
                _ => prop_assert!(false, "unexpected asymmetric diff pair: {:?} vs {:?}", f, r),
            }
        }
    }

    #[test]
    fn assess_effect_duality_mixed_and_anyof_reorder_neutrality(
        r1 in "[a-z]{3,8}",
        r2 in "[a-z]{3,8}",
        verb_idx in 0u8..5u8,
    ) {
        prop_assume!(r1 != r2);
        let verb = verb_from_idx(verb_idx);
        let probes = vec![
            facts_with_roles(1, &[&r1]),
            facts_with_roles(2, &[&r2]),
            facts_with_roles(3, &[]),
        ];

        // Adding a non-trivial lock narrows; removing it widens.
        let empty: DomainLocks = BTreeMap::new();
        let mut only_r1: DomainLocks = BTreeMap::new();
        only_r1.insert(verb, LockExpr::Role(r1.clone()));

        let add_eff = assess_effect(&empty, &only_r1, verb, &probes);
        let rem_eff = assess_effect(&only_r1, &empty, verb, &probes);
        prop_assert_eq!(add_eff, LockEffect::Narrows);
        prop_assert!(add_eff.is_narrowing());
        prop_assert!(!add_eff.is_widening());
        prop_assert_eq!(add_eff.as_str(), "narrows");

        prop_assert_eq!(rem_eff, LockEffect::Widens);
        prop_assert!(rem_eff.is_widening());
        prop_assert!(!rem_eff.is_narrowing());
        prop_assert_eq!(rem_eff.as_str(), "widens");

        // Swapping disjoint roles is Mixed in both directions.
        let mut only_r2: DomainLocks = BTreeMap::new();
        only_r2.insert(verb, LockExpr::Role(r2.clone()));
        let swap_eff = assess_effect(&only_r1, &only_r2, verb, &probes);
        prop_assert_eq!(swap_eff, LockEffect::Mixed);
        prop_assert!(swap_eff.is_widening());
        prop_assert!(swap_eff.is_narrowing());
        prop_assert_eq!(swap_eff.as_str(), "mixed");

        // Reordering AnyOf children is Neutral.
        let mut order_ab: DomainLocks = BTreeMap::new();
        order_ab.insert(
            verb,
            LockExpr::AnyOf(vec![LockExpr::Role(r1.clone()), LockExpr::Role(r2.clone())]),
        );
        let mut order_ba: DomainLocks = BTreeMap::new();
        order_ba.insert(
            verb,
            LockExpr::AnyOf(vec![LockExpr::Role(r2), LockExpr::Role(r1)]),
        );
        let reorder_eff = assess_effect(&order_ab, &order_ba, verb, &probes);
        prop_assert_eq!(reorder_eff, LockEffect::Neutral);
        prop_assert!(reorder_eff.is_neutral());
        prop_assert_eq!(reorder_eff.as_str(), "neutral");
    }
}
