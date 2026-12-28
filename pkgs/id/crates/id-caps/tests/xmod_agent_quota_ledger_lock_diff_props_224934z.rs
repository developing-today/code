//! Additive cross-module property tests for `id_caps::agent_quota_ledger` and
//! `id_caps::lock_diff` (Run 158, 224934z; Refs #20785, #4403, #25105).

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::agent_quota_ledger::{
    AgentQuotaLedger, LedgerCheckedOut, LedgerExhaustion, QuotaLedgerStore, spend_by_role,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn arb_quota(max: u64) -> impl Strategy<Value = Quota> {
    (0u64..=max, 0u64..=max, 0u64..=max).prop_map(|(frames, tool_calls, program_invocations)| {
        Quota {
            frames,
            tool_calls,
            program_invocations,
        }
    })
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        Just(LockExpr::Role("alpha".to_owned())),
        Just(LockExpr::Role("beta".to_owned())),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("alpha".to_owned()),
            LockExpr::Role("beta".to_owned()),
        ])),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("alpha".to_owned()),
            LockExpr::Role("beta".to_owned()),
        ])),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=4)
}

fn make_probes() -> Vec<AdmissionFacts> {
    let role_sets: [&[&str]; 4] = [&[], &["alpha"], &["beta"], &["alpha", "beta"]];
    role_sets
        .into_iter()
        .map(|roles| AdmissionFacts {
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            ..AdmissionFacts::default()
        })
        .collect()
}

proptest! {
    #[test]
    fn ledger_can_admit_matches_charge_and_is_pure(
        seed in any::<u8>(),
        budget in arb_quota(50),
        charge in arb_quota(60),
        t0 in 0u64..=10_000,
        dt in 0u64..=5_000,
        every_secs in 1u64..=500,
        replenish_amt in arb_quota(25),
        has_replenishment in any::<bool>(),
    ) {
        let class = QuotaClass {
            budget,
            replenishment: has_replenishment.then_some(Replenishment {
                every_secs,
                amount: replenish_amt,
            }),
        };
        let mut ledger = AgentQuotaLedger::open([seed; 32], "world-a", "worker", class, t0);
        let t1 = t0.saturating_add(dt);

        let before_snapshot = ledger.clone();
        let predicted = ledger.can_admit(t1, charge);
        // Asking can_admit must never mutate the ledger.
        prop_assert_eq!(&ledger, &before_snapshot);

        let spend_before = ledger.spend_at(t1);
        let result = ledger.charge(t1, charge);
        prop_assert_eq!(result.is_ok(), predicted);

        if let Err(exhaustion) = result {
            prop_assert!(!exhaustion.axis.is_empty());
            prop_assert_eq!(ledger.spend_at(t1), spend_before);
            prop_assert_eq!(exhaustion.replenishes_at.is_some(), has_replenishment);
        }
    }

    #[test]
    fn ledger_replenishment_cadence_and_backward_clock_invariants(
        seed in any::<u8>(),
        budget_calls in 2u64..=50,
        every_secs in 5u64..=200,
        regain_per_tick in 1u64..=10,
        ticks in 1u64..=8,
        t0 in 500u64..=5_000,
    ) {
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget_calls,
                program_invocations: 0,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: 0,
                    tool_calls: regain_per_tick,
                    program_invocations: 0,
                },
            }),
        };
        let mut ledger = AgentQuotaLedger::open([seed; 32], "world-cadence", "scout", class, t0);
        let full_charge = Quota {
            frames: 0,
            tool_calls: budget_calls,
            program_invocations: 0,
        };
        prop_assert_eq!(ledger.charge(t0, full_charge), Ok(()));
        prop_assert_eq!(ledger.spend_at(t0).tool_calls, budget_calls);

        // Backward clock regains nothing.
        prop_assert_eq!(ledger.spend_at(t0 - 1).tool_calls, budget_calls);
        // Strictly before first full period regains nothing.
        prop_assert_eq!(ledger.spend_at(t0 + every_secs - 1).tool_calls, budget_calls);

        // After `ticks` whole periods, spend drops by `ticks * regain_per_tick` (saturating at 0).
        let t_later = t0 + ticks * every_secs;
        let expected_spend = budget_calls.saturating_sub(regain_per_tick.saturating_mul(ticks));
        prop_assert_eq!(ledger.spend_at(t_later).tool_calls, expected_spend);

        // Reopen under a new role/budget adopts new metadata without resetting spend.
        let tighter = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: 1,
                program_invocations: 0,
            },
            replenishment: None,
        };
        ledger.reopen("auditor", tighter, t_later);
        prop_assert_eq!(ledger.role(), "auditor");
        prop_assert_eq!(ledger.budget().tool_calls, 1);
        prop_assert_eq!(ledger.spend_at(t_later).tool_calls, expected_spend);
    }

    #[test]
    fn store_exclusive_checkout_release_and_stale_generation_fencing(
        seed in any::<u8>(),
        budget_calls in 3u64..=30,
    ) {
        let agent = [seed; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget_calls,
                program_invocations: 0,
            },
            replenishment: None,
        };
        let one_call = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };
        let mut store = QuotaLedgerStore::new();

        let Ok(mut stale_handle) = store.open(agent, "w1", "worker", class, 100) else {
            return Err(TestCaseError::fail("initial store.open must succeed"));
        };
        prop_assert!(store.is_checked_out(&agent, "w1"));

        // Second concurrent open must be refused with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent, "w1", "worker", class, 101),
            Err(LedgerCheckedOut {
                agent_key: agent,
                world: "w1".to_owned(),
            })
        );

        // Charge on stale handle, then simulate orphan recovery via release.
        prop_assert_eq!(stale_handle.charge(101, one_call), Ok(()));
        let Some(released) = store.release(&agent, "w1") else {
            return Err(TestCaseError::fail("release of checked-out pair must return Some"));
        };
        prop_assert_eq!(released.spend_at(101).tool_calls, 0);
        prop_assert!(!store.is_checked_out(&agent, "w1"));
        prop_assert!(store.release(&agent, "w1").is_none());

        // Re-open under a new generation and bank two calls.
        let Ok(mut fresh_handle) = store.open(agent, "w1", "worker", class, 102) else {
            return Err(TestCaseError::fail("re-open after release must succeed"));
        };
        prop_assert_eq!(fresh_handle.charge(102, one_call), Ok(()));
        prop_assert_eq!(fresh_handle.charge(103, one_call), Ok(()));

        // Late close of stale handle must be ignored and leave fresh checkout intact.
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&agent, "w1"));

        // Closing the fresh handle succeeds and banks its 2 calls.
        prop_assert!(store.close(fresh_handle));
        prop_assert!(!store.is_checked_out(&agent, "w1"));
        prop_assert_eq!(
            store.spend_for_agent(&agent, "w1", 104).map(|q| q.tool_calls),
            Some(2)
        );
    }

    #[test]
    fn store_snapshot_restore_and_spend_by_role_consistency(
        s1 in any::<u8>(),
        s2 in any::<u8>(),
        c1 in 0u64..=10,
        c2 in 0u64..=10,
    ) {
        prop_assume!(s1 != s2);
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: 20,
                program_invocations: 0,
            },
            replenishment: None,
        };
        let mut store = QuotaLedgerStore::new();
        let Ok(mut l1) = store.open([s1; 32], "w", "archivist", class, 0) else {
            return Err(TestCaseError::fail("open l1 must succeed"));
        };
        let Ok(mut l2) = store.open([s2; 32], "w", "archivist", class, 0) else {
            return Err(TestCaseError::fail("open l2 must succeed"));
        };
        prop_assert_eq!(
            l1.charge(1, Quota { frames: 0, tool_calls: c1, program_invocations: 0 }),
            Ok(())
        );
        prop_assert_eq!(
            l2.charge(1, Quota { frames: 0, tool_calls: c2, program_invocations: 0 }),
            Ok(())
        );
        prop_assert!(store.close(l1));
        prop_assert!(store.close(l2));

        let Ok(snap) = serde_json::to_string(&store.ledgers()) else {
            return Err(TestCaseError::fail("ledgers snapshot must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<Vec<AgentQuotaLedger>>(&snap) else {
            return Err(TestCaseError::fail("ledgers snapshot must deserialize"));
        };
        let restored = QuotaLedgerStore::restore(decoded.clone());

        let store_totals = restored.spend_by_role(2);
        let mut slice_copy = decoded;
        let free_totals = spend_by_role(&mut slice_copy, 2);
        prop_assert_eq!(&store_totals, &free_totals);
        prop_assert_eq!(
            store_totals.get("archivist").map(|q| q.tool_calls),
            Some(c1 + c2)
        );
    }

    #[test]
    fn ledger_serde_json_roundtrip_and_deny_unknown_fields(
        seed in any::<u8>(),
        budget in arb_quota(20),
        now in 0u64..=10_000,
    ) {
        let class = QuotaClass {
            budget,
            replenishment: None,
        };
        let ledger = AgentQuotaLedger::open([seed; 32], "w-json", "role-json", class, now);

        let Ok(mut val) = serde_json::to_value(&ledger) else {
            return Err(TestCaseError::fail("AgentQuotaLedger must serialize"));
        };
        let Ok(rt) = serde_json::from_value::<AgentQuotaLedger>(val.clone()) else {
            return Err(TestCaseError::fail("AgentQuotaLedger must deserialize"));
        };
        prop_assert_eq!(rt, ledger);

        if let Some(obj) = val.as_object_mut() {
            obj.insert("rogue_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<AgentQuotaLedger>(val).is_err());

        let exhaustion = LedgerExhaustion {
            axis: "tool_calls".to_owned(),
            replenishes_at: Some(now.saturating_add(60)),
        };
        let Ok(mut ex_val) = serde_json::to_value(&exhaustion) else {
            return Err(TestCaseError::fail("LedgerExhaustion must serialize"));
        };
        let Ok(ex_rt) = serde_json::from_value::<LedgerExhaustion>(ex_val.clone()) else {
            return Err(TestCaseError::fail("LedgerExhaustion must deserialize"));
        };
        prop_assert_eq!(ex_rt, exhaustion);
        if let Some(obj) = ex_val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<LedgerExhaustion>(ex_val).is_err());
    }

    #[test]
    fn diff_locks_reflexive_antisymmetric_and_sorted_by_verb(
        a in arb_domain_locks(),
        b in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&a, &a).is_empty());

        let fwd = diff_locks(&a, &b);
        let rev = diff_locks(&b, &a);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strictly sorted by Verb with no duplicates.
        let mut seen = BTreeSet::new();
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert!(seen.insert(f.verb()));
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fn1, depth: fd1, .. },
                    LockChange::Removed { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                    prop_assert!(f.is_added() && !f.is_removed() && !f.is_changed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fn1));
                    prop_assert_eq!(f.before_depth(), None);
                    prop_assert_eq!(f.after_depth(), Some(*fd1));
                }
                (
                    LockChange::Removed { nodes: fn1, depth: fd1, .. },
                    LockChange::Added { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                    prop_assert!(f.is_removed() && !f.is_added() && !f.is_changed());
                    prop_assert_eq!(f.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), Some(*fn1));
                    prop_assert_eq!(f.after_nodes(), None);
                    prop_assert_eq!(f.before_depth(), Some(*fd1));
                    prop_assert_eq!(f.after_depth(), None);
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
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                    prop_assert!(f.is_changed() && !f.is_added() && !f.is_removed());
                    prop_assert_eq!(f.kind_name(), "changed");
                }
                _ => {
                    return Err(TestCaseError::fail("reverse diff change kind must be dual"));
                }
            }
        }
    }

    #[test]
    fn assess_effect_symmetry_and_reflexivity(
        a in arb_domain_locks(),
        b in arb_domain_locks(),
        verb in arb_verb(),
    ) {
        let probes = make_probes();
        prop_assert_eq!(assess_effect(&a, &a, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&a, &b, verb, &[]), LockEffect::Neutral);

        let fwd = assess_effect(&a, &b, verb, &probes);
        let rev = assess_effect(&b, &a, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
        prop_assert_eq!(fwd.is_neutral(), !fwd.is_widening() && !fwd.is_narrowing());
        prop_assert!(!fwd.as_str().is_empty());
    }

    #[test]
    fn assess_effect_adding_lock_never_widens_removing_never_narrows(
        expr in arb_lock_expr(),
        verb in arb_verb(),
    ) {
        let open = DomainLocks::new();
        let mut gated = DomainLocks::new();
        gated.insert(verb, expr.clone());
        let probes = make_probes();

        let add_effect = assess_effect(&open, &gated, verb, &probes);
        prop_assert!(!add_effect.is_widening());

        let rem_effect = assess_effect(&gated, &open, verb, &probes);
        prop_assert!(!rem_effect.is_narrowing());

        prop_assert_eq!(lock_or_pass(&open, verb), LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&gated, verb), expr);
    }

    #[test]
    fn assess_effect_boolean_commutativity_is_neutral_despite_structural_diff(
        verb in arb_verb(),
        use_any_of in any::<bool>(),
    ) {
        let r1 = LockExpr::Role("alpha".to_owned());
        let r2 = LockExpr::Role("beta".to_owned());
        let (e1, e2) = if use_any_of {
            (LockExpr::AnyOf(vec![r1.clone(), r2.clone()]), LockExpr::AnyOf(vec![r2, r1]))
        } else {
            (LockExpr::AllOf(vec![r1.clone(), r2.clone()]), LockExpr::AllOf(vec![r2, r1]))
        };

        let mut before = DomainLocks::new();
        let mut after = DomainLocks::new();
        before.insert(verb, e1);
        after.insert(verb, e2);

        let diff = diff_locks(&before, &after);
        prop_assert_eq!(diff.len(), 1);
        prop_assert!(diff[0].is_changed());

        let probes = make_probes();
        prop_assert_eq!(assess_effect(&before, &after, verb, &probes), LockEffect::Neutral);
    }
}
