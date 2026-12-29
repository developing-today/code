//! Property-based tests for `agent_quota_ledger`, `world_scopes`, and `query_policy`.

use std::collections::HashMap;

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore, spend_by_role};
use id_caps::mcp_policy::Quota;
use id_caps::query_policy::{ClassifiedGraphPolicy, QueryOrigin, QuerySensitivity};
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::world_scopes::WorldScopes;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn make_class(
    frames: u64,
    tool_calls: u64,
    program_invocations: u64,
    replenish_every: Option<u64>,
    replenish_step: u64,
) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls,
            program_invocations,
        },
        replenishment: replenish_every.map(|every_secs| Replenishment {
            every_secs,
            amount: Quota {
                frames: replenish_step,
                tool_calls: replenish_step,
                program_invocations: replenish_step,
            },
        }),
    }
}

struct FixedAuthority {
    allow: bool,
    generation: u64,
}

impl GraphReadPolicy for FixedAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn sensitivity_from_idx(idx: u8) -> QuerySensitivity {
    match idx % 4 {
        0 => QuerySensitivity::S0,
        1 => QuerySensitivity::S1,
        2 => QuerySensitivity::S2,
        _ => QuerySensitivity::S3,
    }
}

proptest! {
    #[test]
    fn ledger_can_admit_matches_charge_and_backward_clock_regains_nothing(
        budget_frames in 0_u64..100,
        budget_calls in 0_u64..100,
        budget_progs in 0_u64..100,
        charge_frames in 0_u64..120,
        charge_calls in 0_u64..120,
        charge_progs in 0_u64..120,
        t0 in 100_u64..10_000,
        delta_back in 0_u64..100,
        every_secs in 1_u64..60,
        ticks in 0_u64..5,
    ) {
        let class = make_class(budget_frames, budget_calls, budget_progs, Some(every_secs), 5);
        let mut ledger = AgentQuotaLedger::open([7_u8; 32], "world-alpha", "worker", class, t0);
        let charge = Quota {
            frames: charge_frames,
            tool_calls: charge_calls,
            program_invocations: charge_progs,
        };

        let admitted = ledger.can_admit(t0, charge);
        let result = ledger.charge(t0, charge);
        prop_assert_eq!(admitted, result.is_ok());

        let expected_spend = if admitted { charge } else { Quota::zero() };
        prop_assert_eq!(ledger.spend_at(t0), expected_spend);

        // Moving the clock backwards never regains budget.
        let t_back = t0.saturating_sub(delta_back);
        prop_assert_eq!(ledger.spend_at(t_back), expected_spend);

        // Moving forward by `ticks * every_secs` reduces spend monotonically.
        let t_fwd = t0.saturating_add(ticks.saturating_mul(every_secs));
        let fwd_spend = ledger.spend_at(t_fwd);
        prop_assert!(fwd_spend.frames <= expected_spend.frames);
        prop_assert!(fwd_spend.tool_calls <= expected_spend.tool_calls);
        prop_assert!(fwd_spend.program_invocations <= expected_spend.program_invocations);
    }

    #[test]
    fn store_single_checkout_generation_fence_and_snapshot_roundtrip(
        agent_byte in any::<u8>(),
        charge_frames in 1_u64..20,
        t0 in 10_u64..1_000,
    ) {
        let key = [agent_byte; 32];
        let class = make_class(50, 50, 50, None, 0);
        let mut store = QuotaLedgerStore::new();

        let opened = store.open(key, "world-1", "worker", class, t0);
        prop_assert!(opened.is_ok());
        let Ok(mut stale_handle) = opened else {
            return Ok(());
        };
        prop_assert!(store.is_checked_out(&key, "world-1"));

        // Second concurrent open must be refused.
        let dup = store.open(key, "world-1", "worker", class, t0 + 1);
        prop_assert!(dup.is_err());

        // Release clears checkout, allowing a new generation.
        let released = store.release(&key, "world-1");
        prop_assert!(released.is_some());
        prop_assert!(!store.is_checked_out(&key, "world-1"));

        let reopened = store.open(key, "world-1", "worker", class, t0 + 2);
        prop_assert!(reopened.is_ok());
        let Ok(mut fresh_handle) = reopened else {
            return Ok(());
        };
        let step = Quota {
            frames: charge_frames,
            tool_calls: 1,
            program_invocations: 0,
        };
        prop_assert!(fresh_handle.charge(t0 + 2, step).is_ok());

        // Stale handle close must be rejected and must not clear checkout.
        let _ = stale_handle.charge(t0 + 2, Quota { frames: 1, tool_calls: 1, program_invocations: 0 });
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&key, "world-1"));

        // Current generation closes cleanly and banks spend.
        prop_assert!(store.close(fresh_handle));
        prop_assert!(!store.is_checked_out(&key, "world-1"));
        prop_assert_eq!(store.spend_for_agent(&key, "world-1", t0 + 3), Some(step));

        // JSON snapshot + restore preserves spend and role totals.
        let snap_json = serde_json::to_string(&store.ledgers());
        prop_assert!(snap_json.is_ok());
        if let Ok(json_str) = snap_json {
            let decoded: Result<Vec<AgentQuotaLedger>, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(mut restored_vec) = decoded {
                let role_totals = spend_by_role(&mut restored_vec, t0 + 3);
                let restored = QuotaLedgerStore::restore(restored_vec);
                prop_assert_eq!(restored.spend_for_agent(&key, "world-1", t0 + 3), Some(step));
                prop_assert_eq!(restored.spend_by_role(t0 + 3), role_totals);
            }
        }
    }

    #[test]
    fn world_scopes_from_bits_and_attenuate_laws(
        raw_a in any::<u8>(),
        raw_b in any::<u8>(),
    ) {
        let parsed_a = WorldScopes::from_bits(raw_a);
        if raw_a & !0b111_1111 == 0 {
            prop_assert_eq!(parsed_a.map(WorldScopes::bits), Some(raw_a));
        } else {
            prop_assert_eq!(parsed_a, None);
        }

        if let (Some(a), Some(b)) = (WorldScopes::from_bits(raw_a), WorldScopes::from_bits(raw_b)) {
            let expected_ok = a.contains(WorldScopes::DELEGATE)
                && b.contains(WorldScopes::JOIN)
                && a.implied().contains(b);
            let attenuated = a.attenuate(b);
            prop_assert_eq!(attenuated.is_some(), expected_ok);
            if let Some(child) = attenuated {
                prop_assert_eq!(child, b);
                prop_assert!(a.implied().contains(child));
                prop_assert!(child.contains(WorldScopes::JOIN));
            }
            if a.contains(WorldScopes::CHAT) {
                prop_assert!(a.implied().contains(WorldScopes::HISTORY));
                prop_assert!(a.reads_chat());
            }
            prop_assert_eq!(a.union(b).bits(), a.bits() | b.bits());
            prop_assert_eq!(a.intersect(b).bits(), a.bits() & b.bits());
        }
    }

    #[test]
    fn world_scopes_roles_and_names_reject_unknown(unknown in "[a-z]{12,18}") {
        for role in WorldScopes::ROLES {
            prop_assert!(WorldScopes::from_role(role).is_some());
        }
        prop_assert_eq!(WorldScopes::from_role(&unknown), None);
        prop_assert_eq!(WorldScopes::from_names(["join", unknown.as_str()]), None);
        prop_assert_eq!(
            WorldScopes::from_names(["join", "chat", "input"]),
            Some(WorldScopes::GUEST)
        );
    }

    #[test]
    fn query_policy_deny_wins_truth_table_and_generation_determinism(
        allow in any::<bool>(),
        auth_gen in any::<u64>(),
        has_label in any::<bool>(),
        class_idx in 0_u8..4,
        clear_idx in 0_u8..4,
        is_remote in any::<bool>(),
        graph_byte in 1_u8..250,
    ) {
        let g = LogicalGraphId::new([graph_byte; 32]);
        let other = LogicalGraphId::new([graph_byte.wrapping_add(1); 32]);
        let label = sensitivity_from_idx(class_idx);
        let clearance = sensitivity_from_idx(clear_idx);
        let origin = if is_remote { QueryOrigin::Remote } else { QueryOrigin::Local };

        let mut map_a = HashMap::new();
        let mut map_b = HashMap::new();
        if has_label {
            map_a.insert(g, label);
            map_a.insert(other, QuerySensitivity::S0);
            map_b.insert(other, QuerySensitivity::S0);
            map_b.insert(g, label);
        } else {
            map_a.insert(other, QuerySensitivity::S0);
            map_b.insert(other, QuerySensitivity::S0);
        }

        let auth = FixedAuthority { allow, generation: auth_gen };
        let pol_a = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_a,
            clearance,
            origin,
        };
        let pol_b = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_b,
            clearance,
            origin,
        };

        let effective = if has_label { label } else { QuerySensitivity::S2 };
        let expected = allow
            && effective <= clearance
            && !(origin == QueryOrigin::Remote && effective == QuerySensitivity::S3);

        prop_assert_eq!(pol_a.may_read(&g), expected);
        prop_assert_eq!(pol_a.authority_generation(), pol_b.authority_generation());
        prop_assert_eq!(pol_a.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }
}
