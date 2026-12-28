//! Cross-module property-based tests for `quota_cap` and `agent_quota_ledger`
//! (batch 20261227-034559z, Refs #4403, Refs #25105).

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::quota_cap::{ExactShare, QuotaCapError, ResourceDimension, ResourceVector};
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn arb_nonzero_vec() -> impl Strategy<Value = ResourceVector> {
    (
        1u64..10_000,
        1u64..10_000,
        1u64..10_000,
        1u64..10_000,
        1u64..10_000,
        1u64..64,
    )
        .prop_map(|(c, m, s, i, e, sl)| {
            ResourceVector::from_array([c, m, s, i, e, sl])
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ResourceVector` round-trips through `as_array`/`from_array`, satisfies
    /// `checked_add`/`checked_sub` cancellation, and computes exact rational
    /// dominant shares consistent with `is_dominated_by` and `max_tasks_fitting`.
    #[test]
    fn resource_vector_algebra_and_dominant_share_invariants(
        pool in arb_nonzero_vec(),
        demand in arb_nonzero_vec(),
    ) {
        prop_assert_eq!(ResourceVector::from_array(pool.as_array()), pool);
        prop_assert!(pool.all_nonzero());
        prop_assert!(!pool.has_zero_dimension());

        let clipped = demand.component_min(pool);
        prop_assert!(clipped.is_dominated_by(&pool));
        if let Some(rem) = pool.checked_sub(clipped) {
            prop_assert_eq!(rem.checked_add(clipped), Some(pool));
        } else {
            return Err(TestCaseError::fail("checked_sub failed on component_min"));
        }

        let Ok((dom_dim, dom_share)) = demand.dominant_dimension(&pool) else {
            return Err(TestCaseError::fail("dominant_dimension failed on nonzero pool"));
        };
        prop_assert_eq!(demand.dominant_share(&pool), Ok(dom_share));
        prop_assert_eq!(dom_share.exceeds_one(), !demand.is_dominated_by(&pool));
        for dim in ResourceDimension::ALL {
            let Ok(s) = ExactShare::try_new(demand.get(dim), pool.get(dim), dim) else {
                return Err(TestCaseError::fail("ExactShare::try_new failed"));
            };
            prop_assert!(s <= dom_share);
        }
        let Ok(dom_check) = ExactShare::try_new(demand.get(dom_dim), pool.get(dom_dim), dom_dim) else {
            return Err(TestCaseError::fail("ExactShare::try_new failed for dom_dim"));
        };
        prop_assert_eq!(dom_check, dom_share);

        if let Some(k) = pool.max_tasks_fitting(&demand) {
            if let Some(total) = demand.checked_mul_scalar(k) {
                prop_assert!(total.is_dominated_by(&pool));
            }
            if let Some(next) = k.checked_add(1).and_then(|n| demand.checked_mul_scalar(n)) {
                prop_assert!(!next.is_dominated_by(&pool));
            }
        } else {
            return Err(TestCaseError::fail("max_tasks_fitting returned None for nonzero demand"));
        }

        let mut zero_pool = pool;
        zero_pool.compute_fuel = 0;
        prop_assert_eq!(
            demand.dominant_share(&zero_pool),
            Err(QuotaCapError::ZeroPoolDimension {
                dimension: ResourceDimension::ComputeFuel,
            })
        );
    }

    /// `AgentQuotaLedger` `can_admit` matches `charge` outcomes exactly,
    /// preserves spend across `QuotaLedgerStore` close/reopen cycles, and
    /// replenishes deterministically without ever regaining on backward clocks.
    #[test]
    fn agent_quota_ledger_admission_replenishment_and_store_checkout(
        budget_frames in 1u64..500,
        charge_frames in 1u64..600,
        every_secs in 1u64..120,
        replenish_frames in 1u64..200,
        elapsed_ticks in 0u64..5,
        agent_byte in any::<u8>(),
    ) {
        let key = [agent_byte; 32];
        let t0 = 1_700_000_000u64;
        let class = QuotaClass {
            budget: Quota {
                frames: budget_frames,
                tool_calls: 100,
                program_invocations: 50,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: replenish_frames,
                    tool_calls: 10,
                    program_invocations: 5,
                },
            }),
        };

        let mut store = QuotaLedgerStore::new();
        let Ok(mut ledger) = store.open(key, "world-q", "worker", class, t0) else {
            return Err(TestCaseError::fail("initial store.open failed"));
        };
        prop_assert!(store.is_checked_out(&key, "world-q"));
        prop_assert!(store.open(key, "world-q", "worker", class, t0).is_err());

        let req = Quota {
            frames: charge_frames,
            tool_calls: 0,
            program_invocations: 0,
        };
        let admits = ledger.can_admit(t0, req);
        let res = ledger.charge(t0, req);
        prop_assert_eq!(admits, res.is_ok());

        if charge_frames <= budget_frames {
            prop_assert!(res.is_ok());
            prop_assert_eq!(ledger.spend_at(t0).frames, charge_frames);
            // Backward clock never regains budget.
            prop_assert_eq!(ledger.spend_at(t0.saturating_sub(every_secs * 2)).frames, charge_frames);
            // Forward clock replenishes by exact whole ticks.
            let t_later = t0.saturating_add(every_secs.saturating_mul(elapsed_ticks));
            let expected_after = charge_frames.saturating_sub(
                replenish_frames.saturating_mul(elapsed_ticks),
            );
            prop_assert_eq!(ledger.spend_at(t_later).frames, expected_after);
        } else {
            let Err(exh) = res else {
                return Err(TestCaseError::fail("over-budget charge unexpectedly admitted"));
            };
            prop_assert_eq!(exh.axis, "frames");
            prop_assert_eq!(exh.replenishes_at, Some(t0.saturating_add(every_secs)));
            prop_assert_eq!(ledger.spend_at(t0).frames, 0);
        }

        prop_assert!(store.close(ledger));
        prop_assert!(!store.is_checked_out(&key, "world-q"));

        // Reopen preserves spend and supports restore round-trip.
        let snapshot = store.ledgers();
        let restored = QuotaLedgerStore::restore(snapshot);
        prop_assert_eq!(
            restored.spend_for_agent(&key, "world-q", t0).map(|q| q.frames),
            Some(if charge_frames <= budget_frames { charge_frames } else { 0 })
        );
    }

    /// Stale checkout handles closed after `QuotaLedgerStore::release` and
    /// re-open are ignored (`close` returns `false`) and never clobber the
    /// newer holder's checkout or spend.
    #[test]
    fn stale_handle_after_release_cannot_clobber_active_checkout(
        spend_new in 1u64..40,
        agent_byte in any::<u8>(),
    ) {
        let key = [agent_byte; 32];
        let t0 = 1_700_000_000u64;
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: None,
        };
        let mut store = QuotaLedgerStore::new();
        let Ok(stale_handle) = store.open(key, "world-r", "worker", class, t0) else {
            return Err(TestCaseError::fail("open 1 failed"));
        };
        let released = store.release(&key, "world-r");
        prop_assert!(released.is_some());
        prop_assert!(!store.is_checked_out(&key, "world-r"));

        let Ok(mut fresh_handle) = store.open(key, "world-r", "worker", class, t0 + 1) else {
            return Err(TestCaseError::fail("open 2 failed"));
        };
        prop_assert!(fresh_handle
            .charge(
                t0 + 1,
                Quota {
                    frames: spend_new,
                    tool_calls: 0,
                    program_invocations: 0,
                }
            )
            .is_ok(), "expected Quota");

        // Stale close must return false and leave fresh_handle checked out.
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&key, "world-r"));

        // Fresh handle closes cleanly and persists its spend.
        prop_assert!(store.close(fresh_handle));
        prop_assert!(!store.is_checked_out(&key, "world-r"));
        let by_role = store.spend_by_role(t0 + 2);
        prop_assert_eq!(by_role.get("worker").map(|q| q.frames), Some(spend_new));

        // JSON serialization round-trip of freestanding ledger.
        let standalone = AgentQuotaLedger::open(key, "world-r", "worker", class, t0);
        let Ok(json) = serde_json::to_string(&standalone) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        let Ok(decoded) = serde_json::from_str::<AgentQuotaLedger>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        prop_assert_eq!(decoded, standalone);
    }
}
