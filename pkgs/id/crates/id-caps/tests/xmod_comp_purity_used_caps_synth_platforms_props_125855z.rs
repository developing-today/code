//! Cross-module property-based tests spanning `composition_purity`,
//! `used_caps`, and `session_synth::platforms` in `id-caps`.
//!
//! Producer batch: `id-caps-comp-purity-used-caps-synth-platforms-props-125855z-v1`
//! (Refs #20785, Refs #4403).

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, EmbedBreach,
    ISOLATION_BOUNDARY_VIOLATION, build_ledgers, check_cross_boundary_call, evaluate,
    evaluate_dual_vector, profile_purity_level,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::used_caps::{UsedCaps, UsedCapsError};
use id_caps::world_caps::{
    CATALOG, CapError, PROVIDER_REGISTRY, PurityLevel, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
};
use proptest::prelude::*;

fn arb_catalog_cap() -> impl Strategy<Value = String> {
    (0..CATALOG.len()).prop_map(|idx| CATALOG[idx].to_owned())
}

fn arb_catalog_set(max_len: usize) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_catalog_cap(), 0..=max_len)
}

fn arb_entry_points() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[A-Z][a-z]{1,6}\\.[a-z][a-z0-9_]{1,8}", 1..=4)
}

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

fn arb_non_breach_parent_set(max_len: usize) -> impl Strategy<Value = BTreeSet<String>> {
    arb_catalog_set(max_len).prop_map(|set| {
        set.into_iter()
            .filter(|name| {
                !matches!(
                    name.as_str(),
                    "clipboard.read"
                        | "clipboard.write"
                        | "layout.inspect.page"
                        | "layout.inspect.pages"
                        | "layout.inspect.background"
                        | "ipc.call"
                        | "ipc.subscribe"
                        | "layout.integrate"
                        | "portal.send"
                )
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. `UsedCaps::new` enforces the #25003 analyzer seal (`certified = true`
    /// is always refused) and strips any `used` overlap from `unreachable_refs`.
    #[test]
    fn prop_used_caps_new_seals_certified_and_strips_used_from_unreachable(
        used in arb_catalog_set(8),
        unreachable_refs in arb_catalog_set(8),
        entry_points in arb_entry_points(),
        partial in any::<bool>(),
    ) {
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            unreachable_refs.clone(),
        );
        prop_assert!(matches!(sealed, Err(UsedCapsError::InvalidRecord(_))));

        let Ok(record) = UsedCaps::new(
            used.clone(),
            false,
            entry_points.clone(),
            partial,
            unreachable_refs.clone(),
        ) else {
            return Err(TestCaseError::fail("expected valid uncertified UsedCaps"));
        };

        prop_assert_eq!(record.used(), &used);
        prop_assert!(!record.certified());
        prop_assert_eq!(record.partial(), partial);
        prop_assert_eq!(record.entry_points(), &entry_points);
        prop_assert!(record.unreachable_refs().is_disjoint(record.used()));
        let expected_unreachable: BTreeSet<String> =
            unreachable_refs.difference(&used).cloned().collect();
        prop_assert_eq!(record.unreachable_refs(), &expected_unreachable);
    }

    /// 2. `UsedCaps` JSON record serialization is deterministic, round-trips
    /// through `parse_record`, and bridges identically into `CapabilityProfile::from_used_caps`.
    #[test]
    fn prop_used_caps_record_roundtrip_and_partition_matches_profile(
        used in arb_catalog_set(8),
        unreachable_refs in arb_catalog_set(6),
        entry_points in arb_entry_points(),
        partial in any::<bool>(),
        subject in "worlds/[a-z][a-z0-9_-]{1,12}",
    ) {
        let Ok(record) = UsedCaps::new(used, false, entry_points, partial, unreachable_refs) else {
            return Err(TestCaseError::fail("expected valid uncertified UsedCaps"));
        };

        let serialized_a = record.to_record_string(&subject);
        let serialized_b = record.to_record_string(&subject);
        prop_assert_eq!(&serialized_a, &serialized_b);

        let Ok((parsed_subject, parsed_record)) = UsedCaps::parse_record(&serialized_a) else {
            return Err(TestCaseError::fail("to_record_string output must parse cleanly"));
        };
        prop_assert_eq!(&parsed_subject, &subject);
        prop_assert_eq!(&parsed_record, &record);

        let partition = parsed_record.partition_by_purity_with(&PROVIDER_REGISTRY);
        let profile = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &parsed_record);
        prop_assert_eq!(&profile.pure, &partition.used_pure);
        prop_assert_eq!(&profile.impure, &partition.used_impure);
        prop_assert_eq!(profile.certified, partition.certified);
        prop_assert_eq!(profile.is_pure(), partition.certified_pure);
        prop_assert!(profile.pure.is_disjoint(&profile.impure));
        prop_assert_eq!(profile.total_count(), profile.all().len());
    }

    /// 3. Pairing `UsedCaps` against a built-in surface's `PlatformDeclaration`
    /// separates `under_declared` from `over_declared` and suppresses `over_declared`
    /// whenever the scan is uncertified.
    #[test]
    fn prop_used_caps_pair_with_declared_against_builtin_surface(
        surface in arb_surface(),
        epoch in 1u64..10_000,
        issued_at in 1u64..1_000_000,
        mut used in arb_catalog_set(8),
        include_unknown in any::<bool>(),
        entry_points in arb_entry_points(),
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        let declared: BTreeSet<String> = decl.offered_capabilities.iter().cloned().collect();

        // Certified whole-world record restored via persisted-record boundary (no <unknown>).
        let Ok(certified_json) = serde_json::to_string(&serde_json::json!({
            "v": WANTS_VERSION,
            "subject": format!("worlds/{}", surface.canonical_name()),
            "used": used.iter().collect::<Vec<_>>(),
            "certified": true,
            "entry_points": entry_points.iter().collect::<Vec<_>>(),
            "scope": "whole-world",
        })) else {
            return Err(TestCaseError::fail("certified JSON serialization failed"));
        };
        let Ok((_, cert_record)) = UsedCaps::parse_record(&certified_json) else {
            return Err(TestCaseError::fail("certified whole-world record should parse"));
        };
        let cert_pairing = cert_record.pair_with_declared(&declared);
        let expected_over: BTreeSet<String> = declared.difference(&used).cloned().collect();
        let expected_under: BTreeSet<String> = used.difference(&declared).cloned().collect();
        prop_assert!(!cert_pairing.unknown_use);
        prop_assert_eq!(&cert_pairing.under_declared, &expected_under);
        prop_assert_eq!(cert_pairing.over_declared, Some(expected_over));
        prop_assert!(cert_pairing.under_declared.is_disjoint(&declared));

        // Uncertified record (optionally carrying <unknown>) must suppress over_declared.
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let Ok(uncert_record) = UsedCaps::new(used, false, entry_points, false, BTreeSet::new())
        else {
            return Err(TestCaseError::fail("uncertified record should construct"));
        };
        let uncert_pairing = uncert_record.pair_with_declared(&declared);
        prop_assert_eq!(uncert_pairing.unknown_use, include_unknown);
        prop_assert!(uncert_pairing.over_declared.is_none());
        prop_assert_eq!(&uncert_pairing.under_declared, &expected_under);
    }

    /// 4. `evaluate` preserves strict isolation under `Embed` and forms a
    /// commutative upsert union under `Integrate`.
    #[test]
    fn prop_composition_embed_preserves_isolation_and_integrate_is_commutative(
        mut parent_caps in arb_catalog_set(6),
        mut child_caps in arb_catalog_set(6),
        parent_unknown in any::<bool>(),
        child_wildcard in any::<bool>(),
    ) {
        if parent_unknown {
            parent_caps.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        if child_wildcard {
            child_caps.insert("*".to_owned());
        }

        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);

        let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embed.is_isolated());
        prop_assert!(!embed.is_unified());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(&embed.parent_effective, &parent);
        prop_assert_eq!(&embed.child_effective, &child);
        prop_assert!(embed.unified.is_none());
        prop_assert!(embed.unified_disclosure.is_none());

        let int_ab = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        let int_ba = evaluate(CompositionMode::Integrate, &child, &parent, &PROVIDER_REGISTRY);
        prop_assert!(!int_ab.is_isolated());
        prop_assert!(int_ab.is_unified());
        prop_assert!(int_ab.allow_direct_ipc);
        prop_assert_eq!(&int_ab.parent_effective, &int_ab.child_effective);
        prop_assert_eq!(int_ab.unified.as_ref(), Some(&parent.upsert(&child)));
        prop_assert_eq!(&int_ab.unified, &int_ba.unified);
        prop_assert_eq!(&int_ab.unified_disclosure, &int_ba.unified_disclosure);
    }

    /// 5. `check_cross_boundary_call` fails closed with `ISOLATION_BOUNDARY_VIOLATION`
    /// under `Embed` and succeeds under `Integrate` for all app/capability tuples.
    #[test]
    fn prop_cross_boundary_call_fails_closed_under_embed_and_allows_integrate(
        source_app in "[a-z][a-z0-9_-]{1,12}",
        target_app in "[a-z][a-z0-9_-]{1,12}",
        capability in arb_catalog_cap(),
    ) {
        let embed_res = check_cross_boundary_call(
            CompositionMode::Embed,
            &source_app,
            &target_app,
            &capability,
        );
        let Err(refusal) = embed_res else {
            return Err(TestCaseError::fail("Embed cross-boundary call must be refused"));
        };
        prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
        prop_assert_eq!(&refusal.source_app, &source_app);
        prop_assert_eq!(&refusal.target_app, &target_app);
        prop_assert_eq!(&refusal.capability, &capability);
        prop_assert_eq!(refusal.to_cap_error(), CapError::isolation_boundary_violation());

        let integrate_res = check_cross_boundary_call(
            CompositionMode::Integrate,
            &source_app,
            &target_app,
            &capability,
        );
        prop_assert!(integrate_res.is_ok());
    }

    /// 6. `evaluate_dual_vector` satisfies `self_level <= envelope_level` across
    /// both modes and escalates `Embed` to full integration on any non-empty B1 channel.
    #[test]
    fn prop_dual_vector_lattice_order_and_b1_channel_escalation(
        parent_caps in arb_catalog_set(6),
        child_caps in arb_catalog_set(6),
        channel in "[a-z][a-z0-9_.-]{1,12}",
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let expected_join = profile_purity_level(&parent, &PROVIDER_REGISTRY)
            .join(profile_purity_level(&child, &PROVIDER_REGISTRY));

        let empty_channels = BTreeSet::new();
        let vec_int = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(vec_int.self_level, expected_join);
        prop_assert_eq!(vec_int.envelope_level, expected_join);
        prop_assert!(vec_int.breaches.is_empty());
        prop_assert!(!vec_int.escalated_to_integrate);

        let vec_embed = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_embed.self_level <= vec_embed.envelope_level);
        prop_assert_eq!(vec_embed.envelope_level, expected_join);

        let mut channels = BTreeSet::new();
        channels.insert(channel.clone());
        let vec_b1 = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_b1.escalated_to_integrate);
        prop_assert_eq!(vec_b1.self_level, expected_join);
        prop_assert_eq!(vec_b1.envelope_level, expected_join);
        prop_assert!(
            vec_b1
                .breaches
                .contains(&EmbedBreach::SharedWritableChannel { channel }),
            "expected SharedWritableChannel breach"
        );
    }

    /// 7. Under `Embed`, B2 layout introspection lifts `self_level` to at least
    /// `L4GraphContained` without full escalation, whereas B3 proxy capabilities
    /// escalate `Embed` into full integration.
    #[test]
    fn prop_dual_vector_b2_introspection_and_b3_proxy_breaches(
        base_parent in arb_non_breach_parent_set(5),
        child_caps in arb_non_breach_parent_set(5),
        b2_idx in 0usize..3,
        b3_idx in 0usize..4,
    ) {
        const B2_CAPS: [&str; 3] = [
            "layout.inspect.page",
            "layout.inspect.pages",
            "layout.inspect.background",
        ];
        const B3_CAPS: [&str; 4] = [
            "ipc.call",
            "ipc.subscribe",
            "layout.integrate",
            "portal.send",
        ];

        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let empty_channels = BTreeSet::new();

        let mut b2_parent_set = base_parent.clone();
        b2_parent_set.insert(B2_CAPS[b2_idx].to_owned());
        let b2_parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b2_parent_set);
        let vec_b2 = evaluate_dual_vector(
            CompositionMode::Embed,
            &b2_parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(!vec_b2.escalated_to_integrate);
        prop_assert!(vec_b2.self_level >= PurityLevel::L4GraphContained);
        prop_assert!(vec_b2.self_level <= vec_b2.envelope_level);
        prop_assert!(
            vec_b2.breaches.iter().any(|breach| matches!(
                breach,
                EmbedBreach::LayoutIntrospectionEscalation { capabilities }
                    if capabilities.contains(B2_CAPS[b2_idx])
            )),
            "expected LayoutIntrospectionEscalation breach"
        );

        let mut b3_parent_set = base_parent;
        b3_parent_set.insert(B3_CAPS[b3_idx].to_owned());
        let b3_parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b3_parent_set);
        let vec_b3 = evaluate_dual_vector(
            CompositionMode::Embed,
            &b3_parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_b3.escalated_to_integrate);
        prop_assert_eq!(vec_b3.self_level, vec_b3.envelope_level);
        prop_assert!(
            vec_b3.breaches.iter().any(|breach| matches!(
                breach,
                EmbedBreach::CrossSlotPayloadProxy { capabilities }
                    if capabilities.contains(B3_CAPS[b3_idx])
            )),
            "expected CrossSlotPayloadProxy breach"
        );
    }

    /// 8. `build_ledgers` never enables `grant_on_use`, keeps `Embed` ledgers
    /// strictly isolated under `ceiling`, and computes `(parent ∪ child) ∩ ceiling`
    /// for `Integrate`.
    #[test]
    fn prop_build_ledgers_enforces_isolation_vs_union_under_ceiling(
        parent_grants in arb_catalog_set(6),
        child_grants in arb_catalog_set(6),
        ceiling in arb_catalog_set(8),
    ) {
        let isolated = build_ledgers(
            CompositionMode::Embed,
            &parent_grants,
            &child_grants,
            &ceiling,
        );
        let CompositionLedgers::Isolated { parent, child } = isolated else {
            return Err(TestCaseError::fail("Embed must produce Isolated ledgers"));
        };
        prop_assert!(!parent.grant_on_use());
        prop_assert!(!child.grant_on_use());
        let expected_parent_eff: BTreeSet<String> =
            parent_grants.intersection(&ceiling).cloned().collect();
        let expected_child_eff: BTreeSet<String> =
            child_grants.intersection(&ceiling).cloned().collect();
        prop_assert_eq!(parent.effective(), expected_parent_eff);
        prop_assert_eq!(child.effective(), expected_child_eff);

        let unified = build_ledgers(
            CompositionMode::Integrate,
            &parent_grants,
            &child_grants,
            &ceiling,
        );
        let CompositionLedgers::Unified(ledger) = unified else {
            return Err(TestCaseError::fail("Integrate must produce Unified ledger"));
        };
        prop_assert!(!ledger.grant_on_use());
        let union_grants: BTreeSet<String> = parent_grants.union(&child_grants).cloned().collect();
        let expected_unified_eff: BTreeSet<String> =
            union_grants.intersection(&ceiling).cloned().collect();
        prop_assert_eq!(ledger.effective(), expected_unified_eff);
    }

    /// 9. `BuiltinSurface::parse`, `platform_aliases_match`, and
    /// `default_surface_identity` preserve bijective alias resolution without
    /// conflating distinct transport aliases (`roc-ssh` vs `roc-telnet`).
    #[test]
    fn prop_builtin_surface_parse_aliases_and_deterministic_identity(
        surface in arb_surface(),
        unknown in "custom-[a-z0-9]{2,10}",
    ) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(&unknown), None);

        prop_assert!(platform_aliases_match(canon, canon));
        prop_assert!(platform_aliases_match(alias, alias));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-telnet", "roc-ssh"));
        prop_assert!(!platform_aliases_match(canon, &unknown));

        let id_a = default_surface_identity(surface);
        let id_b = default_surface_identity(surface);
        prop_assert_eq!(id_a, id_b);

        for other in BuiltinSurface::ALL {
            if other != surface {
                prop_assert_ne!(id_a, default_surface_identity(other));
            }
        }
    }

    /// 10. All 6 built-in surface declarations pass the core conformance kit
    /// (`failed == 0`, `passed > 0`) for any `(epoch, issued_at)` and compose
    /// cleanly as certified `CapabilityProfile`s with `self_level <= envelope_level`.
    #[test]
    fn prop_builtin_surface_declarations_conform_and_compose_cleanly(
        surface in arb_surface(),
        epoch in 1u64..100_000,
        issued_at in 1u64..10_000_000,
    ) {
        let identity = default_surface_identity(surface);
        let reports = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
            prop_assert!(report.passed > 0);
        }

        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());
        let empty_pure = CapabilityProfile::empty_pure();
        let empty_channels = BTreeSet::new();

        for decl in &decls {
            let offered: BTreeSet<String> = decl.offered_capabilities.iter().cloned().collect();
            let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &offered);
            prop_assert!(profile.certified);
            prop_assert!(profile.pure.is_disjoint(&profile.impure));
            prop_assert_eq!(profile.total_count(), profile.all().len());

            let vec_embed = evaluate_dual_vector(
                CompositionMode::Embed,
                &empty_pure,
                &profile,
                &empty_channels,
                &PROVIDER_REGISTRY,
            );
            prop_assert_eq!(vec_embed.self_level, PurityLevel::L1Pure);
            prop_assert!(vec_embed.self_level <= vec_embed.envelope_level);
            prop_assert!(!vec_embed.escalated_to_integrate);
        }
    }
}
