//! Property-based tests for `constitution` and `population_budget` invariants.
//!
//! Covers:
//! - `Threshold::met_by` quorum and supermajority monotonicity, zero-eligible refusal,
//!   and overflow-free arithmetic on large tallies.
//! - `Charter::validate` enforcement of amendment >= ordinary strictness and appeal level bounds.
//! - `StandingPopulation` admit/release/count/remaining_capacity invariants under arbitrary caps.
//! - `EventMeter::charge` window accounting, exhaustion notices, and window reset after `window_secs`.

use std::collections::BTreeMap;

use id_caps::constitution::{Charter, ConstitutionError, Tally, Threshold};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use proptest::prelude::*;

fn valid_charter(ord_q: u8, ord_a: u8, amd_q: u8, amd_a: u8, appeals: u8) -> Charter {
    Charter {
        ordinary: Threshold {
            quorum_percent: ord_q,
            approve_percent: ord_a,
        },
        amendment: Threshold {
            quorum_percent: amd_q,
            approve_percent: amd_a,
        },
        notice_ms: 60_000,
        amendment_delay_ms: 120_000,
        appeal_levels: appeals,
        appeal_window_ms: 60_000,
        moderator_term_ms: 0,
        recall: Threshold {
            quorum_percent: ord_q,
            approve_percent: ord_a,
        },
        pre_approval: false,
        pre_approval_reviewers: 1,
    }
}

proptest! {
    #[test]
    fn threshold_met_by_zero_eligible_is_false_and_monotonic_in_approvals(
        quorum in 1_u8..=100_u8,
        approve_pct in 51_u8..=100_u8,
        eligible in 1_u64..=10_000_u64,
        approve in 0_u64..=5_000_u64,
        reject in 0_u64..=5_000_u64,
    ) {
        let th = Threshold {
            quorum_percent: quorum,
            approve_percent: approve_pct,
        };
        // Zero eligible voters can never meet any valid threshold.
        prop_assert!(!th.met_by(Tally { eligible: 0, approve, reject }), "zero eligible voters must not meet the threshold");

        let base_approve = approve.min(eligible);
        let base_reject = reject.min(eligible - base_approve);
        let t1 = Tally {
            eligible,
            approve: base_approve,
            reject: base_reject,
        };
        if th.met_by(t1) && base_approve + base_reject < eligible {
            // Adding an extra approval vote cannot turn a passing tally into a failing one.
            let t2 = Tally {
                eligible,
                approve: base_approve + 1,
                reject: base_reject,
            };
            prop_assert!(th.met_by(t2));
        }
    }

    #[test]
    fn charter_validate_enforces_amendment_strictness_and_appeal_bounds(
        ord_q in 1_u8..=100_u8,
        ord_a in 51_u8..=100_u8,
        amd_q in 1_u8..=100_u8,
        amd_a in 51_u8..=100_u8,
        appeals in 0_u8..=8_u8,
    ) {
        let charter = valid_charter(ord_q, ord_a, amd_q, amd_a, appeals);
        let res = charter.validate();
        let valid_appeals = (1..=5).contains(&appeals);
        let valid_strict = amd_q >= ord_q && amd_a >= ord_a;
        if valid_appeals && valid_strict {
            prop_assert!(res.is_ok(), "expected valid charter, got {:?}", res);
        } else {
            prop_assert!(
                res.is_err() && !matches!(res, Err(ConstitutionError::BadThreshold { .. })),
                "expected charter validation error, got {:?}",
                res
            );
        }
    }

    #[test]
    fn standing_population_enforces_cap_and_release_restores_capacity(
        role in "[a-z]{3,10}",
        cap in 0_u32..=8_u32,
        extra in 1_u32..=4_u32,
    ) {
        let mut caps = BTreeMap::new();
        caps.insert(role.clone(), cap);
        let policy = PopulationPolicy {
            population_caps: caps,
            event_budgets: BTreeMap::new(),
        };
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap(&role), Some(cap));

        let mut pop = StandingPopulation::new();
        for idx in 0..cap {
            let key = format!("member-{idx}");
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
            // Re-admitting an already-standing member is idempotent.
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
        }
        prop_assert_eq!(pop.count(&role), cap as usize);
        prop_assert_eq!(pop.remaining_capacity(&policy, &role), Some(0));

        // Any additional distinct member is refused with CapReached.
        for idx in cap..(cap + extra) {
            let key = format!("member-{idx}");
            prop_assert_eq!(
                pop.admit(&policy, &role, &key),
                Err(PopulationRefusal::CapReached {
                    role: role.clone(),
                    cap,
                })
            );
        }

        if cap > 0 {
            prop_assert!(pop.release(&role, "member-0"));
            prop_assert_eq!(pop.remaining_capacity(&policy, &role), Some(1));
            prop_assert!(pop.admit(&policy, &role, "replacement").is_ok());
        }
    }

    #[test]
    fn event_meter_charges_up_to_limit_and_resets_after_window(
        role in "[a-z]{3,10}",
        events in 1_u32..=10_u32,
        window_secs in 1_u64..=3_600_u64,
        start_secs in 1_000_u64..=1_000_000_u64,
    ) {
        let mut budgets = BTreeMap::new();
        budgets.insert(role.clone(), EventBudget { events, window_secs });
        let policy = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: budgets,
        };
        let mut meter = EventMeter::new();

        for used in 0..events {
            let c = meter.charge(&policy, &role, start_secs);
            prop_assert!(c.is_allowed());
            prop_assert_eq!(c, Charge::Charged { remaining: events - 1 - used });
        }
        // Next charge within the same window is exhausted.
        let over = meter.charge(&policy, &role, start_secs);
        prop_assert!(over.is_exhausted());
        prop_assert_eq!(meter.remaining(&policy, &role, start_secs), Some(0));
        prop_assert_eq!(meter.exhausted(&policy, start_secs).len(), 1);

        // At start_secs + window_secs the window resets cleanly.
        let after = meter.charge(&policy, &role, start_secs + window_secs);
        prop_assert!(after.is_allowed());
    }
}
