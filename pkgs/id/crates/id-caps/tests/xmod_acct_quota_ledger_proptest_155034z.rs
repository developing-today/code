//! Cross-module property tests for `account_quota` x `agent_quota_ledger`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T15:50:34Z,
//! chicago=2026-12-25T09:50:34-06:00,
//! seed=Gemini|2026-12-25T15:50:34Z|2026-12-25T09:50:34-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::{LedgerCheckedOut, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_account_quotas_validation_and_fuel_rate_window_invariants(
        max_worlds in 0u32..32,
        max_storage in 0u64..1024,
        limit in 1u64..5_000,
        charges in prop::collection::vec((0u64..2_500, 0u64..6_000), 1..25),
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        let valid = quotas.validate().is_ok();
        prop_assert_eq!(valid, max_worlds > 0 && max_storage > 0);

        let mut budget = quotas.fuel_budget();
        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        let base = Instant::now();
        let mut elapsed_ms = 0u64;
        let mut expected_total = 0u64;
        let mut expected_refusals = 0u64;

        for (dt_ms, fuel) in charges {
            elapsed_ms = elapsed_ms.saturating_add(dt_ms);
            let now = base + Duration::from_millis(elapsed_ms);
            let preflight = budget.would_admit(now, fuel);
            let before_total = budget.total_charged();

            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(preflight);
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert!(budget.charged_in_window() <= limit);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                }
                Err(refusal) => {
                    prop_assert!(!preflight);
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window())
                    );
                    prop_assert_eq!(budget.total_charged(), before_total);
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                }
            }
            prop_assert_eq!(
                budget.remaining_in_window(),
                limit.saturating_sub(budget.charged_in_window())
            );
        }

        // Advancing by a full FUEL_RATE_WINDOW resets remaining_at to full limit.
        let after_window = base + Duration::from_millis(elapsed_ms) + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(after_window), limit);
        prop_assert_eq!(budget.time_until_rollover(after_window), Duration::ZERO);
    }

    #[test]
    fn prop_paired_account_rate_and_agent_ledger_preserve_spend_across_rejoin(
        agent_byte in 1u8..=250,
        fuel_limit in 50u64..1_000,
        frame_budget in 5u64..100,
        tool_budget in 5u64..100,
        inv_budget in 5u64..100,
        steps in prop::collection::vec((1u64..40, 0u64..15, 0u64..15, 0u64..15), 1..12),
    ) {
        let agent_key = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: frame_budget,
                tool_calls: tool_budget,
                program_invocations: inv_budget,
            },
            replenishment: None,
        };

        let mut rate = FuelRateBudget::new(fuel_limit);
        let mut store = QuotaLedgerStore::new();
        let mut ledger = store
            .open(agent_key, "world-alpha", "explorer", class, 100)
            .unwrap();
        prop_assert!(store.is_checked_out(&agent_key, "world-alpha"));

        let base_instant = Instant::now();
        let mut accepted_frames = 0u64;
        let mut accepted_tools = 0u64;
        let mut accepted_invs = 0u64;

        for (idx, (fuel, frames, tool_calls, program_invocations)) in steps.into_iter().enumerate() {
            let now_inst = base_instant + Duration::from_millis((idx as u64) * 50);
            let now_secs = 100 + idx as u64;
            let charge = Quota {
                frames,
                tool_calls,
                program_invocations,
            };

            // Dual admission: preflight both before committing.
            let rate_ok = rate.would_admit(now_inst, fuel);
            let ledger_ok = ledger.can_admit(now_secs, charge);
            if rate_ok && ledger_ok {
                prop_assert!(rate.try_charge(now_inst, fuel).is_ok());
                prop_assert!(ledger.charge(now_secs, charge).is_ok());
                accepted_frames += frames;
                accepted_tools += tool_calls;
                accepted_invs += program_invocations;
            } else if !ledger_ok {
                let err = ledger.charge(now_secs, charge);
                prop_assert!(err.is_err());
                if let Err(exh) = err {
                    prop_assert_eq!(exh.replenishes_at, None);
                }
            }
        }

        prop_assert!(store.close(ledger));
        prop_assert!(!store.is_checked_out(&agent_key, "world-alpha"));

        // Rejoin never resets spend.
        let mut reopened = store
            .open(agent_key, "world-alpha", "explorer", class, 200)
            .unwrap();
        let observed = reopened.spend(200);
        prop_assert_eq!(observed.frames, accepted_frames);
        prop_assert_eq!(observed.tool_calls, accepted_tools);
        prop_assert_eq!(observed.program_invocations, accepted_invs);
        prop_assert!(store.close(reopened));
    }

    #[test]
    fn prop_exclusive_checkout_stale_generation_and_snapshot_restore(
        agent_byte in 1u8..=250,
        every_secs in 10u64..120,
        regain_frames in 1u64..10,
        charge_frames in 1u64..20,
        advance_secs in 0u64..300,
    ) {
        let agent_key = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: regain_frames,
                    tool_calls: 1,
                    program_invocations: 1,
                },
            }),
        };

        let mut store = QuotaLedgerStore::new();
        let mut stale = store
            .open(agent_key, "world-beta", "builder", class, 1_000)
            .unwrap();

        // Second concurrent open is refused with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent_key, "world-beta", "builder", class, 1_000),
            Err(LedgerCheckedOut {
                agent_key,
                world: "world-beta".to_owned(),
            })
        );

        // Release clears checkout so a new session can open with a higher generation.
        prop_assert!(store.release(&agent_key, "world-beta").is_some());
        prop_assert!(store.release(&agent_key, "world-beta").is_none());

        let mut fresh = store
            .open(agent_key, "world-beta", "builder", class, 1_000)
            .unwrap();
        let fresh_charge = Quota {
            frames: charge_frames,
            tool_calls: 0,
            program_invocations: 0,
        };
        fresh.charge(1_000, fresh_charge).unwrap();

        // Stale handle close is rejected and leaves fresh checkout intact.
        stale
            .charge(
                1_000,
                Quota {
                    frames: 50,
                    tool_calls: 0,
                    program_invocations: 0,
                },
            )
            .unwrap();
        prop_assert!(!store.close(stale));
        prop_assert!(store.is_checked_out(&agent_key, "world-beta"));

        // Fresh handle close succeeds and banks fresh_charge.
        prop_assert!(store.close(fresh));
        prop_assert!(!store.is_checked_out(&agent_key, "world-beta"));

        // Monotone replenishment & backwards clock safety.
        let now_later = 1_000 + advance_secs;
        let spend_now = store.spend_for_agent(&agent_key, "world-beta", 1_000).unwrap();
        let spend_back = store.spend_for_agent(&agent_key, "world-beta", 500).unwrap();
        let spend_later = store.spend_for_agent(&agent_key, "world-beta", now_later).unwrap();
        prop_assert_eq!(spend_back, spend_now);
        prop_assert!(spend_later.frames <= spend_now.frames);

        // Snapshot & restore preserves per-agent and per-role spend exactly.
        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(
            restored.spend_for_agent(&agent_key, "world-beta", now_later),
            Some(spend_later)
        );
        prop_assert_eq!(
            restored.spend_by_role(now_later),
            store.spend_by_role(now_later)
        );
    }
}
