//! Cross-module property-based tests for `constitution`, `population_budget`,
//! and `world_caps::catalog` invariants (`Refs #20785`, `Refs #4403`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PolicyError, PopulationPolicy,
    PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    ProviderSide,
};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    (0_usize..Power::ALL.len()).prop_map(|i| Power::ALL[i])
}

fn arb_valid_threshold() -> impl Strategy<Value = Threshold> {
    (1_u8..=100_u8, 51_u8..=100_u8).prop_map(|(quorum_percent, approve_percent)| Threshold {
        quorum_percent,
        approve_percent,
    })
}

fn build_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new("studio");
    registry.install_starters("owner", 1_000);
    registry
}

proptest! {
    #[test]
    fn prop_constitution_power_authority_partition_and_invariant_refusal(
        power in arb_power(),
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
        opened_at_ms in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let charter = Charter::default();
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: (power == Power::AmendCharter).then(Charter::default),
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let outcome = ratify(&charter, &proposal, tally, now_ms);

        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Ok(Outcome::Forbidden)),
            Authority::HostOperator => prop_assert_eq!(outcome, Ok(Outcome::HostOnly)),
            Authority::WorldAdmin | Authority::Community => prop_assert!(outcome.is_ok()),
        }
    }

    #[test]
    fn prop_constitution_threshold_met_by_exact_arithmetic(
        threshold in arb_valid_threshold(),
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
    ) {
        let tally = Tally {
            eligible,
            approve,
            reject,
        };
        let cast = u128::from(approve) + u128::from(reject);
        let elig = u128::from(eligible);
        let expected = elig > 0
            && cast <= elig
            && cast * 100 >= elig * u128::from(threshold.quorum_percent)
            && u128::from(approve) * 100 >= cast * u128::from(threshold.approve_percent);
        prop_assert_eq!(threshold.met_by(tally), expected);
    }

    #[test]
    fn prop_constitution_charter_validation_and_json_roundtrip(
        ord_q in 1_u8..=100_u8,
        ord_a in 51_u8..=100_u8,
        amd_q_extra in 0_u8..=100_u8,
        amd_a_extra in 0_u8..=50_u8,
        rec_q in 1_u8..=100_u8,
        rec_a in 51_u8..=100_u8,
        notice_ms in 0_u64..=MAX_PERIOD_MS,
        amendment_delay_ms in 0_u64..=MAX_PERIOD_MS,
        appeal_levels in 1_u8..=MAX_APPEAL_LEVELS,
        pre_approval_reviewers in 1_u8..=MAX_PRE_APPROVAL_REVIEWERS,
    ) {
        let ordinary = Threshold {
            quorum_percent: ord_q,
            approve_percent: ord_a,
        };
        let amendment = Threshold {
            quorum_percent: ord_q.saturating_add(amd_q_extra).min(100),
            approve_percent: ord_a.saturating_add(amd_a_extra).min(100),
        };
        let charter = Charter {
            ordinary,
            amendment,
            notice_ms,
            amendment_delay_ms,
            appeal_levels,
            appeal_window_ms: notice_ms,
            moderator_term_ms: amendment_delay_ms,
            recall: Threshold {
                quorum_percent: rec_q,
                approve_percent: rec_a,
            },
            pre_approval: false,
            pre_approval_reviewers,
        };

        prop_assert_eq!(charter.validate(), Ok(()));
        let Ok(json) = serde_json::to_string(&charter) else {
            return Err(TestCaseError::fail("Charter JSON serialization must succeed"));
        };
        let Ok(decoded) = serde_json::from_str::<Charter>(&json) else {
            return Err(TestCaseError::fail("Charter JSON deserialization must succeed"));
        };
        prop_assert_eq!(decoded, charter.clone());

        let mut bad_levels = charter.clone();
        bad_levels.appeal_levels = 0;
        prop_assert_eq!(bad_levels.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut bad_reviewers = charter.clone();
        bad_reviewers.pre_approval_reviewers = 0;
        prop_assert_eq!(bad_reviewers.validate(), Err(ConstitutionError::BadReviewerCount));

        let mut bad_period = charter;
        bad_period.notice_ms = MAX_PERIOD_MS + 1;
        prop_assert_eq!(
            bad_period.validate(),
            Err(ConstitutionError::PeriodTooLong { field: "notice_ms" }),
        );
    }

    #[test]
    fn prop_constitution_ratify_notice_amendment_delay_and_mismatch(
        opened_at_ms in 0_u64..=10_000_000_000_u64,
        elapsed_ms in 0_u64..=2_000_000_000_u64,
        new_delay_ms in 0_u64..=MAX_PERIOD_MS,
    ) {
        let charter = Charter::default();
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };

        // Mismatch checks: AmendCharter without charter, non-amendment with charter.
        let missing_charter = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &missing_charter, unanimous, opened_at_ms),
            Err(ConstitutionError::AmendmentMismatch),
        );
        let extra_charter = Proposal {
            power: Power::ContentRules,
            opened_at_ms,
            amended: Some(Charter::default()),
        };
        prop_assert_eq!(
            ratify(&charter, &extra_charter, unanimous, opened_at_ms),
            Err(ConstitutionError::AmendmentMismatch),
        );

        let mut next_charter = Charter::default();
        next_charter.amendment_delay_ms = new_delay_ms;
        let amend_prop = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: Some(next_charter),
        };
        let now_ms = opened_at_ms.saturating_add(elapsed_ms);
        let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
        let res = ratify(&charter, &amend_prop, unanimous, now_ms);

        if now_ms < until_ms {
            prop_assert_eq!(res, Ok(Outcome::NoticePending { until_ms }));
        } else {
            // Amendment delay must come from the charter IN FORCE, never the proposed charter.
            prop_assert_eq!(
                res,
                Ok(Outcome::Effective {
                    effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                }),
            );
        }
    }

    #[test]
    fn prop_population_policy_validation_and_json_roundtrip(
        cap in 0_u32..=100_u32,
        events in 0_u32..=1_000_u32,
        window_secs in 1_u64..=MAX_WINDOW_SECS,
    ) {
        let registry = build_registry();
        let mut policy = PopulationPolicy::default();
        prop_assert!(policy.is_unlimited());

        policy.population_caps.insert("participant".to_owned(), cap);
        policy.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.validate(&registry), Ok(()));
        prop_assert_eq!(policy.cap("participant"), Some(cap));
        prop_assert_eq!(
            policy.budget("participant"),
            Some(EventBudget {
                events,
                window_secs,
            }),
        );

        let Ok(json) = serde_json::to_string(&policy) else {
            return Err(TestCaseError::fail("PopulationPolicy JSON serialize must succeed"));
        };
        let Ok(decoded) = serde_json::from_str::<PopulationPolicy>(&json) else {
            return Err(TestCaseError::fail("PopulationPolicy JSON deserialize must succeed"));
        };
        prop_assert_eq!(decoded, policy);

        let mut bad_empty = PopulationPolicy::default();
        bad_empty.population_caps.insert(String::new(), 1);
        prop_assert_eq!(bad_empty.validate(&registry), Err(PolicyError::BadRoleName));

        let mut bad_unknown = PopulationPolicy::default();
        bad_unknown.population_caps.insert("ghost_role".to_owned(), 1);
        prop_assert_eq!(
            bad_unknown.validate(&registry),
            Err(PolicyError::UnknownRole("ghost_role".to_owned())),
        );

        let mut bad_window = PopulationPolicy::default();
        bad_window.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events: 10,
                window_secs: 0,
            },
        );
        prop_assert_eq!(
            bad_window.validate(&registry),
            Err(PolicyError::BadWindow("participant".to_owned())),
        );
    }

    #[test]
    fn prop_standing_population_cap_idempotent_admit_and_release(
        cap in 0_u32..=8_u32,
        extra in 1_u32..=6_u32,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("participant".to_owned(), cap);
        let mut pop = StandingPopulation::new();

        for i in 0..cap {
            let key = format!("k{i}");
            prop_assert_eq!(pop.admit(&policy, "participant", &key), Ok(()));
            // Re-admitting the same key is idempotent and never counts twice.
            prop_assert_eq!(pop.admit(&policy, "participant", &key), Ok(()));
            prop_assert!(pop.contains("participant", &key));
        }
        prop_assert_eq!(pop.count("participant"), usize::try_from(cap).unwrap_or(usize::MAX));
        prop_assert_eq!(pop.remaining_capacity(&policy, "participant"), Some(0));

        let overflow_key = format!("k{}", cap + extra);
        prop_assert_eq!(
            pop.admit(&policy, "participant", &overflow_key),
            Err(PopulationRefusal::CapReached {
                role: "participant".to_owned(),
                cap,
            }),
        );

        if cap > 0 {
            prop_assert!(pop.release("participant", "k0"));
            prop_assert!(!pop.release("participant", "k0"));
            prop_assert_eq!(pop.remaining_capacity(&policy, "participant"), Some(1));
            prop_assert_eq!(pop.admit(&policy, "participant", &overflow_key), Ok(()));

            let mut tighter = PopulationPolicy::default();
            tighter.population_caps.insert("participant".to_owned(), cap - 1);
            let over = pop.over_cap(&tighter);
            prop_assert_eq!(over.len(), 1);
            prop_assert_eq!(over[0].0.as_str(), "participant");
        }
    }

    #[test]
    fn prop_event_meter_window_alignment_exhaustion_and_prune(
        events in 0_u32..=12_u32,
        window_secs in 1_u64..=3_600_u64,
        base_secs in 0_u64..=1_000_000_u64,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        let mut meter = EventMeter::new();
        let start = base_secs - (base_secs % window_secs);

        prop_assert_eq!(meter.charge(&policy, "unlimited_role", base_secs), Charge::Unlimited);

        for i in 0..events {
            let expected_rem = events - i - 1;
            prop_assert_eq!(
                meter.charge(&policy, "participant", base_secs),
                Charge::Charged {
                    remaining: expected_rem,
                },
            );
            prop_assert_eq!(meter.remaining(&policy, "participant", base_secs), Some(expected_rem));
        }

        let refused = meter.charge(&policy, "participant", base_secs);
        prop_assert!(refused.is_exhausted());
        prop_assert!(!refused.is_allowed());
        if let Charge::Exhausted(notice) = refused {
            prop_assert_eq!(notice.role.as_str(), "participant");
            prop_assert_eq!(notice.used, events);
            prop_assert_eq!(notice.limit, events);
            prop_assert_eq!(notice.resets_at_secs, start.saturating_add(window_secs));
        }
        prop_assert_eq!(meter.exhausted(&policy, base_secs).len(), 1);

        let next_window = start.saturating_add(window_secs);
        let pruned = meter.prune_expired(&policy, next_window);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
        prop_assert_eq!(meter.remaining(&policy, "participant", next_window), Some(events));
    }

    #[test]
    fn prop_world_caps_catalog_uniqueness_and_registry_consistency(
        idx in 0_usize..CATALOG_ENTRIES.len(),
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        prop_assert!(!entry.name.is_empty());
        prop_assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
        prop_assert!(CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len());

        let mut seen = BTreeSet::new();
        for manifest in CATALOG_ENTRIES {
            prop_assert!(seen.insert(manifest.name));
        }
        for &name in CATALOG {
            prop_assert!(PROVIDER_REGISTRY.get(name).is_some());
        }
    }

    #[test]
    fn prop_world_caps_client_side_and_sensitive_default_exclusion(
        idx in 0_usize..CATALOG_ENTRIES.len(),
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        match entry.side {
            ProviderSide::Client => {
                prop_assert!(entry.name.starts_with("client."));
                prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            }
            ProviderSide::Host => {
                prop_assert!(!entry.name.starts_with("client."));
            }
        }

        for sensitive in ["http.fetch", "notify"] {
            let Some(manifest) = PROVIDER_REGISTRY.get(sensitive) else {
                return Err(TestCaseError::fail("sensitive provider must be registered"));
            };
            prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
        }
    }

    #[test]
    fn prop_cross_module_charter_population_and_catalog_governance(
        opened_at_ms in 0_u64..=1_000_000_000_u64,
        events in 1_u32..=5_u32,
        window_secs in 10_u64..=600_u64,
    ) {
        let charter = Charter::default();
        let registry = build_registry();
        let unanimous = Tally {
            eligible: 50,
            approve: 50,
            reject: 0,
        };
        let ready_at = opened_at_ms.saturating_add(charter.notice_ms);

        // Community can ratify QuotaPolicy directly.
        let quota_prop = Proposal {
            power: Power::QuotaPolicy,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &quota_prop, unanimous, ready_at),
            Ok(Outcome::Effective {
                effective_at_ms: ready_at,
            }),
        );

        // Admin-reserved ceiling changes await admin; invariants are forbidden.
        let ceiling_prop = Proposal {
            power: Power::SetCeiling,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &ceiling_prop, unanimous, ready_at),
            Ok(Outcome::AwaitsAdmin),
        );
        let widen_prop = Proposal {
            power: Power::WidenDisclosed,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &widen_prop, unanimous, ready_at),
            Ok(Outcome::Forbidden),
        );

        // Ratified quota policy validates and bounds EventMeter cleanly.
        let mut budgets = BTreeMap::new();
        budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        let policy = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: budgets,
        };
        prop_assert_eq!(policy.validate(&registry), Ok(()));

        let mut meter = EventMeter::new();
        let now_secs = ready_at / 1_000;
        for _ in 0..events {
            prop_assert!(meter.charge(&policy, "participant", now_secs).is_allowed());
        }
        prop_assert!(meter.charge(&policy, "participant", now_secs).is_exhausted());

        // Excluded catalog providers stay excluded regardless of community votes.
        let Some(fetch_manifest) = PROVIDER_REGISTRY.get("http.fetch") else {
            return Err(TestCaseError::fail("http.fetch must be registered"));
        };
        prop_assert_eq!(fetch_manifest.default_ceiling, DefaultCeiling::Excluded);
    }
}
