//! Property-based tests covering `cap_profile`, `population_budget`, and
//! `account_quota` invariants plus a cross-module capability/population/quota bridge.
//!
//! Producer Run 129 (`155448z`), base `79fde9953b0102597dfaf345b69855a1b5a0d7be`.
//! Refs #20785, Refs #4403.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use id_caps::agent_majority::starter_visitor_role;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PolicyError, PopulationPolicy,
    PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::{MAX_NAME_BYTES, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn usable_catalog_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .filter(|name| *name != "RegistryProbe")
        .collect()
}

fn starter_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new("world-r129");
    let _ = registry.install_starters("owner", 1_800_000_000);
    let _ = registry.upsert(starter_visitor_role(), "owner", 1_800_000_000);
    registry
}

fn visitor_policy(cap: Option<u32>, budget: Option<(u32, u64)>) -> PopulationPolicy {
    let mut policy = PopulationPolicy::default();
    if let Some(c) = cap {
        policy.population_caps.insert(String::from("visitor"), c);
    }
    if let Some((events, window_secs)) = budget {
        policy.event_budgets.insert(
            String::from("visitor"),
            EventBudget {
                events,
                window_secs,
            },
        );
    }
    policy
}

proptest! {
    #[test]
    fn prop_cap_profile_cap_name_validation_and_ord_consistency(
        idx_a in 0usize..1000usize,
        idx_b in 0usize..1000usize,
        unknown_suffix in "[a-z0-9_]{1,16}",
    ) {
        let names = usable_catalog_names();
        prop_assert!(!names.is_empty());

        let name_a = names[idx_a % names.len()];
        let name_b = names[idx_b % names.len()];

        let parsed_a = CapName::parse(name_a);
        let parsed_b = CapName::parse(name_b);
        prop_assert!(parsed_a.is_ok());
        prop_assert!(parsed_b.is_ok());

        if let (Ok(a), Ok(b)) = (parsed_a, parsed_b) {
            prop_assert_eq!(a.as_str(), name_a);
            prop_assert_eq!(a.manifest().name, name_a);
            prop_assert_eq!(a.cmp(&b), name_a.cmp(name_b));
            prop_assert_eq!(a == b, name_a == name_b);
        }

        // Wildcard, sentinel marker, test probe, and unknown names are always refused.
        prop_assert_eq!(
            CapName::parse("*"),
            Err(CapProfileError::UnknownCapability {
                name: String::from("*"),
            })
        );
        prop_assert_eq!(
            CapName::parse("<unknown>"),
            Err(CapProfileError::UnknownCapability {
                name: String::from("<unknown>"),
            })
        );
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );

        let unknown = format!("nonexistent.cap_{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&unknown),
            Err(CapProfileError::UnknownCapability { name: unknown })
        );
    }

    #[test]
    fn prop_cap_profile_doc_roundtrip_and_set_algebra(
        req_a_idx in 0usize..1000usize,
        req_b_idx in 0usize..1000usize,
        opt_idx in 0usize..1000usize,
        other_idx in 0usize..1000usize,
        include_optional in any::<bool>(),
    ) {
        let names = usable_catalog_names();
        prop_assert!(!names.is_empty());

        let req_a = names[req_a_idx % names.len()];
        let req_b = names[req_b_idx % names.len()];
        let opt_c = names[opt_idx % names.len()];
        let other_d = names[other_idx % names.len()];

        let optional = if include_optional {
            vec![OptionalClause {
                id: String::from("opt-1"),
                expr: CapExpr::Prefer(vec![CapExpr::atom(opt_c)]),
                degrade_note: Some(String::from("degrades cleanly")),
            }]
        } else {
            Vec::new()
        };

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![CapExpr::atom(req_a), CapExpr::atom(req_b)]),
            optional,
        };

        let profile_res = TypedCapProfile::from_doc(&doc);
        prop_assert!(profile_res.is_ok());
        if let Ok(profile) = profile_res {
            // Lossless document round-trip.
            prop_assert_eq!(profile.to_doc(), doc);
            prop_assert_eq!(profile.has_optional(), include_optional);
            prop_assert_eq!(profile.optional_clause("opt-1").is_some(), include_optional);
            prop_assert!(profile.optional_clause("missing-clause").is_none());

            // Union identity: names() == required_names() U optional_names().
            let union: BTreeSet<CapName> = profile
                .required_names()
                .union(&profile.optional_names())
                .copied()
                .collect();
            prop_assert_eq!(profile.names(), union);

            if let Ok(ca) = CapName::parse(req_a) {
                prop_assert!(profile.contains(ca));
            }
            if let Ok(cb) = CapName::parse(req_b) {
                prop_assert!(profile.contains(cb));
            }

            // Subset reflexivity and diff inclusion.
            prop_assert!(profile.is_subset_of(&profile));
            prop_assert!(profile.names_not_in(&profile).is_empty());
            prop_assert!(profile.required_names_not_in(&profile).is_empty());

            let other_doc = CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom(other_d),
                optional: Vec::new(),
            };
            if let Ok(other) = TypedCapProfile::from_doc(&other_doc) {
                let all_diff = profile.names_not_in(&other);
                let req_diff = profile.required_names_not_in(&other);
                prop_assert!(req_diff.is_subset(&all_diff));
                prop_assert_eq!(profile.is_subset_of(&other), all_diff.is_empty());
            }
        }
    }

    #[test]
    fn prop_cap_profile_first_unknown_name_refusal_and_toml_parse(
        valid_idx in 0usize..1000usize,
        bad_suffix in "[a-z0-9]{2,10}",
    ) {
        let names = usable_catalog_names();
        let valid = names[valid_idx % names.len()];
        let bad = format!("bogus.cap_{bad_suffix}");

        let toml_input = format!(
            "schema_version = 1\nrequired = {{ op = \"all_of\", items = [{{ cap = \"{valid}\" }}, {{ cap = \"{bad}\" }}] }}\n"
        );
        let parsed = TypedCapProfile::parse_toml(&toml_input);
        prop_assert_eq!(
            parsed,
            Err(CapProfileError::UnknownCapability { name: bad })
        );
    }

    #[test]
    fn prop_population_policy_validation_bounds(
        cap in 0u32..500u32,
        events in 0u32..1000u32,
        valid_window in 1u64..=MAX_WINDOW_SECS,
        over_window_delta in 1u64..100_000u64,
        unknown_role in "unreg_[a-z0-9]{2,10}",
    ) {
        let registry = starter_registry();

        // Valid policy with registered role and window in 1..=MAX_WINDOW_SECS passes.
        let ok_policy = visitor_policy(Some(cap), Some((events, valid_window)));
        prop_assert_eq!(ok_policy.validate(&registry), Ok(()));
        prop_assert!(!ok_policy.is_unlimited());
        prop_assert_eq!(ok_policy.cap("visitor"), Some(cap));
        prop_assert_eq!(
            ok_policy.budget("visitor"),
            Some(EventBudget {
                events,
                window_secs: valid_window,
            })
        );

        // Zero window is rejected.
        let zero_win = visitor_policy(None, Some((events, 0)));
        prop_assert_eq!(
            zero_win.validate(&registry),
            Err(PolicyError::BadWindow(String::from("visitor")))
        );

        // Window > MAX_WINDOW_SECS is rejected.
        let over_win = visitor_policy(
            None,
            Some((events, MAX_WINDOW_SECS.saturating_add(over_window_delta))),
        );
        prop_assert_eq!(
            over_win.validate(&registry),
            Err(PolicyError::BadWindow(String::from("visitor")))
        );

        // Empty and over-length role names are rejected with BadRoleName.
        let mut empty_role = PopulationPolicy::default();
        empty_role.population_caps.insert(String::new(), 1);
        prop_assert_eq!(empty_role.validate(&registry), Err(PolicyError::BadRoleName));

        let mut long_role = PopulationPolicy::default();
        long_role
            .population_caps
            .insert("r".repeat(MAX_NAME_BYTES + 1), 1);
        prop_assert_eq!(long_role.validate(&registry), Err(PolicyError::BadRoleName));

        // Unregistered role name is rejected with UnknownRole.
        let mut unknown_pol = PopulationPolicy::default();
        unknown_pol.population_caps.insert(unknown_role.clone(), cap);
        prop_assert_eq!(
            unknown_pol.validate(&registry),
            Err(PolicyError::UnknownRole(unknown_role))
        );
    }

    #[test]
    fn prop_standing_population_cap_idempotency_and_over_cap(
        cap in 0u32..=12u32,
        lower_ratio in 0u32..=100u32,
    ) {
        let policy = visitor_policy(Some(cap), None);
        let mut pop = StandingPopulation::new();

        // Admit up to `cap` distinct keys.
        for i in 0..cap {
            let key = format!("key-{i}");
            prop_assert_eq!(pop.admit(&policy, "visitor", &key), Ok(()));
            // Re-admitting an existing key is idempotent and does not double-count.
            prop_assert_eq!(pop.admit(&policy, "visitor", &key), Ok(()));
            prop_assert!(pop.contains("visitor", &key));
        }

        let cap_usize = usize::try_from(cap).unwrap_or(usize::MAX);
        prop_assert_eq!(pop.count("visitor"), cap_usize);
        prop_assert_eq!(pop.total_members(), cap_usize);
        prop_assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(0));
        prop_assert_eq!(pop.role_count(), usize::from(cap > 0));

        // Next distinct key is refused with CapReached.
        prop_assert_eq!(
            pop.admit(&policy, "visitor", "key-overflow"),
            Err(PopulationRefusal::CapReached {
                role: String::from("visitor"),
                cap,
            })
        );
        prop_assert!(!pop.contains("visitor", "key-overflow"));

        // Lowering the cap reports over_cap without evicting standing members.
        let lowered_cap = (cap * lower_ratio) / 100;
        let lowered_policy = visitor_policy(Some(lowered_cap), None);
        let over = pop.over_cap(&lowered_policy);
        if cap > lowered_cap {
            prop_assert_eq!(
                over,
                vec![(String::from("visitor"), cap_usize, lowered_cap)]
            );
            prop_assert_eq!(pop.remaining_capacity(&lowered_policy, "visitor"), Some(0));
        } else {
            prop_assert!(over.is_empty());
        }

        // Releasing one key (when cap > 0) opens exactly one slot.
        if cap > 0 {
            prop_assert!(pop.release("visitor", "key-0"));
            prop_assert!(!pop.release("visitor", "key-0"));
            prop_assert_eq!(pop.count("visitor"), cap_usize - 1);
            prop_assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(1));
            prop_assert_eq!(pop.admit(&policy, "visitor", "key-replacement"), Ok(()));
            prop_assert_eq!(pop.count("visitor"), cap_usize);
        }
    }

    #[test]
    fn prop_event_meter_window_alignment_exhaustion_and_pruning(
        events in 0u32..=15u32,
        window_secs in 1u64..=3_600u64,
        base_secs in 10_000u64..1_000_000u64,
    ) {
        let policy = visitor_policy(None, Some((events, window_secs)));
        let mut meter = EventMeter::new();

        // Unlimited role is always allowed and untracked.
        let unlim = meter.charge(&policy, "unlimited-role", base_secs);
        prop_assert_eq!(unlim.clone(), Charge::Unlimited);
        prop_assert!(unlim.is_allowed());
        prop_assert!(!unlim.is_exhausted());
        prop_assert_eq!(meter.remaining(&policy, "unlimited-role", base_secs), None);

        let aligned_start = base_secs - (base_secs % window_secs);
        let expected_reset = aligned_start.saturating_add(window_secs);

        // Exactly `events` charges succeed with strictly decreasing remaining count.
        for i in 0..events {
            let res = meter.charge(&policy, "visitor", base_secs);
            prop_assert_eq!(
                res.clone(),
                Charge::Charged {
                    remaining: events - (i + 1),
                }
            );
            prop_assert!(res.is_allowed());
            prop_assert_eq!(
                meter.remaining(&policy, "visitor", base_secs),
                Some(events - (i + 1))
            );
        }

        // Next charge is exhausted with exact aligned reset timestamp.
        let ex = meter.charge(&policy, "visitor", base_secs);
        prop_assert!(ex.is_exhausted());
        prop_assert!(!ex.is_allowed());
        if let Charge::Exhausted(notice) = ex {
            prop_assert_eq!(notice.role.as_str(), "visitor");
            prop_assert_eq!(notice.used, events);
            prop_assert_eq!(notice.limit, events);
            prop_assert_eq!(notice.resets_at_secs, expected_reset);
        }

        let notices = meter.exhausted(&policy, base_secs);
        prop_assert_eq!(notices.len(), 1);
        prop_assert_eq!(meter.tracked_roles(), 1);

        // Advancing to expected_reset starts a fresh window and prunes the old entry.
        prop_assert!(meter.exhausted(&policy, expected_reset).is_empty());
        prop_assert_eq!(meter.remaining(&policy, "visitor", expected_reset), Some(events));
        let pruned = meter.prune_expired(&policy, expected_reset);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn prop_account_quotas_validation_and_fuel_refusal_math(
        max_worlds in 0u32..50u32,
        max_storage in 0u64..100_000u64,
        max_fuel in 0u64..100_000u64,
        limit in 0u64..=u64::MAX,
        charged in 0u64..=u64::MAX,
        requested in 0u64..=u64::MAX,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: max_fuel,
        };
        let all_nonzero = max_worlds > 0 && max_storage > 0 && max_fuel > 0;
        prop_assert_eq!(quotas.validate().is_ok(), all_nonzero);

        let refusal = FuelRateRefusal {
            limit_per_second: limit,
            charged_in_window: charged,
            requested_fuel: requested,
        };
        let rem = refusal.remaining_in_window();
        prop_assert_eq!(rem, limit.saturating_sub(charged));
        prop_assert_eq!(refusal.deficit(), requested.saturating_sub(rem));
        prop_assert_eq!(refusal.exceeds_limit_alone(), requested > limit);
    }

    #[test]
    fn prop_fuel_rate_budget_window_rollover_clock_stepback_and_atomicity(
        limit in 10u64..100_000u64,
        first_ratio in 1u64..=100u64,
        extra_over in 1u64..5_000u64,
        mid_ms in 0u64..999u64,
        roll_extra_ms in 0u64..2_000u64,
    ) {
        let first_charge = ((limit * first_ratio) / 100).max(1);
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();

        prop_assert_eq!(budget.remaining_at(t0), limit);
        prop_assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);
        prop_assert!(budget.would_admit(t0, first_charge));

        prop_assert_eq!(budget.try_charge(t0, first_charge), Ok(()));
        prop_assert_eq!(budget.charged_in_window(), first_charge);
        prop_assert_eq!(budget.total_charged(), first_charge);
        prop_assert_eq!(budget.remaining_in_window(), limit - first_charge);

        // Request exceeding remaining within the same window is refused atomically.
        let t_mid = t0 + Duration::from_millis(mid_ms);
        let too_big = (limit - first_charge).saturating_add(extra_over);
        prop_assert!(!budget.would_admit(t_mid, too_big));
        let refused = budget.try_charge(t_mid, too_big);
        prop_assert!(refused.is_err());
        prop_assert_eq!(budget.charged_in_window(), first_charge);
        prop_assert_eq!(budget.total_charged(), first_charge);
        prop_assert_eq!(budget.refusal_count(), 1);

        // Backwards clock step stays in the active window (no free rollover).
        if let Some(t_back) = t0.checked_sub(Duration::from_millis(250)) {
            prop_assert_eq!(budget.remaining_at(t_back), limit - first_charge);
            prop_assert_eq!(budget.time_until_rollover(t_back), FUEL_RATE_WINDOW);
        }

        // Advancing by >= FUEL_RATE_WINDOW rolls over cleanly.
        let t_next = t0 + FUEL_RATE_WINDOW + Duration::from_millis(roll_extra_ms);
        prop_assert_eq!(budget.remaining_at(t_next), limit);
        prop_assert_eq!(budget.time_until_rollover(t_next), Duration::ZERO);
        prop_assert!(budget.would_admit(t_next, limit));

        // Charge exceeding limit on its own is refused even in a fresh window.
        let alone_too_big = limit.saturating_add(1);
        let alone_res = budget.try_charge(t_next, alone_too_big);
        prop_assert!(alone_res.is_err());
        if let Err(err) = alone_res {
            prop_assert!(err.exceeds_limit_alone());
        }
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.refusal_count(), 2);
    }

    #[test]
    fn prop_xmod_cap_profile_population_budget_and_account_quota_bridge(
        cap_idx in 0usize..1000usize,
        pop_cap in 1u32..=5u32,
        event_limit in 1u32..=6u32,
        fuel_per_event in 10u64..200u64,
        fuel_allowance_events in 1u64..=8u64,
        now_secs in 10_000u64..500_000u64,
    ) {
        // 1. Validate a typed capability profile against PROVIDER_REGISTRY.
        let names = usable_catalog_names();
        let cap_name = names[cap_idx % names.len()];
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(cap_name),
            optional: Vec::new(),
        };
        let profile = TypedCapProfile::from_doc(&doc);
        prop_assert!(profile.is_ok());

        // 2. Validate PopulationPolicy against RoleRegistry and admit standing visitors.
        let registry = starter_registry();
        let policy = visitor_policy(Some(pop_cap), Some((event_limit, 60)));
        prop_assert_eq!(policy.validate(&registry), Ok(()));

        let mut population = StandingPopulation::new();
        for i in 0..pop_cap {
            let key = format!("visitor-key-{i}");
            prop_assert_eq!(population.admit(&policy, "visitor", &key), Ok(()));
        }
        prop_assert_eq!(
            population.count("visitor"),
            usize::try_from(pop_cap).unwrap_or(usize::MAX)
        );

        // 3. Enforce both EventMeter and AccountQuotas::fuel_budget() on visitor events.
        let fuel_limit = fuel_per_event * fuel_allowance_events;
        let quotas = AccountQuotas {
            max_worlds: 4,
            max_storage_bytes: 1_048_576,
            max_fuel_per_second: fuel_limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let mut meter = EventMeter::new();
        let mut fuel_budget = quotas.fuel_budget();
        let t0 = Instant::now();

        let attempts = usize::try_from(event_limit).unwrap_or(0) + 3;
        let mut admitted = 0u64;
        for _ in 0..attempts {
            let can_fuel = fuel_budget.would_admit(t0, fuel_per_event);
            let rem_events = meter.remaining(&policy, "visitor", now_secs).unwrap_or(0);
            if can_fuel && rem_events > 0 {
                let charge = meter.charge(&policy, "visitor", now_secs);
                prop_assert!(charge.is_allowed());
                prop_assert_eq!(fuel_budget.try_charge(t0, fuel_per_event), Ok(()));
                admitted += 1;
            } else if rem_events == 0 {
                let charge = meter.charge(&policy, "visitor", now_secs);
                prop_assert!(charge.is_exhausted());
            } else {
                prop_assert!(fuel_budget.try_charge(t0, fuel_per_event).is_err());
            }
        }

        let expected_admitted = u64::from(event_limit).min(fuel_allowance_events);
        prop_assert_eq!(admitted, expected_admitted);
        prop_assert_eq!(fuel_budget.charged_in_window(), admitted * fuel_per_event);
        prop_assert!(fuel_budget.charged_in_window() <= quotas.max_fuel_per_second);
    }
}
