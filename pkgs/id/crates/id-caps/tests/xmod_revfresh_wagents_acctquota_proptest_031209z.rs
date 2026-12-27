//! Cross-module property-based tests for `revocation_freshness`, `world_agents`,
//! and `account_quota` (`20261225-031209z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:12:09Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:12:09-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:12:09Z|2026-12-24T21:12:09-06:00`

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{ConcurrencyCaps, JoinRefusal, WorldAgents};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(rev_seq: u64) -> Frontier {
    Frontier::from_inputs(vec![(
        InputId::new("revocations"),
        InputFrontier::relation(rev_seq),
    )])
}

fn make_grant(agent: [u8; 32], world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: role.to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 2,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_revocation_freshness_contract_stricter_and_decide_monotonicity(
        max_a in 1_u64..1_000_u64,
        max_b in 1_u64..1_000_u64,
        req_seq in 1_u64..100_u64,
        pos_seq in 0_u64..150_u64,
        confirmed_at in 1_000_u64..10_000_u64,
        now in 500_u64..12_000_u64,
    ) {
        let ca = FreshnessContract::max_age(max_a).with_required(rel_frontier(req_seq));
        let cb = FreshnessContract::max_age(max_b);
        let Ok(stricter) = ca.stricter_of(&cb) else {
            prop_assert!(false, "compatible contracts must combine cleanly");
            return Ok(());
        };
        prop_assert_eq!(stricter.max_age_secs(), Some(max_a.min(max_b)));
        prop_assert!(stricter.is_fail_closed());

        let pos = PolicyPosition::confirmed(rel_frontier(pos_seq), confirmed_at);
        let decision = decide("world-ns", &stricter, &pos, now);

        if pos_seq < req_seq {
            prop_assert!(decision.is_refused());
            if let Some(refusal) = decision.refusal() {
                prop_assert!(refusal.is_frontier_mismatch());
            }
        } else if confirmed_at > now {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at,
                    now,
                })
            );
        } else {
            let age = now - confirmed_at;
            if age > max_a.min(max_b) {
                prop_assert_eq!(
                    decision,
                    FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                        age_secs: age,
                        max_age_secs: max_a.min(max_b),
                    })
                );
            } else {
                prop_assert!(decision.is_served());
                if let Some(read_pos) = decision.position() {
                    prop_assert_eq!(read_pos.age_secs, Some(age));
                }
            }
        }

        // Unconfirmed position with max_age is refused as NeverConfirmed once frontier is met.
        let unconfirmed = PolicyPosition::unconfirmed(rel_frontier(req_seq));
        let unconf_dec = decide("world-ns", &stricter, &unconfirmed, now);
        prop_assert_eq!(
            unconf_dec,
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );

        // NamespaceContracts declare/undeclare round-trip.
        let mut ns = NamespaceContracts::new();
        ns.declare("alpha", stricter.clone());
        prop_assert!(ns.is_declared("alpha"));
        prop_assert_eq!(ns.declared_count(), 1);
        prop_assert_eq!(ns.undeclare("alpha"), Some(stricter));
        prop_assert!(!ns.is_declared("alpha"));
    }

    #[test]
    fn prop_world_agents_concurrency_cap_ceiling_and_ledger_checkout(
        cap in 1_u32..=3_u32,
        seed_byte in 1_u8..=200_u8,
        t0 in 1_000_u64..10_000_u64,
    ) {
        let caps = ConcurrencyCaps::none().with("scout", cap);
        let mut agents = WorldAgents::new("arena", caps);
        let mut store = QuotaLedgerStore::new();
        let host_key = SigningKey::from_bytes(&[seed_byte; 32]);

        let Ok(bridge_wrong) = BridgeSession::start(&v1_tool_definitions()) else {
            prop_assert!(false, "v1 bridge session must start");
            return Ok(());
        };
        let wrong_world = agents.join(
            make_grant([1_u8; 32], "other", "other", "scout"),
            bridge_wrong,
            host_key.clone(),
            &mut store,
            t0,
        );
        prop_assert!(matches!(wrong_world, Err(JoinRefusal::WrongWorld { .. })), "expected JoinRefusal::WrongWorld");

        let Ok(bridge_outside) = BridgeSession::start(&v1_tool_definitions()) else {
            prop_assert!(false, "v1 bridge session must start");
            return Ok(());
        };
        let outside = agents.join(
            make_grant([2_u8; 32], "arena", "other", "scout"),
            bridge_outside,
            host_key.clone(),
            &mut store,
            t0,
        );
        prop_assert_eq!(outside, Err(JoinRefusal::OutsideCeiling));

        // Fill up to `cap` distinct agents.
        let mut joined_keys = Vec::new();
        for idx in 0..cap {
            let key = [10_u8.saturating_add(idx as u8); 32];
            let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
                prop_assert!(false, "v1 bridge session must start");
                return Ok(());
            };
            let res = agents.join(
                make_grant(key, "arena", "arena", "scout"),
                bridge,
                host_key.clone(),
                &mut store,
                t0 + u64::from(idx),
            );
            prop_assert!(res.is_ok());
            joined_keys.push(key);
        }
        prop_assert_eq!(agents.holding("scout"), u64::from(cap));

        // Duplicate agent is refused with AlreadyPresent.
        if let Some(first_key) = joined_keys.first().copied() {
            let Ok(bridge_dup) = BridgeSession::start(&v1_tool_definitions()) else {
                prop_assert!(false, "v1 bridge session must start");
                return Ok(());
            };
            let dup = agents.join(
                make_grant(first_key, "arena", "arena", "scout"),
                bridge_dup,
                host_key.clone(),
                &mut store,
                t0 + 10,
            );
            prop_assert_eq!(dup, Err(JoinRefusal::AlreadyPresent));
        }

        // Next distinct agent hits RoleAtCap.
        let Ok(bridge_cap) = BridgeSession::start(&v1_tool_definitions()) else {
            prop_assert!(false, "v1 bridge session must start");
            return Ok(());
        };
        let over_cap = agents.join(
            make_grant([99_u8; 32], "arena", "arena", "scout"),
            bridge_cap,
            host_key,
            &mut store,
            t0 + 11,
        );
        prop_assert_eq!(
            over_cap,
            Err(JoinRefusal::RoleAtCap {
                role: "scout".to_owned(),
                cap,
            })
        );

        // Leaving releases presence and store checkout.
        for key in joined_keys {
            prop_assert!(agents.leave(&key, &mut store, t0 + 20).is_ok());
            prop_assert!(!store.is_checked_out(&key, "arena"));
        }
        prop_assert_eq!(agents.holding("scout"), 0);
    }

    #[test]
    fn prop_account_quota_fuel_rate_budget_window_and_refusal_invariants(
        max_worlds in 1_u32..128_u32,
        max_storage in 1_u64..1_000_000_u64,
        limit in 10_u64..10_000_u64,
        c1 in 0_u64..15_000_u64,
        c2 in 0_u64..15_000_u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let zero_worlds = AccountQuotas {
            max_worlds: 0,
            ..quotas
        };
        prop_assert!(zero_worlds.validate().is_err());

        let mut budget: FuelRateBudget = quotas.fuel_budget();
        let t0 = Instant::now();
        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.remaining_in_window(), limit);

        let mut expected_charged = 0_u64;
        let mut expected_refusals = 0_u64;

        for charge in [c1, c2] {
            let can_admit = budget.would_admit(t0, charge);
            let res = budget.try_charge(t0, charge);
            prop_assert_eq!(res.is_ok(), can_admit);
            match res {
                Ok(()) => {
                    expected_charged += charge;
                    prop_assert_eq!(budget.charged_in_window(), expected_charged);
                    prop_assert_eq!(budget.remaining_in_window(), limit - expected_charged);
                }
                Err(refusal) => {
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.charged_in_window, expected_charged);
                    prop_assert_eq!(refusal.requested_fuel, charge);
                    prop_assert_eq!(refusal.remaining_in_window(), limit - expected_charged);
                    prop_assert_eq!(refusal.exceeds_limit_alone(), charge > limit);
                    prop_assert_eq!(
                        refusal.deficit(),
                        charge.saturating_sub(limit - expected_charged)
                    );
                    prop_assert_eq!(budget.charged_in_window(), expected_charged);
                }
            }
        }

        prop_assert_eq!(budget.refusal_count(), expected_refusals);
        prop_assert_eq!(budget.total_charged(), expected_charged);

        // Advancing by a full FUEL_RATE_WINDOW resets window capacity.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
        prop_assert!(budget.try_charge(t1, limit).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
    }
}
