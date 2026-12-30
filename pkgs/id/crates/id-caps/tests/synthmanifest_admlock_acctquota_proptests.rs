//! Property-based tests for `session_synth::manifest`, `admission_lock`, and `account_quota`.
//!
//! Covers storage scope policy narrowing & partition digest determinism,
//! admission lock validation/evaluation invariants, and account quota / fuel
//! rate window enforcement (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, scope_by_name, validate_lock,
};
use id_caps::session_synth::manifest::{StorageAccessMode, StorageScopeKind, StorageScopePolicy};
use proptest::prelude::*;

fn arb_scope() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(&Verb::ALL[..])
}

proptest! {
    #[test]
    fn storage_scope_policy_wire_roundtrip_and_narrowing(
        s1 in arb_scope(),
        s2 in arb_scope(),
        m1 in arb_mode(),
        m2 in arb_mode(),
        b1 in proptest::option::of(1_u64..1_000_000),
        b2 in proptest::option::of(1_u64..1_000_000),
        f1 in proptest::option::of(1_u64..10_000),
        f2 in proptest::option::of(1_u64..10_000),
        world_id in "[a-z0-9_-]{3,12}",
        user_pk in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(s1.wire_name()), Some(s1));
        prop_assert_eq!(StorageAccessMode::from_wire_name(m1.wire_name()), Some(m1));
        prop_assert_eq!(StorageScopeKind::from_wire_name("invalid-scope"), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name("invalid-mode"), None);

        let p1 = StorageScopePolicy::new(s1, m1, b1, f1);
        let p2 = StorageScopePolicy::new(s2, m2, b2, f2);
        prop_assert!(!p1.disclosure.is_empty());

        let n12 = p1.narrow(&p2);
        let n21 = p2.narrow(&p1);
        prop_assert_eq!(n12.scope, s1.min(s2));
        prop_assert_eq!(n12.mode, m1.min(m2));
        prop_assert_eq!(n12.scope, n21.scope);
        prop_assert_eq!(n12.mode, n21.mode);
        prop_assert_eq!(n12.max_bytes, n21.max_bytes);
        prop_assert_eq!(n12.max_files, n21.max_files);

        // Partition digest is deterministic for fixed inputs.
        let d1 = p1.partition_digest(&world_id, &user_pk);
        let d2 = p1.partition_digest(&world_id, &user_pk);
        prop_assert_eq!(d1, d2);

        let json = serde_json::to_string(&p1).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let back: StorageScopePolicy =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(back, p1);
    }

    #[test]
    fn admission_lock_verb_roundtrip_and_const_role_eval(
        verb in arb_verb(),
        role in "[a-z][a-z0-9_-]{0,15}",
        other_role in "[a-z][a-z0-9_-]{0,15}",
        agent in any::<[u8; 32]>(),
        flag in any::<bool>(),
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(verb.to_string(), verb.name());
        prop_assert!(scope_by_name("join").is_some());
        prop_assert!(scope_by_name("not_a_scope").is_none());

        let hex_key: String = agent.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert_eq!(decode_key_hex(&hex_key), Some(agent));
        prop_assert_eq!(decode_key_hex("short"), None);

        let const_expr = LockExpr::Const(flag);
        prop_assert_eq!(validate_lock(&const_expr), Ok(()));
        prop_assert_eq!(const_expr.depth(), 1);
        prop_assert_eq!(const_expr.node_count(), 1);

        let mut roles = BTreeSet::new();
        roles.insert(role.clone());
        let facts = AdmissionFacts {
            agent,
            keys: BTreeSet::new(),
            roles,
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: Some(verb.scope()),
        };

        let dec_const = evaluate(&const_expr, &facts, &NoLocks);
        prop_assert_eq!(dec_const.admitted, flag);

        let role_expr = LockExpr::Role(other_role.clone());
        prop_assert_eq!(validate_lock(&role_expr), Ok(()));
        let dec_role = evaluate(&role_expr, &facts, &NoLocks);
        prop_assert_eq!(dec_role.admitted, other_role == role);

        // Negating a subject-presented Scope is refused by validate_lock.
        let bad_not_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert!(validate_lock(&bad_not_scope).is_err());
    }

    #[test]
    fn account_quotas_and_fuel_rate_budget_invariants(
        max_worlds in 0_u32..100,
        max_storage in 0_u64..10_000_000,
        limit in 1_u64..10_000,
        charges in prop::collection::vec(0_u64..3_000, 1..12),
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        let valid = max_worlds > 0 && max_storage > 0 && limit > 0;
        prop_assert_eq!(quotas.validate().is_ok(), valid);

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let mut expected_in_window = 0_u64;
        let mut expected_total = 0_u64;
        let mut expected_refusals = 0_u64;

        for fuel in charges {
            let res = budget.try_charge(t0, fuel);
            if expected_in_window.saturating_add(fuel) <= limit {
                prop_assert!(res.is_ok());
                expected_in_window += fuel;
                expected_total += fuel;
            } else {
                prop_assert!(res.is_err());
                expected_refusals += 1;
            }
            prop_assert_eq!(budget.charged_in_window(), expected_in_window);
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }

        // Advancing past FUEL_RATE_WINDOW resets the window charge cleanly.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert!(budget.try_charge(t1, limit).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
    }
}
