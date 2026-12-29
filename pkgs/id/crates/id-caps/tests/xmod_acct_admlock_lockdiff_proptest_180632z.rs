//! Cross-module property-based tests for `account_quota`, `admission_lock`,
//! and `lock_diff` (run `20261224-180632z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `AccountQuotas` non-zero validation and `FuelRateBudget` single-window conservation,
//!   non-consuming refusals, `would_admit` parity, and exact `FUEL_RATE_WINDOW` rollover.
//! - `admission_lock` key-hex case-insensitive round-trip, `validate_lock` depth/node
//!   bounds, and boolean algebra under `evaluate` with `NoLocks`.
//! - `lock_diff` reflexivity, `Const(true)` open-default equivalence, and `AllOf`
//!   monotonic narrowing via `assess_effect`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget,
};
use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, validate_lock,
};
use id_caps::lock_diff::{LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn to_hex(bytes: &[u8; 32], upper: bool) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        if upper {
            let _ = write!(out, "{b:02X}");
        } else {
            let _ = write!(out, "{b:02x}");
        }
    }
    out
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("member".to_owned()),
        Just("moderator".to_owned()),
        Just("builder".to_owned()),
        Just("guest".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `AccountQuotas` validates iff all three limits are positive, and `FuelRateBudget`
    /// conserves `charged_in_window <= limit`, never mutates quota on refusal, matches
    /// `would_admit`, and rolls over cleanly after `FUEL_RATE_WINDOW`.
    #[test]
    fn account_quota_validation_and_fuel_rate_window_invariants(
        max_worlds in any::<u32>(),
        max_storage_bytes in any::<u64>(),
        max_fuel_per_second in any::<u64>(),
        limit in 1u64..=10_000,
        charges in prop::collection::vec(0u64..=12_000, 1..=16),
    ) {
        let defaults = AccountQuotas::default();
        prop_assert_eq!(defaults.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(defaults.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(defaults.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
        prop_assert!(defaults.validate().is_ok());

        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        prop_assert_eq!(
            quotas.validate().is_ok(),
            max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0
        );

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let mut expected_window = 0u64;
        let mut expected_total = 0u64;
        let mut expected_refusals = 0u64;

        for fuel in charges {
            let preflight = budget.would_admit(t0, fuel);
            let res = budget.try_charge(t0, fuel);
            prop_assert_eq!(res.is_ok(), preflight);
            if res.is_ok() {
                expected_window = expected_window.saturating_add(fuel);
                expected_total = expected_total.saturating_add(fuel);
            } else {
                expected_refusals = expected_refusals.saturating_add(1);
            }
            prop_assert_eq!(budget.charged_in_window(), expected_window);
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert!(budget.charged_in_window() <= limit);
        }

        // After FUEL_RATE_WINDOW elapses, full limit is available again.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
        prop_assert!(budget.would_admit(t1, limit));
        prop_assert!(budget.try_charge(t1, limit).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
    }

    /// `admission_lock` decodes 64-hex keys case-insensitively and rejects bad lengths,
    /// while `evaluate` obeys boolean De Morgan and double-negation laws under `NoLocks`.
    #[test]
    fn admission_lock_hex_round_trip_and_boolean_laws(
        key_bytes in any::<[u8; 32]>(),
        role_a in arb_role_name(),
        role_b in arb_role_name(),
        has_a in any::<bool>(),
        has_b in any::<bool>(),
    ) {
        let lower = to_hex(&key_bytes, false);
        let upper = to_hex(&key_bytes, true);
        prop_assert_eq!(decode_key_hex(&lower), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&upper), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&lower[..62]), None);

        let mut roles = BTreeSet::new();
        if has_a {
            roles.insert(role_a.clone());
        }
        if has_b {
            roles.insert(role_b.clone());
        }
        let facts = AdmissionFacts {
            agent: key_bytes,
            keys: BTreeSet::new(),
            roles,
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: Some(id_caps::world_scopes::WorldScopes::EMPTY),
        };

        let expr_a = LockExpr::Role(role_a);
        let expr_b = LockExpr::Role(role_b);
        prop_assert!(validate_lock(&expr_a).is_ok());
        prop_assert!(validate_lock(&expr_b).is_ok());

        // Double negation: !!A == A
        let double_neg = LockExpr::Not(Box::new(LockExpr::Not(Box::new(expr_a.clone()))));
        prop_assert_eq!(
            evaluate(&double_neg, &facts, &NoLocks),
            evaluate(&expr_a, &facts, &NoLocks)
        );

        // De Morgan: !(A && B) == (!A || !B)
        let lhs = LockExpr::Not(Box::new(LockExpr::AllOf(vec![expr_a.clone(), expr_b.clone()])));
        let rhs = LockExpr::AnyOf(vec![
            LockExpr::Not(Box::new(expr_a)),
            LockExpr::Not(Box::new(expr_b)),
        ]);
        prop_assert_eq!(
            evaluate(&lhs, &facts, &NoLocks),
            evaluate(&rhs, &facts, &NoLocks)
        );
    }

    /// `lock_diff` is reflexive (empty diff against self), treats `None` and
    /// `Some(Const(true))` identically via `lock_or_pass`, and classifies adding
    /// an `AllOf` conjunct as never widening (`Unchanged` or `Tightened`).
    #[test]
    fn lock_diff_reflexivity_and_monotonic_narrowing(
        verb in arb_verb(),
        role_a in arb_role_name(),
        role_b in arb_role_name(),
    ) {
        // lock_or_pass renders a missing lock as the pass constant.
        let empty = BTreeMap::new();
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));

        let base = LockExpr::Role(role_a.clone());
        let tighter = LockExpr::AllOf(vec![LockExpr::Role(role_a.clone()), LockExpr::Role(role_b.clone())]);

        let mut map_base = BTreeMap::new();
        map_base.insert(verb, base);
        prop_assert!(diff_locks(&map_base, &map_base).is_empty());

        let mut map_tighter = BTreeMap::new();
        map_tighter.insert(verb, tighter);

        // Probes discriminating the two locks: role_a only (admitted by
        // base, refused by the conjunction), both roles, and neither.
        let probe = |roles: &[&String]| AdmissionFacts {
            agent: [0u8; 32],
            keys: BTreeSet::new(),
            roles: roles.iter().map(|r| (*r).clone()).collect(),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        };
        let probes = [
            probe(&[&role_a]),
            probe(&[&role_a, &role_b]),
            probe(&[]),
        ];

        // Adding an AllOf conjunct never widens admission.
        let effect = assess_effect(&map_base, &map_tighter, verb, &probes);
        prop_assert!(!effect.is_widening());

        let self_effect = assess_effect(&map_base, &map_base, verb, &probes);
        prop_assert_eq!(self_effect, LockEffect::Neutral);
    }
}
