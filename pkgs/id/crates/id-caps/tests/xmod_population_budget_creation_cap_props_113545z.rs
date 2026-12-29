//! Cross-module property-based tests for `population_budget` and `creation_cap`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T11:35:45Z
//! - Run timestamp (America/Chicago): 2026-12-27T05:35:45-06:00
//! - Randomization seed: Gemini|2026-12-27T11:35:45Z|2026-12-27T05:35:45-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, Namespace, ObjectKind,
    SourceEvent,
};
use id_caps::population_budget::{
    EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use proptest::prelude::*;

fn rights_strategy() -> impl Strategy<Value = CreationRights> {
    prop_oneof![
        Just(CreationRights::OBJECTS),
        Just(CreationRights::LINKS),
        Just(CreationRights::ALL),
    ]
}

fn act_strategy() -> impl Strategy<Value = CreationAct> {
    prop_oneof![Just(CreationAct::Object), Just(CreationAct::Link)]
}

proptest! {
    #[test]
    fn standing_population_admit_idempotent_and_enforces_cap(
        cap in 0u32..=8u32,
        keys in prop::collection::vec("[a-z0-9]{2,8}", 1..=16),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);

        let mut pop = StandingPopulation::new();
        let mut admitted: BTreeSet<String> = BTreeSet::new();

        for key in &keys {
            let res = pop.admit(&policy, "visitor", key);
            if admitted.contains(key) {
                prop_assert!(res.is_ok());
            } else if admitted.len() < usize::try_from(cap).unwrap_or(usize::MAX) {
                prop_assert!(res.is_ok());
                admitted.insert(key.clone());
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "visitor".to_owned(),
                        cap,
                    })
                );
            }
            prop_assert_eq!(pop.count("visitor"), admitted.len());
            prop_assert_eq!(
                pop.remaining_capacity(&policy, "visitor"),
                Some(usize::try_from(cap).unwrap_or(usize::MAX).saturating_sub(admitted.len()))
            );
        }

        for key in &admitted {
            prop_assert!(pop.release("visitor", key));
            prop_assert!(!pop.release("visitor", key));
        }
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn event_meter_window_exhaustion_and_rollover(
        events in 1u32..=10u32,
        window_secs in 1u64..=MAX_WINDOW_SECS,
        start_secs in 1_000u64..=100_000u64,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget { events, window_secs },
        );

        let mut meter = EventMeter::new();
        for i in 0..events {
            let charge = meter.charge(&policy, "visitor", start_secs);
            prop_assert!(charge.is_allowed());
            prop_assert_eq!(
                meter.remaining(&policy, "visitor", start_secs),
                Some(events - i - 1)
            );
        }

        let over = meter.charge(&policy, "visitor", start_secs);
        prop_assert!(over.is_exhausted());
        prop_assert_eq!(meter.exhausted(&policy, start_secs).len(), 1);

        let rolled = start_secs.saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&policy, "visitor", rolled), Some(events));
        let next = meter.charge(&policy, "visitor", rolled);
        prop_assert!(next.is_allowed());
    }

    #[test]
    fn creation_cap_issue_attenuate_monotonicity_and_refusal(
        rights in rights_strategy(),
        quota in 1u64..=100u64,
        expires_at in 100u64..=10_000u64,
        nonce in any::<u64>(),
        narrow_quota in 0u64..=150u64,
        narrow_expiry in 50u64..=12_000u64,
    ) {
        let ns = Namespace::new("world.audit").unwrap();
        let k1 = ObjectKind::new("note").unwrap();
        let k2 = ObjectKind::new("card").unwrap();
        let kinds = BTreeSet::from([k1.clone(), k2]);

        let empty_holder = CreationCap::issue(CreationGrant {
            holder: String::new(),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights,
            quota,
            expires_at,
            nonce,
        });
        prop_assert_eq!(empty_holder, Err(IssueError::EmptyHolder));

        let cap = CreationCap::issue(CreationGrant {
            holder: "app.auditor".to_owned(),
            namespace: ns,
            kinds,
            rights,
            quota,
            expires_at,
            nonce,
        })
        .unwrap();

        let att_res = cap.attenuate(&Attenuation {
            kinds: Some(BTreeSet::from([k1])),
            rights: Some(rights),
            quota: Some(narrow_quota),
            expires_at: Some(narrow_expiry),
        });

        if narrow_quota > quota {
            prop_assert_eq!(
                att_res,
                Err(AttenuateError::LargerQuota {
                    held: quota,
                    requested: narrow_quota,
                })
            );
        } else if narrow_expiry > expires_at {
            prop_assert_eq!(
                att_res,
                Err(AttenuateError::LaterExpiry {
                    held: expires_at,
                    requested: narrow_expiry,
                })
            );
        } else {
            let narrowed = att_res.unwrap();
            prop_assert_eq!(narrowed.grant, cap.grant);
            prop_assert!(narrowed.quota <= cap.quota);
            prop_assert!(narrowed.expires_at <= cap.expires_at);
            prop_assert!(narrowed.kinds.is_subset(&cap.kinds));
        }
    }

    #[test]
    fn creation_ledger_quota_provenance_and_expiry(
        quota in 1u64..=6u64,
        act in act_strategy(),
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("world.ledger").unwrap();
        let kind = ObjectKind::new("item").unwrap();
        let cap = CreationCap::issue(CreationGrant {
            holder: "app.builder".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind.clone()]),
            rights: act.right(),
            quota,
            expires_at: 500,
            nonce,
        })
        .unwrap();

        let req = CreationRequest {
            namespace: ns,
            kind,
            act,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "m-1".to_owned(),
            },
        };

        let mut ledger = CreationLedger::new();
        prop_assert!(matches!(
            ledger.authorize(&cap, &req, 500),
            Err(CreationDenial::Expired { .. })
        ), "expected Err(CreationDenial::Expired)");

        for seq in 1..=quota {
            let prov = ledger.authorize(&cap, &req, 499).unwrap();
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(prov.digest(), prov.digest());
            prop_assert_eq!(ledger.used(&cap.grant), seq);
        }

        let denied = ledger.authorize(&cap, &req, 499);
        prop_assert!(matches!(denied, Err(CreationDenial::QuotaExhausted(_))), "expected Err(CreationDenial::QuotaExhausted)");
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }

    #[test]
    fn cross_module_standing_member_creation_bounded_by_event_meter_and_quota(
        event_limit in 1u32..=5u32,
        creation_quota in 1u64..=5u64,
        nonce in any::<u64>(),
    ) {
        let mut policy = PopulationPolicy {
            population_caps: BTreeMap::from([("builder".to_owned(), 1u32)]),
            event_budgets: BTreeMap::from([(
                "builder".to_owned(),
                EventBudget {
                    events: event_limit,
                    window_secs: 60,
                },
            )]),
        };
        let mut pop = StandingPopulation::new();
        prop_assert!(pop.admit(&policy, "builder", "key-1").is_ok());
        prop_assert!(pop.admit(&policy, "builder", "key-2").is_err());

        let ns = Namespace::new("world.xmod").unwrap();
        let kind = ObjectKind::new("tile").unwrap();
        let cap = CreationCap::issue(CreationGrant {
            holder: "key-1".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind.clone()]),
            rights: CreationRights::ALL,
            quota: creation_quota,
            expires_at: 2_000,
            nonce,
        })
        .unwrap();
        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Fetch {
                url: "https://example.invalid/feed".to_owned(),
                capture: [9u8; 32],
            },
        };

        let mut meter = EventMeter::new();
        let mut ledger = CreationLedger::new();
        let effective_limit = u64::from(event_limit).min(creation_quota);
        let mut succeeded = 0u64;

        for _ in 0..(u64::from(event_limit).max(creation_quota) + 2) {
            if meter.charge(&policy, "builder", 1_000).is_allowed()
                && ledger.authorize(&cap, &req, 1_000).is_ok()
            {
                succeeded += 1;
            }
        }
        prop_assert_eq!(succeeded, effective_limit);
        policy.population_caps.clear();
        prop_assert_eq!(pop.over_cap(&policy).len(), 0);
    }
}
