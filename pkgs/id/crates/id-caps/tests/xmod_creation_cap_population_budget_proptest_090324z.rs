//! Cross-module property-based tests for `creation_cap` x `population_budget`
//! (`id-caps` audit run `2026-12-26T09:03:24Z`).
//!
//! Verifies shared-grant quota monotonicity and attenuation in
//! [`id_caps::creation_cap`] alongside [`id_caps::population_budget`] standing
//! population caps, event-meter window accounting, exhaustion notices, and
//! policy validation.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_majority::starter_visitor_role;
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, Namespace, ObjectKind, SourceEvent, CreationRights,
};
use id_caps::population_budget::{
    Charge, EventBudget, MAX_WINDOW_SECS, PolicyError, PopulationPolicy, PopulationRefusal,
    StandingPopulation, EventMeter,
};
use id_caps::role_config::RoleRegistry;
use proptest::prelude::*;

fn make_registry() -> Result<RoleRegistry, TestCaseError> {
    let mut registry = RoleRegistry::new("world");
    registry.install_starters("owner", 1_800_000_000);
    if registry
        .upsert(starter_visitor_role(), "owner", 1_800_000_000)
        .decision
        .is_err()
    {
        return Err(TestCaseError::fail("starter_visitor_role upsert failed"));
    }
    Ok(registry)
}

fn make_cap(
    quota: u64,
    expires_at: u64,
    rights: CreationRights,
    nonce: u64,
) -> Result<(CreationCap, Namespace, ObjectKind), TestCaseError> {
    let ns = Namespace::new("world.objects")
        .map_err(|err| TestCaseError::fail(format!("valid namespace failed: {err}")))?;
    let kind = ObjectKind::new("note")
        .map_err(|err| TestCaseError::fail(format!("valid kind failed: {err}")))?;
    let cap = CreationCap::issue(CreationGrant {
        holder: "agent-alpha".to_owned(),
        namespace: ns.clone(),
        kinds: BTreeSet::from([kind.clone()]),
        rights,
        quota,
        expires_at,
        nonce,
    })
    .map_err(|err| TestCaseError::fail(format!("valid grant failed: {err}")))?;
    Ok((cap, ns, kind))
}

fn make_request(ns: &Namespace, kind: &ObjectKind, act: CreationAct, idx: u8) -> CreationRequest {
    CreationRequest {
        namespace: ns.clone(),
        kind: kind.clone(),
        act,
        source: SourceEvent::Fetch {
            url: format!("https://example.invalid/item/{idx}"),
            capture: [idx; 32],
        },
    }
}

proptest! {
    #[test]
    fn attenuated_creation_quota_and_event_meter_enforce_monotonic_bounds(
        parent_quota in 1u64..=12u64,
        sub_ratio in 0u64..=12u64,
        budget_events in 1u32..=12u32,
        window_secs in 1u64..=3_600u64,
        now_secs in 10u64..=5_000u64,
    ) {
        let sub_quota = sub_ratio.min(parent_quota);
        let (parent_cap, ns, kind) = make_cap(parent_quota, now_secs + 1_000, CreationRights::ALL, 7)?;
        let Ok(child_cap) = parent_cap.attenuate(&Attenuation {
            quota: Some(sub_quota),
            ..Attenuation::default()
        }) else {
            return Err(TestCaseError::fail("narrowing quota must succeed"));
        };
        prop_assert_eq!(child_cap.grant, parent_cap.grant);

        // Widening quota must fail closed.
        let wider = parent_quota.saturating_add(1);
        if wider > parent_quota {
            prop_assert_eq!(
                parent_cap.attenuate(&Attenuation {
                    quota: Some(wider),
                    ..Attenuation::default()
                }),
                Err(AttenuateError::LargerQuota {
                    held: parent_quota,
                    requested: wider,
                })
            );
        }

        let mut ledger = CreationLedger::new();
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events: budget_events,
                window_secs,
            },
        );
        let mut meter = EventMeter::new();

        let attempts = parent_quota.max(u64::from(budget_events)) + 2;
        for step in 0..attempts {
            let req = make_request(&ns, &kind, CreationAct::Object, step as u8);
            let auth_res = ledger.authorize(&child_cap, &req, now_secs);
            if step < sub_quota {
                let Ok(prov) = auth_res else {
                    return Err(TestCaseError::fail("creation below attenuated quota must succeed"));
                };
                prop_assert_eq!(prov.sequence, step + 1);
                prop_assert_eq!(prov.digest(), prov.digest());
            } else {
                prop_assert!(matches!(auth_res, Err(CreationDenial::QuotaExhausted(_))));
            }

            let charge = meter.charge(&policy, "visitor", now_secs);
            if step < u64::from(budget_events) {
                prop_assert_eq!(
                    charge.clone(),
                    Charge::Charged {
                        remaining: budget_events - (step as u32) - 1,
                    }
                );
                prop_assert!(charge.is_allowed());
            } else {
                prop_assert!(charge.is_exhausted());
            }
        }

        prop_assert_eq!(ledger.used(&parent_cap.grant), sub_quota);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
        prop_assert_eq!(meter.remaining(&policy, "visitor", now_secs), Some(0));
        prop_assert_eq!(meter.exhausted(&policy, now_secs).len(), 1);
    }

    #[test]
    fn standing_population_admit_release_conserves_capacity(
        cap in 0u32..=8u32,
        member_ids in prop::collection::vec(0u8..=12u8, 1..25),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);
        let mut pop = StandingPopulation::new();
        // Production counts/remaining capacity are usize; the policy cap
        // itself stays u32.
        let cap_usize = cap as usize;

        for id in &member_ids {
            let key = format!("agent-{id}");
            let already = pop.contains("visitor", &key);
            let before = pop.count("visitor");
            let res = pop.admit(&policy, "visitor", &key);
            if already || before < cap_usize {
                prop_assert_eq!(res, Ok(()));
                prop_assert!(pop.contains("visitor", &key));
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "visitor".to_owned(),
                        cap,
                    })
                );
            }
            let current = pop.count("visitor");
            prop_assert!(current <= cap_usize);
            prop_assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(cap_usize - current));
        }

        let before_release = pop.count("visitor");
        if before_release > 0 {
            let mut released = false;
            for id in 0u8..=12u8 {
                let key = format!("agent-{id}");
                if pop.release("visitor", &key) {
                    released = true;
                    break;
                }
            }
            prop_assert!(released);
            prop_assert_eq!(pop.count("visitor"), before_release - 1);
            prop_assert_eq!(
                pop.remaining_capacity(&policy, "visitor"),
                Some(cap_usize - (before_release - 1))
            );
        }
    }

    #[test]
    fn creation_denial_precedence_preserves_ledger_count(
        quota in 0u64..=3u64,
        expires_at in 50u64..=500u64,
    ) {
        let (cap, ns, kind) = make_cap(quota, expires_at, CreationRights::OBJECTS, 42)?;
        let other_ns = Namespace::new("other.ns")
            .map_err(|err| TestCaseError::fail(format!("valid namespace failed: {err}")))?;
        let other_kind = ObjectKind::new("link_only")
            .map_err(|err| TestCaseError::fail(format!("valid kind failed: {err}")))?;

        let mut ledger = CreationLedger::new();
        let bad_all = make_request(&other_ns, &other_kind, CreationAct::Link, 1);

        // 1. Expired wins over wrong namespace/kind/act/quota.
        prop_assert_eq!(
            ledger.authorize(&cap, &bad_all, expires_at),
            Err(CreationDenial::Expired {
                expires_at,
                now: expires_at,
            })
        );
        // 2. WrongNamespace wins over wrong kind/act/quota.
        prop_assert!(
            matches!(
                ledger.authorize(&cap, &bad_all, expires_at - 1),
                Err(CreationDenial::WrongNamespace { .. })
            ),
            "expected WrongNamespace denial"
        );
        // 3. KindNotGranted wins over wrong act/quota.
        let bad_kind_act = make_request(&ns, &other_kind, CreationAct::Link, 2);
        prop_assert_eq!(
            ledger.authorize(&cap, &bad_kind_act, expires_at - 1),
            Err(CreationDenial::KindNotGranted(other_kind))
        );
        // 4. ActNotGranted wins over quota.
        let bad_act = make_request(&ns, &kind, CreationAct::Link, 3);
        prop_assert_eq!(
            ledger.authorize(&cap, &bad_act, expires_at - 1),
            Err(CreationDenial::ActNotGranted(CreationAct::Link))
        );
        // No refused request may mutate the ledger count.
        prop_assert_eq!(ledger.used(&cap.grant), 0);
    }

    #[test]
    fn policy_validation_and_event_meter_window_reset_and_prune(
        events in 1u32..=10u32,
        window_secs in 1u64..=3_600u64,
        base_time in 0u64..=100_000u64,
    ) {
        let registry = make_registry()?;
        let valid_policy = PopulationPolicy {
            population_caps: BTreeMap::from([("visitor".to_owned(), 4)]),
            event_budgets: BTreeMap::from([(
                "visitor".to_owned(),
                EventBudget {
                    events,
                    window_secs,
                },
            )]),
        };
        prop_assert_eq!(valid_policy.validate(&registry), Ok(()));
        prop_assert!(!valid_policy.is_unlimited());

        let zero_window = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: BTreeMap::from([(
                "visitor".to_owned(),
                EventBudget {
                    events,
                    window_secs: 0,
                },
            )]),
        };
        prop_assert_eq!(
            zero_window.validate(&registry),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );

        let huge_window = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: BTreeMap::from([(
                "visitor".to_owned(),
                EventBudget {
                    events,
                    window_secs: MAX_WINDOW_SECS + 1,
                },
            )]),
        };
        prop_assert_eq!(
            huge_window.validate(&registry),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );

        let mut meter = EventMeter::new();
        let _ = meter.charge(&valid_policy, "visitor", base_time);
        prop_assert_eq!(meter.tracked_roles(), 1);

        let next_window = (base_time - (base_time % window_secs)).saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&valid_policy, "visitor", next_window), Some(events));
        let evicted = meter.prune_expired(&valid_policy, next_window);
        prop_assert_eq!(evicted, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }
}
