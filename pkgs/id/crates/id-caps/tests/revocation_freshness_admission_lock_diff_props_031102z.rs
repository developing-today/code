#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `revocation_freshness`,
//! `admission_lock`, and `lock_diff` (run `20261223-031102z`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, NoLocks, Verb, evaluate, validate_lock,
};
use id_caps::lock_diff::{LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_caps::world_scopes::WorldScopes;
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn sample_facts(
    agent: [u8; 32],
    role: Option<&str>,
    tag: Option<&str>,
    has_join: bool,
) -> AdmissionFacts {
    let mut roles = BTreeSet::new();
    if let Some(r) = role {
        roles.insert(r.to_owned());
    }
    let mut tags = BTreeSet::new();
    if let Some(t) = tag {
        tags.insert(t.to_owned());
    }
    AdmissionFacts {
        agent,
        keys: BTreeSet::new(),
        roles,
        tags,
        members: BTreeSet::new(),
        scopes: if has_join {
            Some(WorldScopes::JOIN)
        } else {
            None
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FreshnessContract::stricter_of` is commutative, idempotent, takes the
    /// minimum `max_age_secs` and maximum relation mark, and `decide` enforces
    /// `NeverConfirmed`, `ConfirmedInFuture`, `Stale`, and `Behind` accurately.
    #[test]
    fn revocation_freshness_contract_composition_and_decision_invariants(
        ttl_a in 1u64..3600,
        ttl_b in 1u64..3600,
        mark_a in 1u64..500,
        mark_b in 1u64..500,
        observed_mark in 0u64..600,
        confirmed_at in 1_000u64..10_000,
        delta in 0u64..4_000,
    ) {
        let ca = FreshnessContract::max_age(ttl_a).with_required(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(mark_a),
        )]));
        let cb = FreshnessContract::max_age(ttl_b).with_required(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(mark_b),
        )]));

        prop_assert_eq!(ca.stricter_of(&ca).unwrap(), ca.clone());

        let sab = ca.stricter_of(&cb).unwrap();
        let sba = cb.stricter_of(&ca).unwrap();
        prop_assert_eq!(&sab, &sba);
        prop_assert_eq!(sab.max_age_secs(), Some(ttl_a.min(ttl_b)));
        prop_assert!(sab.is_fail_closed());

        let min_ttl = ttl_a.min(ttl_b);
        let max_mark = mark_a.max(mark_b);
        let obs_frontier = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(observed_mark),
        )]);

        // Unconfirmed position with satisfied frontier must still refuse with NeverConfirmed.
        let unconf = PolicyPosition::unconfirmed(obs_frontier.clone());
        let unconf_dec = decide("ns", &sab, &unconf, confirmed_at);
        if observed_mark < max_mark {
            prop_assert!(matches!(unconf_dec, FreshnessDecision::Refuse(FreshnessRefusal::Behind { .. })), "expected FreshnessDecision");
        } else {
            prop_assert_eq!(unconf_dec, FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed));
        }

        // Confirmed position at `now = confirmed_at + delta`.
        let now = confirmed_at + delta;
        let conf = PolicyPosition::confirmed(obs_frontier.clone(), confirmed_at);
        let mut ns_map = NamespaceContracts::new();
        ns_map.declare("ns", sab.clone());
        let dec = ns_map.decide("ns", &conf, now);

        if observed_mark < max_mark {
            prop_assert!(matches!(dec, FreshnessDecision::Refuse(FreshnessRefusal::Behind { .. })), "expected FreshnessDecision");
        } else if delta > min_ttl {
            prop_assert_eq!(
                dec,
                FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: delta,
                    max_age_secs: min_ttl,
                })
            );
        } else {
            prop_assert!(matches!(dec, FreshnessDecision::Serve(ref pos) if pos.age_secs == Some(delta)));
        }

        // Clock skew (`now < confirmed_at`) with satisfied frontier refuses with ConfirmedInFuture.
        if observed_mark >= max_mark {
            let skew_dec = decide("ns", &sab, &conf, confirmed_at - 1);
            prop_assert_eq!(
                skew_dec,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at,
                    now: confirmed_at - 1,
                })
            );
        }
    }

    /// `admission_lock` verb round-trips, rejects `Not(Scope(_))` with
    /// `NegatedPresentedFact`, and evaluates `AllOf`/`AnyOf` boolean laws.
    #[test]
    fn admission_lock_validation_and_boolean_evaluation(
        verb in verb_strategy(),
        agent in any::<[u8; 32]>(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(Verb::from_name("not-a-verb"), None);

        // Negating a presented scope fact must fail validation.
        let bad_not_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&bad_not_scope), Err(LockError::NegatedPresentedFact));

        let facts = sample_facts(
            agent,
            if has_role { Some("member") } else { None },
            if has_tag { Some("vip") } else { None },
            true,
        );

        // Empty AllOf passes; empty AnyOf fails.
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let and_expr = LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("vip".to_owned()),
        ]);
        prop_assert!(validate_lock(&and_expr).is_ok());
        prop_assert_eq!(evaluate(&and_expr, &facts, &NoLocks).admitted, has_role && has_tag);

        let or_expr = LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("vip".to_owned()),
        ]);
        prop_assert!(validate_lock(&or_expr).is_ok());
        prop_assert_eq!(evaluate(&or_expr, &facts, &NoLocks).admitted, has_role || has_tag);
    }

    /// `lock_diff::diff_locks` is empty on identical `DomainLocks`, and
    /// `assess_effect` classifies adding an `AllOf` conjunct as never widening
    /// and adding an `AnyOf` disjunct as never narrowing.
    #[test]
    fn lock_diff_and_assess_effect_monotonicity(
        verb in verb_strategy(),
        agent_a in any::<[u8; 32]>(),
        agent_b in any::<[u8; 32]>(),
    ) {
        let base_expr = LockExpr::Role("member".to_owned());
        let tighter_expr = LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("vip".to_owned()),
        ]);
        let wider_expr = LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Tag("vip".to_owned()),
        ]);

        let mut base_locks: DomainLocks = BTreeMap::new();
        base_locks.insert(verb, base_expr.clone());

        let mut tighter_locks: DomainLocks = BTreeMap::new();
        tighter_locks.insert(verb, tighter_expr);

        let mut wider_locks: DomainLocks = BTreeMap::new();
        wider_locks.insert(verb, wider_expr);

        prop_assert!(diff_locks(&base_locks, &base_locks).is_empty());
        prop_assert_eq!(diff_locks(&base_locks, &tighter_locks).len(), 1);
        prop_assert_eq!(lock_or_pass(&base_locks, verb), base_expr);

        let probes = vec![
            sample_facts(agent_a, Some("member"), None, true),
            sample_facts(agent_a, Some("member"), Some("vip"), true),
            sample_facts(agent_b, None, Some("vip"), true),
            sample_facts(agent_b, None, None, false),
        ];

        prop_assert_eq!(assess_effect(&base_locks, &base_locks, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&base_locks, &tighter_locks, verb, &probes), LockEffect::Narrows);
        prop_assert_eq!(assess_effect(&base_locks, &wider_locks, verb, &probes), LockEffect::Widens);
    }
}
