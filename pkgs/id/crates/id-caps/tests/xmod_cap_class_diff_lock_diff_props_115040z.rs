//! Cross-module property-based tests for `cap_class`, `cap_diff`,
//! and `lock_diff` (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_class::{
    CAP_CLASSES, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::lock_diff::{LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const TEST_CAPS: &[&str] = &["world.info", "records.read", "chat.say", "time.tick"];

fn sample_probe(agent_byte: u8) -> AdmissionFacts {
    AdmissionFacts {
        agent: [agent_byte; 32],
        keys: BTreeSet::new(),
        roles: BTreeSet::new(),
        tags: BTreeSet::new(),
        members: BTreeSet::new(),
        scopes: None,
    }
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    (0_usize..Verb::ALL.len()).prop_map(|i| Verb::ALL[i])
}

proptest! {
    #[test]
    fn prop_cap_class_table_lookup_and_fail_closed_unknown(
        idx in 0_usize..CAP_CLASSES.len(),
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);

        let fake_id = format!("nonexistent.class.{unknown_suffix}");
        prop_assert_eq!(cap_class(&fake_id), None);
        prop_assert!(!is_known_cap_class(&fake_id));
        let resolved = resolve_cap_class(&fake_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());

        let unknown_provider = PROVIDER_REGISTRY.class_for_name(&fake_id);
        prop_assert_eq!(unknown_provider.id, CLASS_UNKNOWN);
        prop_assert!(unknown_provider.disclosing());
    }

    #[test]
    fn prop_cap_diff_subsumption_reflexive_and_maximal_idempotent(
        mask_a in 0_u8..=15_u8,
        mask_b in 0_u8..=15_u8,
    ) {
        let pool: Vec<&str> = CAP_CLASSES.iter().take(4).map(|c| c.id).collect();
        let set_a: BTreeSet<&str> = pool
            .iter()
            .enumerate()
            .filter(|(i, _)| (mask_a & (1_u8 << i)) != 0)
            .map(|(_, c)| *c)
            .collect();
        let set_b: BTreeSet<&str> = pool
            .iter()
            .enumerate()
            .filter(|(i, _)| (mask_b & (1_u8 << i)) != 0)
            .map(|(_, c)| *c)
            .collect();

        for c in &set_a {
            prop_assert!(subsumes(c, c));
            prop_assert!(covered_by(&set_a, c));
        }

        let max_a = maximal_classes(&set_a);
        prop_assert!(max_a.is_subset(&set_a));
        prop_assert_eq!(maximal_classes(&max_a), max_a);

        // Comparing a set against itself is always silent.
        let self_diff = compare(&set_a, &set_a);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());

        let diff = compare(&set_a, &set_b);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.len(), diff.new_classes.len());

        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn prop_cap_diff_message_set_monotone_and_fail_closed_unknown(
        mask in 0_u8..=15_u8,
        unknown_cap in "unregistered\\.cap\\.[a-z]{3,8}",
    ) {
        let base_req: BTreeSet<String> = TEST_CAPS
            .iter()
            .enumerate()
            .filter(|(i, _)| (mask & (1_u8 << i)) != 0)
            .map(|(_, s)| (*s).to_owned())
            .collect();
        let empty_opt = BTreeSet::new();

        let base_msgs = message_set(&PROVIDER_REGISTRY, &base_req, &empty_opt);

        let mut with_unknown = base_req.clone();
        with_unknown.insert(unknown_cap);
        let unknown_msgs = message_set(&PROVIDER_REGISTRY, &with_unknown, &empty_opt);

        prop_assert!(unknown_msgs.contains(CLASS_UNKNOWN));
        for msg in &base_msgs {
            prop_assert!(unknown_msgs.contains(msg));
        }
    }

    #[test]
    fn prop_lock_diff_symmetry_and_assess_effect_classifications(
        verb in arb_verb(),
        before_val in prop::option::of(any::<bool>()),
        after_val in prop::option::of(any::<bool>()),
        agent_byte in 1_u8..=254_u8,
    ) {
        let mut before = DomainLocks::new();
        if let Some(v) = before_val {
            before.insert(verb, LockExpr::Const(v));
        }
        let mut after = DomainLocks::new();
        if let Some(v) = after_val {
            after.insert(verb, LockExpr::Const(v));
        }

        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert_eq!(diff_locks(&before, &after).len(), diff_locks(&after, &before).len());

        if before_val.is_none() {
            prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(true));
        }

        let probes = [sample_probe(agent_byte)];
        let effect = assess_effect(&before, &after, verb, &probes);
        let b_pass = before_val.unwrap_or(true);
        let a_pass = after_val.unwrap_or(true);
        let expected = match (b_pass, a_pass) {
            (true, false) => LockEffect::Narrows,
            (false, true) => LockEffect::Widens,
            _ => LockEffect::Neutral,
        };
        prop_assert_eq!(effect, expected);
        prop_assert_eq!(effect.is_narrowing(), expected == LockEffect::Narrows);
        prop_assert_eq!(effect.is_widening(), expected == LockEffect::Widens);
        prop_assert_eq!(effect.is_neutral(), expected == LockEffect::Neutral);
    }

    #[test]
    fn prop_xmod_class_diff_and_lock_diff_narrowing_agreement(
        wide_mask in 1_u8..=15_u8,
        drop_bit in 0_u8..4_u8,
        verb in arb_verb(),
    ) {
        let wide_caps: BTreeSet<String> = TEST_CAPS
            .iter()
            .enumerate()
            .filter(|(i, _)| (wide_mask & (1_u8 << i)) != 0)
            .map(|(_, s)| (*s).to_owned())
            .collect();
        let narrow_mask = wide_mask & !(1_u8 << drop_bit);
        let narrow_caps: BTreeSet<String> = TEST_CAPS
            .iter()
            .enumerate()
            .filter(|(i, _)| (narrow_mask & (1_u8 << i)) != 0)
            .map(|(_, s)| (*s).to_owned())
            .collect();

        let empty_opt = BTreeSet::new();
        let wide_msgs = message_set(&PROVIDER_REGISTRY, &wide_caps, &empty_opt);
        let narrow_msgs = message_set(&PROVIDER_REGISTRY, &narrow_caps, &empty_opt);

        // Dropping capabilities never triggers a widening capability diff.
        let cap_diff = compare(&wide_msgs, &narrow_msgs);
        prop_assert!(cap_diff.is_silent());

        // Adding a deny-all lock on `verb` is simultaneously reported as added and narrowing.
        let before_locks = DomainLocks::new();
        let mut after_locks = DomainLocks::new();
        after_locks.insert(verb, LockExpr::Const(false));
        let changes = diff_locks(&before_locks, &after_locks);
        prop_assert_eq!(changes.len(), 1);
        prop_assert!(changes[0].is_added());
        prop_assert_eq!(changes[0].verb(), verb);

        let probes = [sample_probe(9)];
        let effect = assess_effect(&before_locks, &after_locks, verb, &probes);
        prop_assert!(effect.is_narrowing());
    }
}
