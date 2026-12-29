//! Cross-module property-based invariants for `fuel_budget`,
//! `agent_quota_ledger`, and `abuse_terms`
//! (Run 65, 2026-12-24T23:00:10Z, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, LedgerCheckedOut, QuotaLedgerStore};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn effects(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn root_grant(id: &str, payer: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: None,
        effect_classes: effects(&["compute", "http"]),
        expires_at_ms,
        revoked: false,
    }
}

proptest! {
    #[test]
    fn fuel_ledger_conserves_total_units_across_split_reserve_and_settle(
        total in 200u64..=100_000u64,
        split_frac in 1u64..=100u64,
        max_guest in 1u64..=100u64,
        max_host in 0u64..=100u64,
        trap_frac in 0u64..=100u64,
        used_guest_frac in 0u64..=100u64,
        used_host_frac in 0u64..=100u64,
        outcome in arb_outcome(),
    ) {
        let mut ledger = FuelLedger::new();
        let now_ms = 1_000u64;
        let expiry_ms = 10_000u64;
        ledger.issue(root_grant("root", "alice", expiry_ms), total).expect("issue root");

        let reserve_need = max_guest + max_host;
        let split_amt = ((total - reserve_need) * split_frac / 100).max(reserve_need).min(total);
        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "alice".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: effects(&["compute"]),
            expires_at_ms: expiry_ms - 100,
            revoked: false,
        };
        ledger.split(child, split_amt, now_ms).expect("valid narrowing split");

        let root_bal = ledger.balance("root").expect("root balance");
        let child_bal = ledger.balance("child").expect("child balance");
        prop_assert_eq!(root_bal.total() + child_bal.total(), u128::from(total));

        let trap_guest = (max_guest * trap_frac) / 100;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "blake3:aaaa".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "alice".to_owned(),
            effect_classes: effects(&["compute"]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_guest,
            schedule_version: 1,
            expires_at_ms: expiry_ms - 200,
        };

        ledger.reserve("inv-1", "child", &quote, now_ms).expect("reserve succeeds");
        // Idempotent replay of identical reservation succeeds.
        ledger.reserve("inv-1", "child", &quote, now_ms).expect("idempotent reserve");
        // Conflicting reuse of invocation_id fails closed.
        let mut alt_quote = quote.clone();
        alt_quote.quote_id = "q-2".to_owned();
        prop_assert_eq!(
            ledger.reserve("inv-1", "child", &alt_quote, now_ms),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );

        let after_res = ledger.balance("child").expect("child after reserve");
        prop_assert_eq!(after_res.total(), u128::from(split_amt));
        prop_assert_eq!(after_res.reserved, reserve_need);

        let measurement = Measurement {
            outcome,
            guest_units: (max_guest * used_guest_frac) / 100,
            host_units: (max_host * used_host_frac) / 100,
            effect_receipts: vec!["rcpt-1".to_owned()],
        };
        let receipt = ledger.settle("inv-1", &measurement).expect("settle succeeds");
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );
        // Idempotent replay of identical settlement returns the same receipt.
        let replay = ledger.settle("inv-1", &measurement).expect("idempotent settle");
        prop_assert_eq!(&replay, &receipt);

        let after_settle = ledger.balance("child").expect("child after settle");
        prop_assert_eq!(after_settle.total(), u128::from(split_amt));
        prop_assert_eq!(after_settle.reserved, 0);
        prop_assert_eq!(u128::from(after_settle.consumed), receipt.debited_total());
        prop_assert_eq!(
            ledger.balance("root").expect("root").total() + after_settle.total(),
            u128::from(total)
        );
    }

    #[test]
    fn fuel_ledger_revocation_cascades_and_over_reserve_fails_closed(
        max_guest in 1u64..=500u64,
        max_host in 1u64..=500u64,
        extra in 1u64..=100u64,
    ) {
        let mut ledger = FuelLedger::new();
        let now_ms = 500u64;
        let expiry_ms = 5_000u64;
        let total = (max_guest + max_host) * 4;
        ledger.issue(root_grant("root", "bob", expiry_ms), total).expect("issue");

        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "bob".to_owned(),
            executor: Some("exec-a".to_owned()),
            effect_classes: effects(&["compute"]),
            expires_at_ms: expiry_ms,
            revoked: false,
        };
        ledger.split(child, (max_guest + max_host) * 2, now_ms).expect("split");

        let quote = FuelQuote {
            quote_id: "q-over".to_owned(),
            app_digest: "blake3:bbbb".to_owned(),
            executor: "exec-a".to_owned(),
            payer: "bob".to_owned(),
            effect_classes: effects(&["compute"]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest,
            schedule_version: 1,
            expires_at_ms: expiry_ms,
        };
        ledger.reserve("inv-over", "child", &quote, now_ms).expect("reserve");

        let over_measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + extra,
            host_units: max_host,
            effect_receipts: vec![],
        };
        prop_assert_eq!(
            ledger.settle("inv-over", &over_measurement),
            Err(BudgetRefusal::OverReserve)
        );
        prop_assert!(ledger.has_open_reservation("inv-over"));

        ledger.revoke("root").expect("revoke root");
        let err = ledger.reserve("inv-after-revoke", "child", &quote, now_ms);
        prop_assert!(matches!(err, Err(BudgetRefusal::Revoked(_))));
    }

    #[test]
    fn agent_quota_ledger_charge_monotone_and_rejoin_preserves_spend(
        agent_key in any::<[u8; 32]>(),
        budget_frames in 5u64..=200u64,
        budget_tools in 5u64..=200u64,
        budget_progs in 5u64..=200u64,
        charge_frames in 0u64..=250u64,
        charge_tools in 0u64..=250u64,
        charge_progs in 0u64..=250u64,
        every_secs in 10u64..=120u64,
    ) {
        let class = QuotaClass {
            budget: Quota {
                frames: budget_frames,
                tool_calls: budget_tools,
                program_invocations: budget_progs,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: 1,
                    tool_calls: 1,
                    program_invocations: 1,
                },
            }),
        };
        let t0 = 10_000u64;
        let mut ledger = AgentQuotaLedger::open(agent_key, "world-alpha", "scout", class, t0);
        let charge = Quota {
            frames: charge_frames,
            tool_calls: charge_tools,
            program_invocations: charge_progs,
        };

        let predicted = ledger.can_admit(t0, charge);
        let before = ledger.spend_at(t0);
        let res = ledger.charge(t0, charge);
        prop_assert_eq!(predicted, res.is_ok());

        if res.is_err() {
            // Refused charge mutates nothing.
            prop_assert_eq!(ledger.spend_at(t0), before);
        } else {
            let after = ledger.spend_at(t0);
            prop_assert_eq!(after, charge);
            // Backwards clock regains zero budget.
            prop_assert_eq!(ledger.spend_at(t0 - 1), after);
            // Reopen under a new role preserves accumulated spend.
            let bigger = QuotaClass {
                budget: Quota {
                    frames: budget_frames + 50,
                    tool_calls: budget_tools + 50,
                    program_invocations: budget_progs + 50,
                },
                replenishment: class.replenishment,
            };
            ledger.reopen("builder", bigger, t0);
            prop_assert_eq!(ledger.role(), "builder");
            prop_assert_eq!(ledger.spend_at(t0), after);
        }
    }

    #[test]
    fn quota_ledger_store_enforces_single_checkout_and_generation_fencing(
        agent_key in any::<[u8; 32]>(),
        spend1 in 1u64..=20u64,
        spend2 in 1u64..=20u64,
    ) {
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: None,
        };
        let t0 = 5_000u64;
        let mut store = QuotaLedgerStore::new();

        let mut stale = store
            .open(agent_key, "world-1", "worker", class, t0)
            .expect("first open succeeds");
        prop_assert!(store.is_checked_out(&agent_key, "world-1"));

        // Second concurrent open fails closed with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent_key, "world-1", "worker", class, t0),
            Err(LedgerCheckedOut {
                agent_key,
                world: "world-1".to_owned(),
            })
        );

        stale
            .charge(
                t0,
                Quota {
                    frames: spend1,
                    tool_calls: 0,
                    program_invocations: 0,
                },
            )
            .expect("charge stale");

        // Recover abandoned checkout via release, then re-open a fresh generation.
        let _released = store.release(&agent_key, "world-1").expect("release succeeds");
        prop_assert!(!store.is_checked_out(&agent_key, "world-1"));

        let mut fresh = store
            .open(agent_key, "world-1", "worker", class, t0)
            .expect("reopen succeeds");
        fresh
            .charge(
                t0,
                Quota {
                    frames: spend2,
                    tool_calls: 0,
                    program_invocations: 0,
                },
            )
            .expect("charge fresh");

        // Stale handle close must be rejected and must not clear checkout or overwrite fresh spend.
        prop_assert!(!store.close(stale));
        prop_assert!(store.is_checked_out(&agent_key, "world-1"));

        // Current generation close succeeds and persists fresh spend.
        prop_assert!(store.close(fresh));
        prop_assert!(!store.is_checked_out(&agent_key, "world-1"));
        let persisted = store
            .spend_for_agent(&agent_key, "world-1", t0)
            .expect("persisted spend");
        prop_assert_eq!(persisted.frames, spend2);

        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(
            restored.spend_for_agent(&agent_key, "world-1", t0),
            Some(persisted)
        );
    }

    #[test]
    fn abuse_terms_validation_and_chat_policy_match_declared_bounds(
        burst in 0u32..=(MAX_BURST + 200),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 200),
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let expected_ok = (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && (window_secs..=MAX_BURST).contains(&burst);
        prop_assert_eq!(rate.validate().is_ok(), expected_ok);

        let terms = AbuseTerms { chat: rate };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        if expected_ok {
            let policy = terms.chat_policy();
            prop_assert_eq!(policy.authorized, policy.pre_authorization);
            prop_assert_eq!(
                policy.authorized.frames_per_sec,
                u64::from(burst) / u64::from(window_secs)
            );
            prop_assert!(policy.authorized.frames_per_sec >= 1);
            prop_assert_eq!(policy.authorized.frame_burst, u64::from(burst));
            prop_assert_eq!(policy.authorized.bytes_per_sec, 0);
            prop_assert_eq!(policy.authorized.byte_burst, 0);
            prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
        }
    }
}
