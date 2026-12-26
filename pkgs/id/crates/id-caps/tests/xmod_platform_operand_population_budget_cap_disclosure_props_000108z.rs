#![forbid(unsafe_code)]
//! Cross-module property-based tests for `id_caps::platform_operand`,
//! `id_caps::population_budget`, and `id_caps::cap_disclosure` (Run 89 / `000108z`).
//!
//! Covers:
//! - Platform-operand composition algebra (`evaluate_on_platform`, `Fallback::Unspecialized`
//!   monotonic degradation, `Fallback::Refuse` fail-closed collection, `Embed` isolation vs.
//!   `Integrate` unified profile merging).
//! - Standing-population caps, idempotent reconnects, cap-lowering `over_cap` reporting,
//!   fixed-window event-rate metering, near-`u64::MAX` reset saturation, expiry pruning, and
//!   `PopulationPolicy` validation + `deny_unknown_fields` serde invariants.
//! - Capability disclosure unknown/certified/uncertified states, `requested_not_observed` set
//!   difference, `ReleaseCapabilityDisclosure` target-mismatch precedence, and BLAKE3 hex
//!   digest formatting.
//!
//! Refs #20785, Refs #4403.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::population_budget::{
    Charge, EventBudget, MAX_WINDOW_SECS, PolicyError, PopulationPolicy, PopulationRefusal,
    StandingPopulation, EventMeter,
};
use id_caps::role_config::RoleRegistry;
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{MAX_NAME_BYTES, PROVIDER_REGISTRY, WANTS_VERSION};
use proptest::prelude::*;
use serde_json::json;

const KNOWN_CAPS: [&str; 8] = [
    "kv.get",
    "kv.set",
    "blob.get",
    "chat.say",
    "time.now",
    "world.info",
    "kv.delete",
    "blob.put",
];

const COMPONENT_POOL: [&str; 5] = [
    "accelerator",
    "canvas",
    "stills",
    "audio-dsp",
    "media-bridge",
];

fn arb_known_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        (0usize..KNOWN_CAPS.len()).prop_map(|idx| KNOWN_CAPS[idx].to_owned()),
        0..=KNOWN_CAPS.len(),
    )
}

fn arb_nonempty_known_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        (0usize..KNOWN_CAPS.len()).prop_map(|idx| KNOWN_CAPS[idx].to_owned()),
        1..=5,
    )
}

fn arb_component_name() -> impl Strategy<Value = String> {
    (0usize..COMPONENT_POOL.len()).prop_map(|idx| COMPONENT_POOL[idx].to_owned())
}

fn arb_profile() -> impl Strategy<Value = CapabilityProfile> {
    (arb_known_cap_set(), arb_known_cap_set(), any::<bool>()).prop_map(
        |(pure_raw, impure, certified)| {
            let pure: BTreeSet<String> = pure_raw.difference(&impure).cloned().collect();
            CapabilityProfile {
                pure,
                impure,
                certified,
            }
        },
    )
}

fn make_platform(
    name: &str,
    components: Vec<String>,
    offered_capabilities: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: name.to_owned(),
        identity: ProviderIdentity([9u8; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components,
        offered_capabilities,
        reserved_extensions: Vec::new(),
    }
}

fn make_certified_used_caps(used: &BTreeSet<String>) -> Result<UsedCaps, String> {
    let used_vec: Vec<&str> = used.iter().map(String::as_str).collect();
    let payload = json!({
        "v": WANTS_VERSION,
        "subject": "world/test-000108z",
        "used": used_vec,
        "certified": true,
        "entry_points": ["main"],
        "scope": "whole-world",
        "unreachable_refs": [],
    });
    let text = serde_json::to_string(&payload).map_err(|err| err.to_string())?;
    let (_subject, record) = UsedCaps::parse_record(&text).map_err(|err| err.to_string())?;
    Ok(record)
}

fn make_uncertified_used_caps(used: &BTreeSet<String>, partial: bool) -> Result<UsedCaps, String> {
    let mut entry_points = BTreeSet::new();
    entry_points.insert("main".to_owned());
    UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new())
        .map_err(|err| err.to_string())
}

fn make_starter_registry() -> (RoleRegistry, Vec<String>) {
    let mut registry = RoleRegistry::new("world-000108z");
    let _outcomes = registry.install_starters("owner-key", 1_700_000_000);
    let names: Vec<String> = registry
        .records()
        .into_iter()
        .map(|rec| rec.definition.name.clone())
        .collect();
    (registry, names)
}

proptest! {
    #[test]
    fn platform_operand_embed_preserves_parent_and_isolates_specializations(
        platform_name in "[a-z][a-z0-9-]{1,15}",
        parent in arb_profile(),
        child in arb_profile(),
        spec_caps in arb_nonempty_known_cap_set(),
        spec_certified in any::<bool>(),
        comp_indices in prop::collection::vec(0usize..COMPONENT_POOL.len(), 1..=3),
    ) {
        let mut unique_comps: Vec<String> = Vec::new();
        for idx in comp_indices {
            let name = COMPONENT_POOL[idx].to_owned();
            if !unique_comps.contains(&name) {
                unique_comps.push(name);
            }
        }
        let offered: Vec<String> = spec_caps.iter().cloned().collect();
        let decl = make_platform(&platform_name, unique_comps.clone(), offered);

        let specs: Vec<OptionalSpecialization> = unique_comps
            .iter()
            .map(|comp| OptionalSpecialization {
                component: comp.clone(),
                profile: CapabilityProfile {
                    pure: BTreeSet::new(),
                    impure: spec_caps.clone(),
                    certified: spec_certified,
                },
                fallback: Fallback::Unspecialized,
            })
            .collect();

        let composed = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        );
        let Ok(result) = composed else {
            prop_assert!(false, "backed specializations under Embed must succeed");
            return Ok(());
        };

        prop_assert_eq!(result.integrated, unique_comps);
        prop_assert!(result.degraded.is_empty());
        prop_assert_eq!(result.outcome.mode, CompositionMode::Embed);
        prop_assert!(!result.outcome.allow_direct_ipc);
        prop_assert!(result.outcome.unified.is_none());
        prop_assert_eq!(result.outcome.parent_effective, parent);
        for cap in &spec_caps {
            prop_assert!(result.outcome.child_effective.contains(cap));
        }
        prop_assert_eq!(
            result.outcome.child_effective.certified,
            child.certified && spec_certified
        );
    }

    #[test]
    fn platform_operand_integrate_merges_and_degrades_monotonically(
        platform_name in "[a-z][a-z0-9-]{1,15}",
        parent in arb_profile(),
        child in arb_profile(),
        backed_caps in arb_nonempty_known_cap_set(),
        missing_cap_idx in 0usize..KNOWN_CAPS.len(),
    ) {
        let missing_cap = KNOWN_CAPS[missing_cap_idx].to_owned();
        let mut offered: Vec<String> = backed_caps
            .iter()
            .filter(|cap| *cap != &missing_cap)
            .cloned()
            .collect();
        if offered.is_empty() {
            let fallback_idx = (missing_cap_idx + 1) % KNOWN_CAPS.len();
            offered.push(KNOWN_CAPS[fallback_idx].to_owned());
        }
        let offered_set: BTreeSet<String> = offered.iter().cloned().collect();

        let decl = make_platform(
            &platform_name,
            vec!["accelerator".to_owned(), "canvas".to_owned()],
            offered,
        );

        let backed_spec = OptionalSpecialization {
            component: "accelerator".to_owned(),
            profile: CapabilityProfile {
                pure: offered_set.clone(),
                impure: BTreeSet::new(),
                certified: true,
            },
            fallback: Fallback::Unspecialized,
        };
        let missing_comp_spec = OptionalSpecialization {
            component: "stills".to_owned(),
            profile: CapabilityProfile {
                pure: BTreeSet::new(),
                impure: BTreeSet::from([missing_cap.clone()]),
                certified: true,
            },
            fallback: Fallback::Unspecialized,
        };
        let missing_cap_spec = OptionalSpecialization {
            component: "canvas".to_owned(),
            profile: CapabilityProfile {
                pure: BTreeSet::new(),
                impure: BTreeSet::from([missing_cap.clone()]),
                certified: true,
            },
            fallback: Fallback::Unspecialized,
        };

        let composed = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[backed_spec, missing_comp_spec, missing_cap_spec],
            &decl,
            &PROVIDER_REGISTRY,
        );
        let Ok(result) = composed else {
            prop_assert!(false, "Unspecialized fallbacks must degrade rather than fail");
            return Ok(());
        };

        prop_assert_eq!(result.integrated, vec!["accelerator".to_owned()]);
        prop_assert_eq!(result.degraded.len(), 2);
        prop_assert_eq!(result.degraded[0].component.as_str(), "stills");
        prop_assert_eq!(&result.degraded[0].why, &Absence::MissingComponent);
        prop_assert_eq!(result.degraded[1].component.as_str(), "canvas");
        prop_assert_eq!(
            &result.degraded[1].why,
            &Absence::MissingCapabilities(vec![missing_cap.clone()])
        );

        prop_assert!(result.outcome.allow_direct_ipc);
        let Some(unified) = result.outcome.unified else {
            prop_assert!(false, "Integrate mode must produce a unified profile");
            return Ok(());
        };
        for cap in &offered_set {
            prop_assert!(unified.contains(cap));
        }
        if !parent.contains(&missing_cap) && !child.contains(&missing_cap) {
            prop_assert!(!unified.contains(&missing_cap));
        }
    }

    #[test]
    fn platform_operand_refuse_fallback_collects_every_missing_required_specialization(
        platform_name in "[a-z][a-z0-9-]{1,15}",
        parent in arb_profile(),
        child in arb_profile(),
        mode_is_embed in any::<bool>(),
        missing_cap_idx in 0usize..KNOWN_CAPS.len(),
    ) {
        let mode = if mode_is_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let missing_cap = KNOWN_CAPS[missing_cap_idx].to_owned();
        let offered_cap = KNOWN_CAPS[(missing_cap_idx + 1) % KNOWN_CAPS.len()].to_owned();

        let decl = make_platform(
            &platform_name,
            vec!["canvas".to_owned()],
            vec![offered_cap],
        );

        let req_missing_comp = OptionalSpecialization {
            component: "accelerator".to_owned(),
            profile: CapabilityProfile::empty_pure(),
            fallback: Fallback::Refuse,
        };
        let req_missing_cap = OptionalSpecialization {
            component: "canvas".to_owned(),
            profile: CapabilityProfile {
                pure: BTreeSet::new(),
                impure: BTreeSet::from([missing_cap.clone()]),
                certified: true,
            },
            fallback: Fallback::Refuse,
        };
        let optional_missing = OptionalSpecialization {
            component: "stills".to_owned(),
            profile: CapabilityProfile::empty_pure(),
            fallback: Fallback::Unspecialized,
        };

        let outcome = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &[req_missing_comp, optional_missing, req_missing_cap],
            &decl,
            &PROVIDER_REGISTRY,
        );
        match outcome {
            Err(err) => {
                prop_assert_eq!(err.platform.as_str(), platform_name.as_str());
                prop_assert_eq!(err.missing.len(), 2);
                prop_assert_eq!(err.missing[0].component.as_str(), "accelerator");
                prop_assert_eq!(&err.missing[0].why, &Absence::MissingComponent);
                prop_assert_eq!(err.missing[1].component.as_str(), "canvas");
                prop_assert_eq!(
                    &err.missing[1].why, &
                    Absence::MissingCapabilities(vec![missing_cap])
                );
                let rendered = err.to_string();
                prop_assert!(rendered.contains(&platform_name));
                prop_assert!(rendered.contains("accelerator"));
                prop_assert!(rendered.contains("canvas"));
            }
            Ok(unexpected) => {
                prop_assert!(false, "expected RequiredAbsent error, got {unexpected:?}");
            }
        }
    }

    #[test]
    fn population_policy_validate_enforces_registry_bounds_and_serde_roundtrip(
        cap in any::<u32>(),
        events in any::<u32>(),
        window_secs in 1u64..=MAX_WINDOW_SECS,
        extra_over in 1u64..=10_000u64,
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let (registry, starters) = make_starter_registry();
        prop_assume!(!starters.is_empty());
        let role = starters[0].clone();

        let mut policy = PopulationPolicy::default();
        prop_assert!(policy.is_unlimited());
        prop_assert!(policy.validate(&registry).is_ok());

        policy.population_caps.insert(role.clone(), cap);
        policy
            .event_budgets
            .insert(role.clone(), EventBudget { events, window_secs });
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap(&role), Some(cap));
        prop_assert_eq!(policy.budget(&role), Some(EventBudget { events, window_secs }));
        prop_assert!(policy.validate(&registry).is_ok());

        // Serde round-trip and deny_unknown_fields check
        let serialized = serde_json::to_string(&policy);
        let Ok(json_str) = serialized else {
            prop_assert!(false, "PopulationPolicy must serialize to JSON");
            return Ok(());
        };
        let deserialized: Result<PopulationPolicy, _> = serde_json::from_str(&json_str);
        prop_assert_eq!(deserialized.ok(), Some(policy.clone()));

        let bogus_json = r#"{"population_caps":{},"event_budgets":{},"unexpected_field":true}"#;
        prop_assert!(serde_json::from_str::<PopulationPolicy>(bogus_json).is_err());

        // Zero window -> BadWindow
        let mut zero_win = policy.clone();
        zero_win
            .event_budgets
            .insert(role.clone(), EventBudget { events, window_secs: 0 });
        prop_assert_eq!(
            zero_win.validate(&registry),
            Err(PolicyError::BadWindow(role.clone()))
        );

        // Exceeds MAX_WINDOW_SECS -> BadWindow
        let mut huge_win = policy.clone();
        huge_win.event_budgets.insert(
            role.clone(),
            EventBudget {
                events,
                window_secs: MAX_WINDOW_SECS.saturating_add(extra_over),
            },
        );
        prop_assert_eq!(
            huge_win.validate(&registry),
            Err(PolicyError::BadWindow(role.clone()))
        );

        // Unknown role -> UnknownRole
        let unknown_role = format!("unregistered_{unknown_suffix}");
        let mut unknown_pol = PopulationPolicy::default();
        unknown_pol.population_caps.insert(unknown_role.clone(), cap);
        prop_assert_eq!(
            unknown_pol.validate(&registry),
            Err(PolicyError::UnknownRole(unknown_role))
        );

        // Empty or > MAX_NAME_BYTES -> BadRoleName
        let mut empty_pol = PopulationPolicy::default();
        empty_pol.population_caps.insert(String::new(), cap);
        prop_assert_eq!(empty_pol.validate(&registry), Err(PolicyError::BadRoleName));

        let mut long_pol = PopulationPolicy::default();
        long_pol
            .population_caps
            .insert("a".repeat(MAX_NAME_BYTES + 1), cap);
        prop_assert_eq!(long_pol.validate(&registry), Err(PolicyError::BadRoleName));
    }

    #[test]
    fn standing_population_cap_idempotent_reconnect_release_and_over_cap(
        role in "[a-z][a-z0-9_-]{1,12}",
        cap in 0u32..=6u32,
        extra_keys in 1usize..=4usize,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert(role.clone(), cap);

        let mut pop = StandingPopulation::new();
        prop_assert_eq!(pop.count(&role), 0);
        prop_assert_eq!(pop.total_members(), 0);
        prop_assert_eq!(pop.role_count(), 0);
        prop_assert_eq!(
            pop.remaining_capacity(&policy, &role),
            Some(usize::try_from(cap).unwrap_or(usize::MAX))
        );

        let cap_usize = usize::try_from(cap).unwrap_or(0);
        for idx in 0..cap_usize {
            let key = format!("agent-key-{idx}");
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
            // Idempotent reconnect never double-counts or trips cap
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
            prop_assert!(pop.contains(&role, &key));
        }
        prop_assert_eq!(pop.count(&role), cap_usize);
        prop_assert_eq!(pop.remaining_capacity(&policy, &role), Some(0));

        // Any distinct new key beyond cap is refused
        for extra in 0..extra_keys {
            let overflow_key = format!("overflow-key-{extra}");
            let res = pop.admit(&policy, &role, &overflow_key);
            prop_assert_eq!(
                res,
                Err(PopulationRefusal::CapReached {
                    role: role.clone(),
                    cap,
                })
            );
            prop_assert!(!pop.contains(&role, &overflow_key));
        }

        // Lowering cap reports over_cap without evicting existing members
        if cap >= 2 {
            let mut stricter = PopulationPolicy::default();
            stricter.population_caps.insert(role.clone(), 1);
            let over = pop.over_cap(&stricter);
            prop_assert_eq!(over, vec![(role.clone(), cap_usize, 1u32)]);
            prop_assert_eq!(pop.remaining_capacity(&stricter, &role), Some(0));
            // Existing key still reconnects cleanly
            prop_assert!(pop.admit(&stricter, &role, "agent-key-0").is_ok());
        }

        // Release frees capacity and cleans up empty role bucket
        for idx in 0..cap_usize {
            let key = format!("agent-key-{idx}");
            prop_assert!(pop.release(&role, &key));
            prop_assert!(!pop.release(&role, &key));
        }
        prop_assert_eq!(pop.count(&role), 0);
        prop_assert_eq!(pop.role_count(), 0);
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn event_meter_fixed_window_alignment_exhaustion_reset_and_prune(
        role in "[a-z][a-z0-9_-]{1,12}",
        limit in 0u32..=8u32,
        window_secs in 1u64..=3_600u64,
        base_now in 0u64..=10_000_000u64,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            role.clone(),
            EventBudget {
                events: limit,
                window_secs,
            },
        );

        let mut meter = EventMeter::new();
        prop_assert_eq!(
            meter.charge(&policy, "unlimited-role", base_now),
            Charge::Unlimited
        );
        prop_assert!(meter.remaining(&policy, "unlimited-role", base_now).is_none());

        let aligned_start = base_now - (base_now % window_secs);
        let expected_reset = aligned_start.saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&policy, &role, base_now), Some(limit));

        for step in 0..limit {
            let ch = meter.charge(&policy, &role, base_now);
            prop_assert!(ch.is_allowed());
            prop_assert!(!ch.is_exhausted());
            prop_assert_eq!(
                ch,
                Charge::Charged {
                    remaining: limit - step - 1,
                }
            );
        }
        prop_assert_eq!(meter.remaining(&policy, &role, base_now), Some(0));

        // Next charge in same window is exhausted with exact reset timestamp
        let exhausted = meter.charge(&policy, &role, base_now);
        prop_assert!(exhausted.is_exhausted());
        prop_assert!(!exhausted.is_allowed());
        match exhausted {
            Charge::Exhausted(notice) => {
                prop_assert_eq!(notice.role.as_str(), role.as_str());
                prop_assert_eq!(notice.used, limit);
                prop_assert_eq!(notice.limit, limit);
                prop_assert_eq!(notice.resets_at_secs, expected_reset);
            }
            other => prop_assert!(false, "expected Charge::Exhausted, got {other:?}"),
        }
        prop_assert_eq!(meter.exhausted(&policy, base_now).len(), 1);

        // Next aligned window resets budget and prune_expired removes stale slot
        let next_window_now = expected_reset;
        prop_assert_eq!(meter.remaining(&policy, &role, next_window_now), Some(limit));
        prop_assert!(meter.exhausted(&policy, next_window_now).is_empty());
        let pruned = meter.prune_expired(&policy, next_window_now);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);

        // Near u64::MAX must saturate resets_at_secs without overflow panic
        let near_max = u64::MAX - 1;
        let _ = meter.charge(&policy, &role, near_max);
        let max_start = near_max - (near_max % window_secs);
        if limit == 0 {
            let notices = meter.exhausted(&policy, near_max);
            prop_assert_eq!(notices.len(), 1);
            prop_assert_eq!(notices[0].resets_at_secs, max_start.saturating_add(window_secs));
        }
    }

    #[test]
    fn cap_disclosure_unknown_and_certified_scan_invariants(
        requested in arb_known_cap_set(),
        used in arb_known_cap_set(),
        unknown_suffix in "[a-z0-9_]{1,12}",
    ) {
        // None scan -> unknown state
        let none_res = CapabilityDisclosure::from_scan(requested.clone(), None);
        let Ok(unknown_disc) = none_res else {
            prop_assert!(false, "known requested set with None scan must succeed");
            return Ok(());
        };
        prop_assert!(unknown_disc.is_unknown());
        prop_assert!(!unknown_disc.is_certified());
        prop_assert_eq!(unknown_disc.state_name(), "unknown");
        prop_assert!(unknown_disc.certified_used().is_none());
        prop_assert!(unknown_disc.requested_not_observed().is_none());
        prop_assert_eq!(unknown_disc.requested_caps(), &requested);

        // Certified scan via UsedCaps::parse_record
        let Ok(certified_scan) = make_certified_used_caps(&used) else {
            prop_assert!(false, "valid known UsedCaps JSON record must parse");
            return Ok(());
        };
        let extra: BTreeSet<String> = used.difference(&requested).cloned().collect();
        let cert_res = CapabilityDisclosure::from_scan(requested.clone(), Some(&certified_scan));
        if extra.is_empty() {
            let Ok(disc) = cert_res else {
                prop_assert!(false, "certified subset must succeed");
                return Ok(());
            };
            prop_assert!(disc.is_certified());
            prop_assert!(!disc.is_unknown());
            prop_assert_eq!(disc.state_name(), "certified");
            prop_assert_eq!(disc.certified_used(), Some(&used));
            let expected_unobserved: BTreeSet<String> =
                requested.difference(&used).cloned().collect();
            prop_assert_eq!(disc.requested_not_observed(), Some(expected_unobserved));
        } else {
            match cert_res {
                Err(DisclosureError::UndeclaredUsage(undeclared)) => {
                    prop_assert_eq!(undeclared, extra);
                    prop_assert_eq!(
                        DisclosureError::UndeclaredUsage(BTreeSet::new()).code(),
                        "undeclared_usage"
                    );
                }
                other => prop_assert!(false, "expected UndeclaredUsage, got {other:?}"),
            }
        }

        // Unknown requested capability fails closed
        let mut bad_req = requested;
        let bogus = format!("unknown.cap.{unknown_suffix}");
        bad_req.insert(bogus.clone());
        match CapabilityDisclosure::from_scan(bad_req, Some(&certified_scan)) {
            Err(DisclosureError::UnknownRequested(set)) => {
                prop_assert!(set.contains(&bogus));
                prop_assert_eq!(
                    DisclosureError::UnknownRequested(BTreeSet::new()).code(),
                    "unknown_requested"
                );
            }
            other => prop_assert!(false, "expected UnknownRequested, got {other:?}"),
        }
    }

    #[test]
    fn cap_disclosure_uncertified_partial_and_non_partial_reasons(
        requested in arb_known_cap_set(),
        used in arb_known_cap_set(),
        partial in any::<bool>(),
    ) {
        let Ok(scan) = make_uncertified_used_caps(&used, partial) else {
            prop_assert!(false, "uncertified UsedCaps with known names must construct");
            return Ok(());
        };
        let res = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan));
        let Ok(disc) = res else {
            prop_assert!(false, "uncertified scan with valid requested set must succeed");
            return Ok(());
        };
        prop_assert!(!disc.is_certified());
        prop_assert!(!disc.is_unknown());
        prop_assert_eq!(disc.state_name(), "not_certified");
        prop_assert!(disc.certified_used().is_none());
        prop_assert!(disc.requested_not_observed().is_none());

        let Ok(val) = serde_json::to_value(&disc) else {
            prop_assert!(false, "CapabilityDisclosure must serialize to JSON value");
            return Ok(());
        };
        let expected_reason = if partial {
            "partial_scope"
        } else {
            "uncertified_analysis"
        };
        prop_assert_eq!(val["discovered_used"]["state"].as_str(), Some("not_certified"));
        prop_assert_eq!(val["discovered_used"]["reason"].as_str(), Some(expected_reason));
        prop_assert_eq!(
            val["discovered_used"]["partial"]["non_authoritative"].as_bool(),
            Some(true)
        );
    }

    #[test]
    fn release_capability_disclosure_target_binding_precedence_and_hex(
        requested in arb_known_cap_set(),
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        flip_byte in 0usize..32usize,
    ) {
        let target = ReleaseAuditTarget { release, program };

        // None scan omits analyzer_blake3 and formats release/program hex digests
        let Ok(no_scan) =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), None)
        else {
            prop_assert!(false, "valid target with None scan must succeed");
            return Ok(());
        };
        prop_assert_eq!(no_scan.format_name(), "id.release-capability-audit.v1");
        let release_hex = blake3::Hash::from_bytes(release).to_hex();
        prop_assert_eq!(
            no_scan.release_blake3(),
            release_hex.as_str()
        );
        let program_hex = blake3::Hash::from_bytes(program).to_hex();
        prop_assert_eq!(
            no_scan.program_blake3(),
            program_hex.as_str()
        );
        prop_assert!(no_scan.analyzer_blake3().is_none());
        prop_assert!(no_scan.disclosure().is_unknown());

        // Matching bound scan attributes analyzer_blake3
        let Ok(cert_scan) = make_certified_used_caps(&requested) else {
            prop_assert!(false, "certified UsedCaps must parse");
            return Ok(());
        };
        let bound = BoundCapabilityScan {
            target,
            analyzer,
            used: &cert_scan,
        };
        let Ok(with_scan) =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), Some(bound))
        else {
            prop_assert!(false, "matching bound scan must succeed");
            return Ok(());
        };
        let analyzer_hex = blake3::Hash::from_bytes(analyzer).to_hex();
        prop_assert_eq!(
            with_scan.analyzer_blake3(),
            Some(analyzer_hex.as_str())
        );
        prop_assert!(with_scan.disclosure().is_certified());

        // Mismatched target is refused BEFORE capability validation even on unknown requested cap
        let mut wrong_program = program;
        wrong_program[flip_byte] ^= 0x01;
        let wrong_bound = BoundCapabilityScan {
            target: ReleaseAuditTarget {
                release,
                program: wrong_program,
            },
            analyzer,
            used: &cert_scan,
        };
        let mut bad_requested = requested;
        bad_requested.insert("totally.bogus.cap".to_owned());
        let mismatch = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            bad_requested,
            Some(wrong_bound),
        );
        prop_assert_eq!(mismatch, Err(ReleaseDisclosureError::TargetMismatch));
        prop_assert_eq!(
            ReleaseDisclosureError::TargetMismatch.code(),
            "target_mismatch"
        );
    }

    #[test]
    fn xmod_platform_disclosure_and_population_policy_end_to_end_invariants(
        comp in arb_component_name(),
        caps in arb_nonempty_known_cap_set(),
        cap_limit in 1u32..=4u32,
        event_limit in 1u32..=5u32,
        window_secs in 10u64..=600u64,
        now_secs in 1_000u64..=50_000u64,
    ) {
        // 1. Certified disclosure over `caps`
        let Ok(scan) = make_certified_used_caps(&caps) else {
            prop_assert!(false, "certified scan must parse");
            return Ok(());
        };
        let Ok(disclosure) = CapabilityDisclosure::from_scan(caps.clone(), Some(&scan)) else {
            prop_assert!(false, "certified disclosure must succeed");
            return Ok(());
        };
        prop_assert_eq!(disclosure.requested_not_observed(), Some(BTreeSet::new()));

        // 2. Platform backing the exact certified capability set integrates cleanly
        let offered: Vec<String> = caps.iter().cloned().collect();
        let decl = make_platform("fleet-node", vec![comp.clone()], offered);
        let spec = OptionalSpecialization {
            component: comp.clone(),
            profile: CapabilityProfile {
                pure: BTreeSet::new(),
                impure: caps.clone(),
                certified: disclosure.is_certified(),
            },
            fallback: Fallback::Refuse,
        };
        let composed = evaluate_on_platform(
            CompositionMode::Integrate,
            &CapabilityProfile::empty_pure(),
            &CapabilityProfile::empty_pure(),
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );
        let Ok(platform_comp) = composed else {
            prop_assert!(false, "platform backing certified caps must integrate");
            return Ok(());
        };
        prop_assert_eq!(platform_comp.integrated, vec![comp]);
        prop_assert!(platform_comp.degraded.is_empty());

        // 3. Validated PopulationPolicy gates standing admission and event metering
        let (registry, starters) = make_starter_registry();
        prop_assume!(!starters.is_empty());
        let role = starters[0].clone();

        let mut population_caps = BTreeMap::new();
        population_caps.insert(role.clone(), cap_limit);
        let mut event_budgets = BTreeMap::new();
        event_budgets.insert(
            role.clone(),
            EventBudget {
                events: event_limit,
                window_secs,
            },
        );
        let policy = PopulationPolicy {
            population_caps,
            event_budgets,
        };
        prop_assert!(policy.validate(&registry).is_ok());

        let mut pop = StandingPopulation::new();
        let mut meter = EventMeter::new();
        prop_assert!(pop.admit(&policy, &role, "agent-primary").is_ok());
        for _ in 0..event_limit {
            prop_assert!(meter.charge(&policy, &role, now_secs).is_allowed());
        }
        prop_assert!(meter.charge(&policy, &role, now_secs).is_exhausted());
        prop_assert_eq!(pop.count(&role), 1);
    }
}
