//! Cross-module property-based invariants for `transport_suitability`,
//! `governance`, and `platform_context` (`id-caps`).
//!
//! Covers:
//! 1. `DeliveryCarrier` capability lattice ordering, `BEST_FIRST`, and wire spelling.
//! 2. `TransportSuitability::validate` range, list-disjointness, and warning-text boundaries.
//! 3. `transport_preflight` blocking/ordering invariants and `upgrade_hints` safety.
//! 4. `GovernanceScopes::from_bits` / `bits` bijection and unknown-bit rejection.
//! 5. `GovernanceScopes` boolean algebra laws and non-implication of `SUCCEED`.
//! 6. `GovernanceScopes::attenuate` subset-only delegation, `from_names`, and `from_role`.
//! 7. `CeilingTable` & `check_library` exact subset-difference soundness.
//! 8. `PlatformContext::grant` fail-closed ceiling enforcement.
//! 9. `PlatformContext::require` & `narrow` no-widening monotonicity and transitivity.
//! 10. Cross-module transport-tier + governance-attenuation + platform-context integration.

use std::collections::BTreeSet;

use id_caps::declaration::ContractVersion;
use id_caps::governance::GovernanceScopes;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;

fn arb_latency() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn arb_valid_gov_bits() -> impl Strategy<Value = u16> {
    0_u16..=GovernanceScopes::all_recognized().bits()
}

fn arb_gov_scopes() -> impl Strategy<Value = GovernanceScopes> {
    arb_valid_gov_bits().prop_filter_map("valid governance bits", GovernanceScopes::from_bits)
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("kv.read".to_owned()),
        Just("kv.write".to_owned()),
        Just("blob.read".to_owned()),
        Just("blob.write".to_owned()),
        Just("http.fetch".to_owned()),
        Just("time.now".to_owned()),
        Just("rng.bytes".to_owned()),
        Just("log.emit".to_owned()),
    ]
}

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_cap_name(), 0..=6)
}

fn arb_target() -> impl Strategy<Value = PlatformTarget> {
    (
        prop_oneof![
            Just("web".to_owned()),
            Just("linux".to_owned()),
            Just("android".to_owned()),
        ],
        0_u32..=3,
        0_u32..=5,
    )
        .prop_map(|(platform, major, minor)| {
            PlatformTarget::new(platform, ContractVersion { major, minor })
        })
}

proptest! {
    /// Property 1: `DeliveryCarrier` ordering is strictly monotonic in capability
    /// (`Poll < Sse < WebSocket < Quic`), `BEST_FIRST` is strictly descending,
    /// `pushes()` and `bidirectional()` are monotonic, and `Display` matches `as_str()`.
    #[test]
    fn prop_delivery_carrier_ordering_and_capabilities(
        a in arb_carrier(),
        b in arb_carrier(),
    ) {
        prop_assert_eq!(format!("{a}"), a.as_str());
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }
        if a <= b {
            if a.pushes() {
                prop_assert!(b.pushes());
            }
            if a.bidirectional() {
                prop_assert!(b.bidirectional());
            }
        }
        if a.bidirectional() {
            prop_assert!(a.pushes());
        }
    }

    /// Property 2: `TransportSuitability::validate` enforces exact range bounds for
    /// `target_tick_hz` (1..=1000, disallowed on `Async`), `max_comfortable_rtt_ms`
    /// (1..=60000), `min_carrier_tier` (0..=3), carrier list distinctness/disjointness,
    /// and single-line plain-text `degraded_warning` (1..=280 chars).
    #[test]
    fn prop_transport_suitability_validate_boundaries(
        latency_class in arb_latency(),
        target_tick_hz in prop::option::of(0_u32..=1500),
        max_comfortable_rtt_ms in prop::option::of(0_u32..=70_000),
        min_carrier_tier in prop::option::of(0_u8..=6),
        supports_asymmetric in any::<bool>(),
        preferred_carriers in prop::collection::vec(arb_carrier(), 0..=3),
        degraded_carriers in prop::collection::vec(arb_carrier(), 0..=3),
        warning_kind in 0_u8..=4,
    ) {
        let degraded_warning = match warning_kind {
            0 => None,
            1 => Some("Valid single-line degraded warning.".to_owned()),
            2 => Some("   ".to_owned()),
            3 => Some("line1\nline2".to_owned()),
            _ => Some("x".repeat(MAX_WARNING_CHARS + 1)),
        };

        let decl = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms,
            min_carrier_tier,
            supports_asymmetric,
            preferred_carriers: preferred_carriers.clone(),
            degraded_carriers: degraded_carriers.clone(),
            degraded_warning: degraded_warning.clone(),
        };

        let tick_ok = target_tick_hz.is_none_or(|hz| {
            (1..=MAX_TICK_HZ).contains(&hz) && latency_class != LatencyClass::Async
        });
        let rtt_ok = max_comfortable_rtt_ms
            .is_none_or(|rtt| (1..=MAX_COMFORTABLE_RTT_MS).contains(&rtt));
        let tier_ok = min_carrier_tier.is_none_or(|t| t <= MAX_CARRIER_TIER);
        let pref_set: BTreeSet<_> = preferred_carriers.iter().copied().collect();
        let deg_set: BTreeSet<_> = degraded_carriers.iter().copied().collect();
        let pref_unique = pref_set.len() == preferred_carriers.len();
        let deg_unique = deg_set.len() == degraded_carriers.len();
        let disjoint = pref_set.is_disjoint(&deg_set);
        let warn_ok = degraded_warning.as_ref().is_none_or(|w| {
            !w.trim().is_empty()
                && w.chars().count() <= MAX_WARNING_CHARS
                && !w.chars().any(char::is_control)
        });

        let expected_ok = tick_ok
            && rtt_ok
            && tier_ok
            && pref_unique
            && deg_unique
            && disjoint
            && warn_ok;
        prop_assert_eq!(decl.validate().is_ok(), expected_ok);
    }

    /// Property 3: `transport_preflight` emits warnings in strict `TransportWarningKind`
    /// order, sets `blocks()` iff `BelowMinTier` fired, and guarantees every `upgrade_hints`
    /// entry is strictly more capable than `client.carrier`, pushes, is non-degraded, and
    /// respects `supports_asymmetric`.
    #[test]
    fn prop_transport_preflight_ordering_blocking_and_upgrade_hints(
        latency_class in arb_latency(),
        target_tick_hz in prop::option::of(1_u32..=120),
        max_comfortable_rtt_ms in prop::option::of(10_u32..=1_000),
        min_carrier_tier in prop::option::of(0_u8..=MAX_CARRIER_TIER),
        supports_asymmetric in any::<bool>(),
        degraded_carrier in prop::option::of(arb_carrier()),
        client_carrier in arb_carrier(),
        poll_interval_ms in prop::option::of(1_u32..=5_000),
        rtt_ms in prop::option::of(1_u32..=2_000),
        carrier_tier in prop::option::of(0_u8..=MAX_CARRIER_TIER),
    ) {
        let effective_tick = if latency_class == LatencyClass::Async {
            None
        } else {
            target_tick_hz
        };
        let degraded_carriers = degraded_carrier.into_iter().collect::<Vec<_>>();
        let declared = TransportSuitability {
            latency_class,
            target_tick_hz: effective_tick,
            max_comfortable_rtt_ms,
            min_carrier_tier,
            supports_asymmetric,
            preferred_carriers: Vec::new(),
            degraded_carriers: degraded_carriers.clone(),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier,
        };

        let result = transport_preflight(&declared, &client);

        // Warnings are emitted in strict TransportWarningKind ascending order.
        for pair in result.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        // Only BelowMinTier is blocking.
        let expected_blocks = matches!(
            (carrier_tier, min_carrier_tier),
            (Some(t), Some(min)) if t < min
        );
        prop_assert_eq!(result.blocks(), expected_blocks);
        for warning in &result.warnings {
            prop_assert_eq!(warning.blocking, warning.kind == TransportWarningKind::BelowMinTier);
        }

        // Every upgrade hint is strictly better, pushes, non-degraded, and bidirectional if required.
        for hint in &result.upgrade_hints {
            prop_assert!(*hint > client_carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || supports_asymmetric);
        }
    }

    /// Property 4: `GovernanceScopes::from_bits` / `bits` is an exact bijection on
    /// `0..=ALL_BITS` and rejects every `u16` with any unrecognized high bit set.
    #[test]
    fn prop_governance_from_bits_roundtrip_and_unknown_bit_rejection(raw in any::<u16>()) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        if raw & !all_bits == 0 {
            let parsed = GovernanceScopes::from_bits(raw);
            prop_assert!(parsed.is_some());
            if let Some(scopes) = parsed {
                prop_assert_eq!(scopes.bits(), raw);
            }
        } else {
            prop_assert_eq!(GovernanceScopes::from_bits(raw), None);
        }
    }

    /// Property 5: `GovernanceScopes` satisfies Boolean algebra laws (`union`, `intersect`,
    /// `contains`, `EMPTY`, `all_recognized`) and `implied()` is strictly the identity
    /// (no other action ever implies `SUCCEED`).
    #[test]
    fn prop_governance_boolean_algebra_and_no_implied_succeed(
        a in arb_gov_scopes(),
        b in arb_gov_scopes(),
        c in arb_gov_scopes(),
    ) {
        let empty = GovernanceScopes::EMPTY;
        let all = GovernanceScopes::all_recognized();

        prop_assert_eq!(a.union(empty), a);
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.union(all), all);

        prop_assert_eq!(a.intersect(all), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.intersect(empty), empty);

        // Distributivity.
        prop_assert_eq!(a.intersect(b.union(c)), a.intersect(b).union(a.intersect(c)));

        // Contains partial order & implied() identity.
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.implied().is_successor(), a.contains(GovernanceScopes::SUCCEED));

        // Without SUCCEED, unioning every non-SUCCEED bit still never grants SUCCEED.
        let without_succeed = GovernanceScopes::from_bits(all.bits() & !GovernanceScopes::SUCCEED.bits());
        prop_assert!(without_succeed.is_some());
        if let Some(non_succ) = without_succeed {
            prop_assert!(!non_succ.implied().is_successor());
        }
    }

    /// Property 6: `GovernanceScopes::attenuate` succeeds iff holder carries `DELEGATE`
    /// and `requested` is a subset of `holder`; it can never manufacture `SUCCEED` or any
    /// unheld action. Also checks `from_names` and `from_role` invariants.
    #[test]
    fn prop_governance_attenuate_subset_and_names_invariants(
        holder in arb_gov_scopes(),
        requested in arb_gov_scopes(),
        unknown_name in "[a-z]{12,20}",
    ) {
        let expected = if holder.contains(GovernanceScopes::DELEGATE) && holder.contains(requested) {
            Some(requested)
        } else {
            None
        };
        prop_assert_eq!(holder.attenuate(requested), expected);

        if !holder.is_successor() {
            let with_succeed = requested.union(GovernanceScopes::SUCCEED);
            prop_assert_eq!(holder.attenuate(with_succeed), None);
        }

        // `from_names` rejects unknown names and reconstructs `MODERATION` from its 5 actions.
        prop_assert_eq!(GovernanceScopes::from_names([unknown_name.as_str()]), None);
        prop_assert_eq!(
            GovernanceScopes::from_names([
                "flag",
                "hide",
                "close_report",
                "decide_appeal",
                "revoke",
            ]),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert!(!GovernanceScopes::MODERATION.is_successor());
        prop_assert!(GovernanceScopes::MODERATION.is_moderator());
    }

    /// Property 7: `CeilingTable` + `check_library` reports `UnknownTarget` for missing
    /// targets and exact `requires \ ceiling` `AboveCeiling` violations for known targets.
    #[test]
    fn prop_ceiling_table_check_library_exact_difference(
        known_target in arb_target(),
        other_target in arb_target(),
        ceiling_caps in arb_cap_set(),
        required_caps in arb_cap_set(),
    ) {
        let mut table = CeilingTable::new();
        table.set(known_target.clone(), ceiling_caps.iter().cloned());
        prop_assert_eq!(table.ceiling(&known_target), Some(&ceiling_caps));

        let manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: required_caps.clone(),
            targets: vec![known_target.clone(), other_target.clone()],
        };
        let violations = check_library(&manifest, &table);

        let mut expected = Vec::new();
        for cap in required_caps.difference(&ceiling_caps) {
            expected.push(CeilingViolation::AboveCeiling {
                target: known_target.clone(),
                capability: cap.clone(),
            });
        }
        if other_target == known_target {
            for cap in required_caps.difference(&ceiling_caps) {
                expected.push(CeilingViolation::AboveCeiling {
                    target: other_target.clone(),
                    capability: cap.clone(),
                });
            }
        } else {
            expected.push(CeilingViolation::UnknownTarget(other_target));
        }

        prop_assert_eq!(violations, expected);
    }

    /// Property 8: `PlatformContext::grant` fails closed with `ContextError::Ceiling`
    /// whenever the target is unknown or any requested capability lies outside the ceiling,
    /// and succeeds iff `requested ⊆ ceiling`.
    #[test]
    fn prop_platform_context_grant_fail_closed(
        target in arb_target(),
        ceiling_caps in arb_cap_set(),
        requested_caps in arb_cap_set(),
        register_target in any::<bool>(),
    ) {
        let mut table = CeilingTable::new();
        if register_target {
            table.set(target.clone(), ceiling_caps.iter().cloned());
        }

        let res = PlatformContext::grant(&table, target.clone(), requested_caps.iter().cloned());
        if !register_target {
            prop_assert_eq!(
                res,
                Err(ContextError::Ceiling(vec![CeilingViolation::UnknownTarget(target)]))
            );
        } else if requested_caps.is_subset(&ceiling_caps) {
            prop_assert!(res.is_ok());
            if let Ok(ctx) = res {
                prop_assert_eq!(ctx.target(), &target);
                prop_assert_eq!(ctx.granted(), &requested_caps);
            }
        } else {
            let expected_violations: Vec<CeilingViolation> = requested_caps
                .difference(&ceiling_caps)
                .map(|cap| CeilingViolation::AboveCeiling {
                    target: target.clone(),
                    capability: cap.clone(),
                })
                .collect();
            prop_assert_eq!(res, Err(ContextError::Ceiling(expected_violations)));
        }
    }

    /// Property 9: `PlatformContext::require` matches `granted.contains(cap)`, and
    /// `PlatformContext::narrow` never widens, preserves `target()`, and is transitive
    /// across chained narrowings.
    #[test]
    fn prop_platform_context_require_and_narrow_no_widening(
        target in arb_target(),
        ceiling_caps in arb_cap_set(),
        first_narrow in arb_cap_set(),
        second_narrow in arb_cap_set(),
        probe_cap in arb_cap_name(),
    ) {
        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling_caps.iter().cloned());
        let granted = PlatformContext::grant(&table, target.clone(), ceiling_caps.iter().cloned());
        prop_assert!(granted.is_ok());
        let Ok(ctx) = granted else {
            return Ok(());
        };

        prop_assert_eq!(ctx.require(&probe_cap).is_ok(), ceiling_caps.contains(&probe_cap));
        if !ceiling_caps.contains(&probe_cap) {
            prop_assert_eq!(
                ctx.require(&probe_cap),
                Err(ContextError::NotGranted(probe_cap))
            );
        }

        let narrowed1 = ctx.narrow(first_narrow.iter().cloned());
        if first_narrow.is_subset(&ceiling_caps) {
            prop_assert!(narrowed1.is_ok());
            if let Ok(c1) = narrowed1 {
                prop_assert_eq!(c1.target(), &target);
                prop_assert_eq!(c1.granted(), &first_narrow);

                // Transitive narrowing: c1.narrow(second) succeeds iff second ⊆ first_narrow.
                let narrowed2 = c1.narrow(second_narrow.iter().cloned());
                if second_narrow.is_subset(&first_narrow) {
                    prop_assert_eq!(narrowed2, ctx.narrow(second_narrow.iter().cloned()));
                } else {
                    prop_assert!(matches!(narrowed2, Err(ContextError::Widening(_))));
                }
            }
        } else {
            prop_assert!(matches!(narrowed1, Err(ContextError::Widening(_))));
            if let Err(ContextError::Widening(bad)) = narrowed1 {
                prop_assert!(!ceiling_caps.contains(&bad));
            }
        }
    }

    /// Property 10: Cross-module join verifying that transport tier blocking,
    /// governance delegation without `DELEGATE`/`SUCCEED`, and narrowed platform
    /// contexts compose without privilege escalation.
    #[test]
    fn prop_cross_module_transport_governance_and_context_safety(
        tier in 0_u8..=MAX_CARRIER_TIER,
        min_tier in 0_u8..=MAX_CARRIER_TIER,
        gov_holder in arb_gov_scopes(),
        gov_req in arb_gov_scopes(),
        ceiling_caps in arb_cap_set(),
        callee_caps in arb_cap_set(),
    ) {
        let decl = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: Some(20),
            max_comfortable_rtt_ms: Some(150),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: None,
        };
        prop_assert!(decl.validate().is_ok());

        let preflight = transport_preflight(
            &decl,
            &ClientTransport {
                carrier: DeliveryCarrier::WebSocket,
                poll_interval_ms: None,
                rtt_ms: Some(50),
                carrier_tier: Some(tier),
            },
        );
        prop_assert_eq!(preflight.blocks(), tier < min_tier);

        // Attenuated governance scope is always a subset of holder.
        if let Some(delegated) = gov_holder.attenuate(gov_req) {
            prop_assert!(gov_holder.contains(delegated));
            prop_assert!(gov_holder.contains(GovernanceScopes::DELEGATE));
        }

        // Granted & narrowed platform context is always a subset of ceiling.
        let target = PlatformTarget::new("linux", ContractVersion { major: 1, minor: 0 });
        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling_caps.iter().cloned());
        if let Ok(ctx) = PlatformContext::grant(&table, target, ceiling_caps.iter().cloned())
            && let Ok(sub) = ctx.narrow(callee_caps.iter().cloned())
        {
            prop_assert!(sub.granted().is_subset(&ceiling_caps));
        }
    }
}
