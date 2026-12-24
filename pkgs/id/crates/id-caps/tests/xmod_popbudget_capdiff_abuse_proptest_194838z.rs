//! Cross-module property-based tests for `population_budget`, `cap_diff`,
//! and `abuse_terms` (audit batch 2026-12-24T19:48:38Z).
//!
//! Covers standing-population admission/release/cap-lowering invariants,
//! aligned fixed-window event metering and pruning, capability-class subsumption
//! partial order and fail-closed `CapDiff` comparisons, and `RateTerms` /
//! `AbuseTerms` validation boundaries and bucket-limit soundness.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST,
    MAX_WINDOW_SECS as ABUSE_MAX_WINDOW_SECS, RateTerms,
};
use id_caps::agent_majority::starter_visitor_role;
use id_caps::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS as POP_MAX_WINDOW_SECS, PolicyError,
    PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::MAX_NAME_BYTES;
use proptest::prelude::*;

fn test_registry() -> RoleRegistry {
    let mut reg = RoleRegistry::new("world");
    reg.install_starters("owner", 1_800_000_000);
    let _ = reg.upsert(starter_visitor_role(), "owner", 1_800_000_000);
    reg
}

fn arb_known_class() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just(CLASS_NONE),
        Just(CLASS_FS_SANDBOX),
        Just(CLASS_FS_READ_ARBITRARY),
        Just(CLASS_DEVICE_MICROPHONE),
        Just(CLASS_DEVICE_MICROPHONE_CAPTURE),
        Just(CLASS_LAYOUT_PAGE),
        Just(CLASS_LAYOUT_PAGES),
        Just(CLASS_LAYOUT_BACKGROUND),
        Just(CLASS_NET_OUT),
        Just(CLASS_UNKNOWN),
        Just("net.host.example.com"),
        Just("net.host.api.internal"),
        Just("chat.read"),
        Just("chat.write"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_standing_population_cap_idempotency_and_lowering(
        cap in 0u32..=12u32,
        lower_cap in 0u32..=12u32,
        keys in prop::collection::vec("[a-z]{1,6}", 1..=20),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);

        let mut pop = StandingPopulation::new();
        let mut expected_admitted = BTreeSet::new();

        for key in &keys {
            let res = pop.admit(&policy, "visitor", key);
            if expected_admitted.contains(key) {
                // Reconnect of an already-standing key is always idempotent.
                prop_assert_eq!(res, Ok(()));
            } else if expected_admitted.len() < cap as usize {
                prop_assert_eq!(res, Ok(()));
                expected_admitted.insert(key.clone());
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "visitor".to_owned(),
                        cap,
                    })
                );
            }
            prop_assert_eq!(pop.count("visitor"), expected_admitted.len());
            prop_assert_eq!(
                pop.remaining_capacity(&policy, "visitor"),
                Some((cap as usize).saturating_sub(expected_admitted.len()))
            );
        }

        // Lowering the cap reports over_cap without evicting existing members.
        let mut lowered = PopulationPolicy::default();
        lowered.population_caps.insert("visitor".to_owned(), lower_cap);
        let over = pop.over_cap(&lowered);
        if expected_admitted.len() > lower_cap as usize {
            prop_assert_eq!(over, vec![("visitor".to_owned(), expected_admitted.len(), lower_cap)]);
        } else {
            prop_assert!(over.is_empty());
        }

        // Releasing every admitted key empties the role cleanly.
        for key in &expected_admitted {
            prop_assert!(pop.contains("visitor", key));
            prop_assert!(pop.release("visitor", key));
            prop_assert!(!pop.release("visitor", key));
        }
        prop_assert_eq!(pop.count("visitor"), 0);
        prop_assert_eq!(pop.role_count(), 0);
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn prop_event_meter_aligned_windows_exhaustion_and_pruning(
        events in 0u32..=15u32,
        window_secs in 1u64..=3_600u64,
        base_now in 0u64..=10_000_000u64,
        attempts in 1usize..=20usize,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );

        let mut meter = EventMeter::new();
        let aligned_start = base_now - (base_now % window_secs);
        let expected_reset = aligned_start.saturating_add(window_secs);

        for i in 0..attempts {
            let ch = meter.charge(&policy, "visitor", base_now);
            if (i as u32) < events {
                prop_assert!(ch.is_allowed());
                prop_assert!(!ch.is_exhausted());
                prop_assert_eq!(
                    ch,
                    Charge::Charged {
                        remaining: events - (i as u32) - 1,
                    }
                );
            } else {
                prop_assert!(ch.is_exhausted());
                prop_assert!(!ch.is_allowed());
                if let Charge::Exhausted(notice) = ch {
                    prop_assert_eq!(notice.role, "visitor");
                    prop_assert_eq!(notice.used, events);
                    prop_assert_eq!(notice.limit, events);
                    prop_assert_eq!(notice.resets_at_secs, expected_reset);
                }
            }
        }

        let expected_rem = events.saturating_sub(attempts as u32);
        prop_assert_eq!(meter.remaining(&policy, "visitor", base_now), Some(expected_rem));
        prop_assert_eq!(meter.exhausted(&policy, base_now).is_empty(), expected_rem > 0);

        // Moving to the next aligned window resets remaining and allows pruning of expired window.
        let next_window_now = expected_reset;
        prop_assert_eq!(meter.remaining(&policy, "visitor", next_window_now), Some(events));
        let pruned = meter.prune_expired(&policy, next_window_now);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn prop_population_policy_validation_boundaries(
        window_secs in any::<u64>(),
        events in any::<u32>(),
        too_long_extra in 1usize..=16usize,
    ) {
        let reg = test_registry();

        // Empty role name -> BadRoleName.
        let mut empty_role = PopulationPolicy::default();
        empty_role.population_caps.insert(String::new(), 1);
        prop_assert_eq!(empty_role.validate(&reg), Err(PolicyError::BadRoleName));

        // Overlong role name -> BadRoleName.
        let mut long_role = PopulationPolicy::default();
        long_role.population_caps.insert("a".repeat(MAX_NAME_BYTES + too_long_extra), 1);
        prop_assert_eq!(long_role.validate(&reg), Err(PolicyError::BadRoleName));

        // Unknown role -> UnknownRole.
        let mut unknown = PopulationPolicy::default();
        unknown.population_caps.insert("unregistered_role_xyz".to_owned(), 5);
        prop_assert_eq!(
            unknown.validate(&reg),
            Err(PolicyError::UnknownRole("unregistered_role_xyz".to_owned()))
        );

        // Window boundary check on registered "visitor" role.
        let mut pol = PopulationPolicy::default();
        pol.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
        if window_secs == 0 || window_secs > POP_MAX_WINDOW_SECS {
            prop_assert_eq!(pol.validate(&reg), Err(PolicyError::BadWindow("visitor".to_owned())));
        } else {
            prop_assert_eq!(pol.validate(&reg), Ok(()));
        }
    }

    #[test]
    fn prop_cap_diff_subsumption_partial_order_and_maximal_idempotence(
        base_vec in prop::collection::vec(arb_known_class(), 0..=8),
        new_vec in prop::collection::vec(arb_known_class(), 0..=8),
        host_suffix in "[a-z0-9.-]{1,16}",
    ) {
        // Reflexivity & bottom element (cap.none).
        for &c in base_vec.iter().chain(new_vec.iter()) {
            prop_assert!(subsumes(c, c));
            prop_assert!(subsumes(c, CLASS_NONE));
        }
        // Layout ladder transitivity and strictness.
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));

        // Per-host subsumption under net.out, rejecting wildcards and whitespace.
        let valid_host = format!("net.host.{host_suffix}");
        prop_assert!(subsumes(CLASS_NET_OUT, &valid_host));
        let wildcard_host = format!("net.host.*.{host_suffix}");
        prop_assert!(!subsumes(CLASS_NET_OUT, &wildcard_host));
        let spaced_host = format!("net.host.{host_suffix} bad");
        prop_assert!(!subsumes(CLASS_NET_OUT, &spaced_host));

        // maximal_classes is idempotent and preserves coverage.
        let base_set: BTreeSet<&str> = base_vec.into_iter().collect();
        let new_set: BTreeSet<&str> = new_vec.into_iter().collect();
        let max_base = maximal_classes(&base_set);
        prop_assert_eq!(maximal_classes(&max_base), max_base.clone());
        for &c in &base_set {
            prop_assert!(covered_by(&max_base, c));
        }

        // compare(B, B) is always silent; compare(B, N) triggers iff some c in N is uncovered.
        prop_assert!(compare(&base_set, &base_set).is_silent());
        let diff = compare(&base_set, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.len(), diff.new_classes.len());
        for c in &diff.new_classes {
            prop_assert!(!covered_by(&base_set, c.as_str()));
            prop_assert!(diff.contains(c.as_str()));
        }

        // Fail-closed uncomputable_diff always triggers and contains unknown.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn prop_abuse_terms_validation_and_bucket_limits_soundness(
        burst in 0u32..=12_000u32,
        window_secs in 0u32..=4_000u32,
    ) {
        let def = AbuseTerms::default();
        prop_assert_eq!(def.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(def.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(def.validate().is_ok());

        let rate = RateTerms::new(burst, window_secs);
        let terms = AbuseTerms { chat: rate };
        let valid_expected = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= ABUSE_MAX_WINDOW_SECS
            && burst >= window_secs;

        prop_assert_eq!(rate.validate().is_ok(), valid_expected);
        prop_assert_eq!(terms.validate().is_ok(), valid_expected);

        if valid_expected {
            let limits = rate.bucket_limits();
            prop_assert!(limits.frames_per_sec >= 1);
            prop_assert_eq!(limits.frame_burst, u64::from(burst));
            prop_assert_eq!(limits.bytes_per_sec, 0);
            prop_assert_eq!(limits.byte_burst, 0);

            let pol = terms.chat_policy();
            prop_assert_eq!(pol.authorized, limits);
            prop_assert_eq!(pol.pre_authorization, limits);
            prop_assert_eq!(pol.max_connections_per_peer, usize::MAX);

            let json = serde_json::to_string(&terms).unwrap();
            let round: AbuseTerms = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(round, terms);
        }
    }
}
