//! Additive cross-module property tests for [`id_caps::platform_operand`] and
//! [`id_caps::transport_suitability`].
//!
//! Refs #20785, #4403, #25105, #21495.

use std::collections::BTreeSet;

use id_caps::composition_purity::{self, CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_component_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("accelerator".to_owned()),
        Just("canvas".to_owned()),
        Just("audio_dsp".to_owned()),
        Just("stills".to_owned()),
    ]
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("gpu.compute".to_owned()),
        Just("canvas.2d".to_owned()),
        Just("audio.play".to_owned()),
        Just("fs.read".to_owned()),
        Just("net.fetch".to_owned()),
    ]
}

fn arb_profile() -> impl Strategy<Value = CapabilityProfile> {
    (
        prop::collection::btree_set(arb_cap_name(), 0..=3),
        prop::collection::btree_set(arb_cap_name(), 0..=3),
    )
        .prop_map(|(pure, impure)| CapabilityProfile {
            pure,
            impure,
            certified: true,
        })
}

fn arb_platform() -> impl Strategy<Value = PlatformDeclaration> {
    (
        prop::collection::btree_set(arb_component_name(), 0..=4),
        prop::collection::btree_set(arb_cap_name(), 0..=5),
    )
        .prop_map(|(components, offered_capabilities)| PlatformDeclaration {
            format_version: PLATFORM_FORMAT_VERSION,
            platform: "desk-prop".to_owned(),
            identity: ProviderIdentity([7; 32]),
            epoch: 1,
            version: ContractVersion { major: 1, minor: 0 },
            issued_at: 0,
            expires_at: None,
            components,
            offered_capabilities,
            reserved_extensions: Vec::new(),
        })
}

fn arb_specialization(fallback: Fallback) -> impl Strategy<Value = OptionalSpecialization> {
    (arb_component_name(), arb_profile()).prop_map(move |(component, profile)| {
        OptionalSpecialization {
            component,
            profile,
            fallback,
        }
    })
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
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

fn arb_valid_transport_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1u32..=MAX_TICK_HZ),
        prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        prop::collection::btree_set(arb_carrier(), 0..=4),
        prop::collection::btree_set(arb_carrier(), 0..=4),
        prop::option::of("[A-Za-z0-9 .,;-]{1,40}"),
    )
        .prop_map(
            |(
                latency_class,
                raw_hz,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                pref_set,
                deg_raw,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_hz
                };
                let preferred_carriers: Vec<DeliveryCarrier> = pref_set.iter().copied().collect();
                let degraded_carriers: Vec<DeliveryCarrier> = deg_raw
                    .into_iter()
                    .filter(|c| !pref_set.contains(c))
                    .collect();
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms,
                    min_carrier_tier,
                    supports_asymmetric,
                    preferred_carriers,
                    degraded_carriers,
                    degraded_warning,
                }
            },
        )
}

fn arb_client_transport() -> impl Strategy<Value = ClientTransport> {
    (
        arb_carrier(),
        prop::option::of(1u32..=10_000u32),
        prop::option::of(0u32..=100_000u32),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
    )
        .prop_map(
            |(carrier, poll_interval_ms, rtt_ms, carrier_tier)| ClientTransport {
                carrier,
                poll_interval_ms,
                rtt_ms,
                carrier_tier,
            },
        )
}

proptest! {
    #[test]
    fn platform_operand_unspecialized_degradation_partitions_and_never_adds_unbacked_caps(
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_specialization(Fallback::Unspecialized), 0..=5),
        declaration in arb_platform(),
        integrate_mode in any::<bool>(),
    ) {
        let mode = if integrate_mode {
            CompositionMode::Integrate
        } else {
            CompositionMode::Embed
        };
        let comp = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &declaration,
            &PROVIDER_REGISTRY,
        )
        .map_err(|err| TestCaseError::fail(format!("Unspecialized fallback refused: {err}")))?;

        prop_assert_eq!(comp.integrated.len() + comp.degraded.len(), specs.len());
        for component in &comp.integrated {
            prop_assert!(declaration.provides_component(component));
        }
        for degraded in &comp.degraded {
            match &degraded.why {
                Absence::MissingComponent => {
                    prop_assert!(!declaration.provides_component(&degraded.component));
                }
                Absence::MissingCapabilities(missing) => {
                    prop_assert!(declaration.provides_component(&degraded.component));
                    prop_assert!(!missing.is_empty());
                    for cap in missing {
                        prop_assert!(!declaration.offers_capability(cap));
                    }
                }
            }
        }
    }

    #[test]
    fn platform_operand_refuse_fallback_names_all_missing_required(
        parent in arb_profile(),
        child in arb_profile(),
        req_specs in prop::collection::vec(arb_specialization(Fallback::Refuse), 1..=4),
        opt_specs in prop::collection::vec(arb_specialization(Fallback::Unspecialized), 0..=3),
        declaration in arb_platform(),
    ) {
        let mut all_specs = Vec::with_capacity(req_specs.len() + opt_specs.len());
        all_specs.extend(req_specs.iter().cloned());
        all_specs.extend(opt_specs);

        let expected_missing: Vec<String> = req_specs
            .iter()
            .filter(|spec| {
                !declaration.provides_component(&spec.component)
                    || spec
                        .profile
                        .all()
                        .into_iter()
                        .any(|cap| !declaration.offers_capability(&cap))
            })
            .map(|spec| spec.component.clone())
            .collect();

        let res = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &all_specs,
            &declaration,
            &PROVIDER_REGISTRY,
        );

        if expected_missing.is_empty() {
            prop_assert!(res.is_ok());
        } else {
            let err = res
                .err()
                .ok_or_else(|| TestCaseError::fail("expected RequiredAbsent error"))?;
            prop_assert_eq!(err.platform.as_str(), declaration.platform.as_str());
            let got_names: Vec<String> = err.missing.iter().map(|d| d.component.clone()).collect();
            prop_assert_eq!(&got_names, &expected_missing);
            let rendered = err.to_string();
            prop_assert!(rendered.contains(&declaration.platform));
            for name in &expected_missing {
                prop_assert!(rendered.contains(name));
            }
        }
    }

    #[test]
    fn platform_operand_matches_direct_composition_of_folded_child(
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_specialization(Fallback::Unspecialized), 0..=4),
        declaration in arb_platform(),
        integrate_mode in any::<bool>(),
    ) {
        let mode = if integrate_mode {
            CompositionMode::Integrate
        } else {
            CompositionMode::Embed
        };
        let comp = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &declaration,
            &PROVIDER_REGISTRY,
        )
        .map_err(|err| TestCaseError::fail(format!("unexpected refusal: {err}")))?;

        let mut folded = child;
        for spec in &specs {
            let backed = declaration.provides_component(&spec.component)
                && spec
                    .profile
                    .all()
                    .into_iter()
                    .all(|cap| declaration.offers_capability(&cap));
            if backed {
                folded = folded.upsert(&spec.profile);
            }
        }
        let expected = composition_purity::evaluate(mode, &parent, &folded, &PROVIDER_REGISTRY);
        prop_assert_eq!(comp.outcome, expected);
    }

    #[test]
    fn transport_suitability_validate_roundtrips_and_rejects_boundaries(
        decl in arb_valid_transport_suitability(),
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        bad_hz in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 500),
        bad_rtt in (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 10_000),
        carrier in arb_carrier(),
    ) {
        prop_assert!(decl.validate().is_ok());

        let toml_text = toml::to_string(&decl)
            .map_err(|e| TestCaseError::fail(format!("toml::to_string failed: {e}")))?;
        let reparsed: TransportSuitability = toml::from_str(&toml_text)
            .map_err(|e| TestCaseError::fail(format!("toml::from_str failed: {e}")))?;
        prop_assert_eq!(&reparsed, &decl);

        // Out-of-bounds checks.
        let mut d_zero_hz = decl.clone();
        d_zero_hz.target_tick_hz = Some(0);
        prop_assert!(d_zero_hz.validate().is_err());

        let mut d_high_hz = decl.clone();
        d_high_hz.target_tick_hz = Some(bad_hz);
        prop_assert!(d_high_hz.validate().is_err());

        let mut d_async_hz = decl.clone();
        d_async_hz.latency_class = LatencyClass::Async;
        d_async_hz.target_tick_hz = Some(10);
        prop_assert!(d_async_hz.validate().is_err());

        let mut d_high_rtt = decl.clone();
        d_high_rtt.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(d_high_rtt.validate().is_err());

        let mut d_high_tier = decl.clone();
        d_high_tier.min_carrier_tier = Some(bad_tier);
        prop_assert!(d_high_tier.validate().is_err());

        let mut d_dup = decl.clone();
        d_dup.preferred_carriers = vec![carrier, carrier];
        d_dup.degraded_carriers = Vec::new();
        prop_assert!(d_dup.validate().is_err());

        let mut d_overlap = decl.clone();
        d_overlap.preferred_carriers = vec![carrier];
        d_overlap.degraded_carriers = vec![carrier];
        prop_assert!(d_overlap.validate().is_err());

        let mut d_long_warn = decl.clone();
        d_long_warn.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(d_long_warn.validate().is_err());

        let mut d_ctrl_warn = decl;
        d_ctrl_warn.degraded_warning = Some("line1\nline2".to_owned());
        prop_assert!(d_ctrl_warn.validate().is_err());
    }

    #[test]
    fn transport_preflight_warning_order_and_blocking_contract(
        decl in arb_valid_transport_suitability(),
        client in arb_client_transport(),
    ) {
        let report = transport_preflight(&decl, &client);

        // Strictly sorted in TransportWarningKind order with no duplicates.
        for pair in report.warnings.windows(2) {
            if let [a, b] = pair {
                prop_assert!(a.kind < b.kind);
            }
        }

        // Only BelowMinTier may be blocking.
        for w in &report.warnings {
            prop_assert_eq!(w.blocking, w.kind == TransportWarningKind::BelowMinTier);
        }

        let expected_blocks = matches!(
            (client.carrier_tier, decl.min_carrier_tier),
            (Some(tier), Some(min)) if tier < min
        );
        prop_assert_eq!(report.blocks(), expected_blocks);
    }

    #[test]
    fn transport_preflight_exact_trigger_conditions_and_overflow_safety(
        decl in arb_valid_transport_suitability(),
        mut client in arb_client_transport(),
        extreme_poll in any::<bool>(),
    ) {
        if extreme_poll {
            client.poll_interval_ms = Some(u32::MAX);
        }
        let report = transport_preflight(&decl, &client);
        let kinds: BTreeSet<TransportWarningKind> =
            report.warnings.iter().map(|w| w.kind).collect();

        prop_assert_eq!(
            kinds.contains(&TransportWarningKind::PollingLatency),
            !client.carrier.pushes() && decl.latency_class.needs_push()
        );

        let expect_poll_slow = !client.carrier.pushes()
            && matches!(
                (client.poll_interval_ms, decl.target_tick_hz),
                (Some(ms), Some(hz)) if u64::from(ms) * u64::from(hz) > 1_000
            );
        prop_assert_eq!(
            kinds.contains(&TransportWarningKind::PollSlowerThanTick),
            expect_poll_slow
        );

        prop_assert_eq!(
            kinds.contains(&TransportWarningKind::AsymmetricCarrier),
            client.carrier == DeliveryCarrier::Sse
                && decl.latency_class.needs_push()
                && !decl.supports_asymmetric
        );

        let expect_rtt = matches!(
            (client.rtt_ms, decl.max_comfortable_rtt_ms),
            (Some(rtt), Some(comfort)) if rtt > comfort
        );
        prop_assert_eq!(
            kinds.contains(&TransportWarningKind::RttAboveComfort),
            expect_rtt
        );

        prop_assert_eq!(
            kinds.contains(&TransportWarningKind::DegradedCarrier),
            decl.degraded_carriers.contains(&client.carrier)
        );
    }

    #[test]
    fn transport_preflight_upgrade_hints_strictly_better_and_suitable(
        decl in arb_valid_transport_suitability(),
        client in arb_client_transport(),
    ) {
        let report = transport_preflight(&decl, &client);
        let has_non_tier_warning = report
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);

        if !has_non_tier_warning {
            prop_assert!(report.upgrade_hints.is_empty());
        } else {
            for &hint in &report.upgrade_hints {
                prop_assert!(hint > client.carrier);
                prop_assert!(hint.pushes());
                prop_assert!(!decl.degraded_carriers.contains(&hint));
                prop_assert!(hint.bidirectional() || decl.supports_asymmetric);
            }
        }
    }

    #[test]
    fn delivery_carrier_best_first_ordering_and_display(
        carrier in arb_carrier(),
    ) {
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            if let [a, b] = pair {
                prop_assert!(a > b);
            }
        }
        prop_assert_eq!(carrier.to_string(), carrier.as_str());
        prop_assert_eq!(carrier.pushes(), carrier != DeliveryCarrier::Poll);
        prop_assert_eq!(
            carrier.bidirectional(),
            matches!(carrier, DeliveryCarrier::WebSocket | DeliveryCarrier::Quic)
        );
    }
}
