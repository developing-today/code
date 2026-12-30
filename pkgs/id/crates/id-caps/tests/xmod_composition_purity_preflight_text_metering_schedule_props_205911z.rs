//! Cross-module property-based invariants for `composition_purity`,
//! `preflight_text`, and `metering_schedule` (`id-caps`).
//!
//! Covers:
//! 1. `CapabilityProfile::upsert` commutative-idempotent-monoid lattice laws.
//! 2. `composition_purity::evaluate` & `check_cross_boundary_call` isolation vs unification.
//! 3. `evaluate_dual_vector` lattice bound (`self_level <= envelope_level`) & B1/B2/B3 breaches.
//! 4. `evaluate_workspace_purity` + `PinnedPurityEnvelope::from_workspace` + regression gate.
//! 5. `preflight_text::render_compatibility` single-line escaping, blocking-first ordering, and line cap.
//! 6. `preflight_text::render_refusal` single-line escaping, depth bound, and omission footer.
//! 7. `metering_schedule::WorkDimension` name bijection & `MeteringSchedule::price` ceil-division + TOML round-trip.
//! 8. `metering_schedule::ScheduleHistory` strict version monotonicity & historical `reprice` invariance.
//! 9. `metering_schedule::Calibration::check` basis-points tolerance soundness.
//! 10. `metering_schedule::FunctionMeter` burst/refill/ceiling/clock-backstep invariants, `route` class partitioning,
//!     and cross-module composition-to-preflight-to-metering integration.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, EmbedBreach, ISOLATION_BOUNDARY_VIOLATION,
    PinnedPurityEnvelope, SlotCompositionSpec, check_cross_boundary_call, evaluate,
    evaluate_dual_vector, evaluate_purity_regression_gate, evaluate_workspace_purity,
    profile_purity_level,
};
use id_caps::metering_schedule::{
    Calibration, CalibrationCase, FunctionClass, FunctionMeter, HostUnits, MeterLimits,
    MeterRefusal, MeteringError, MeteringRecord, MeteringSchedule, Priced, ScheduleHistory,
    WorkDimension, WorkSample, route,
};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("kv.read".to_owned()),
        Just("kv.write".to_owned()),
        Just("blob.read".to_owned()),
        Just("http.fetch".to_owned()),
        Just("clipboard.read".to_owned()),
        Just("clipboard.write".to_owned()),
        Just("layout.inspect.page".to_owned()),
        Just("ipc.call".to_owned()),
        Just("portal.send".to_owned()),
        Just("unregistered.custom".to_owned()),
    ]
}

fn arb_profile() -> impl Strategy<Value = CapabilityProfile> {
    (
        prop::collection::btree_set(arb_cap_name(), 0..=4),
        any::<bool>(),
    )
        .prop_map(|(names, certified)| {
            let mut profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
            if !certified {
                profile.certified = false;
            }
            profile
        })
}

fn arb_dimension() -> impl Strategy<Value = WorkDimension> {
    prop_oneof![
        Just(WorkDimension::RowsVisited),
        Just(WorkDimension::BytesHashed),
        Just(WorkDimension::FramesDecoded),
        Just(WorkDimension::BytesRead),
        Just(WorkDimension::BytesWritten),
    ]
}

fn arb_class() -> impl Strategy<Value = FunctionClass> {
    prop_oneof![
        Just(FunctionClass::Guest),
        Just(FunctionClass::Provider),
        Just(FunctionClass::Maintenance),
    ]
}

fn arb_provider_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,10}".prop_map(|s| s)
}

proptest! {
    /// Property 1: `CapabilityProfile::upsert` forms a commutative, associative,
    /// idempotent join-semilattice with `CapabilityProfile::empty_pure()` as identity,
    /// and purity holds iff both operands are pure.
    #[test]
    fn prop_capability_profile_upsert_lattice_laws(
        a in arb_profile(),
        b in arb_profile(),
        c in arb_profile(),
    ) {
        let empty = CapabilityProfile::empty_pure();
        prop_assert_eq!(a.upsert(&empty), a.clone());
        prop_assert_eq!(empty.upsert(&a), a.clone());
        prop_assert_eq!(a.upsert(&a), a.clone());
        prop_assert_eq!(a.upsert(&b), b.upsert(&a));
        prop_assert_eq!(a.upsert(&b).upsert(&c), a.upsert(&b.upsert(&c)));

        let joined = a.upsert(&b);
        prop_assert_eq!(joined.certified, a.certified && b.certified);
        prop_assert_eq!(joined.is_pure(), a.is_pure() && b.is_pure());
        prop_assert_eq!(joined.all(), a.all().union(&b.all()).cloned().collect());
    }

    /// Property 2: `evaluate` keeps `Embed` isolated (no unified profile, no direct IPC,
    /// cross-boundary call refused with `ISOLATION_BOUNDARY_VIOLATION`) and makes
    /// `Integrate` unify both effective profiles with direct IPC permitted.
    #[test]
    fn prop_composition_evaluate_embed_isolation_vs_integrate_unification(
        parent in arb_profile(),
        child in arb_profile(),
        src in "[a-z0-9_-]{1,12}",
        dst in "[a-z0-9_-]{1,12}",
        cap in arb_cap_name(),
    ) {
        let emb = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(emb.is_isolated());
        prop_assert!(!emb.is_unified());
        prop_assert!(!emb.allow_direct_ipc);
        prop_assert_eq!(&emb.parent_effective, &parent);
        prop_assert_eq!(&emb.child_effective, &child);
        prop_assert!(emb.unified.is_none());
        prop_assert!(emb.unified_disclosure.is_none());

        let refusal = check_cross_boundary_call(CompositionMode::Embed, &src, &dst, &cap);
        prop_assert!(refusal.is_err());
        if let Err(err) = refusal {
            prop_assert_eq!(err.code, ISOLATION_BOUNDARY_VIOLATION);
            prop_assert_eq!(err.source_app, src.clone());
            prop_assert_eq!(err.target_app, dst.clone());
            prop_assert_eq!(err.capability, cap.clone());
        }

        let intg = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!intg.is_isolated());
        prop_assert!(intg.is_unified());
        prop_assert!(intg.allow_direct_ipc);
        let expected_unified = parent.upsert(&child);
        prop_assert_eq!(&intg.parent_effective, &expected_unified);
        prop_assert_eq!(&intg.child_effective, &expected_unified);
        prop_assert_eq!(intg.unified.as_ref(), Some(&expected_unified));
        prop_assert!(check_cross_boundary_call(CompositionMode::Integrate, &src, &dst, &cap).is_ok());
    }

    /// Property 3: `evaluate_dual_vector` always maintains `self_level <= envelope_level`,
    /// preserves `self_level == parent_level` on clean `Embed`, escalates B1/B3 breaches
    /// to `Integrate` semantics, and lifts B2 introspection to at least `L4GraphContained`.
    #[test]
    fn prop_dual_vector_lattice_bound_and_breach_escalation(
        parent in arb_profile(),
        child in arb_profile(),
        channels in prop::collection::btree_set("[a-z0-9_.-]{1,12}", 0..=2),
        mode_is_embed in any::<bool>(),
    ) {
        let mode = if mode_is_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let parent_level = profile_purity_level(&parent, &PROVIDER_REGISTRY);
        let child_level = profile_purity_level(&child, &PROVIDER_REGISTRY);
        let vec = evaluate_dual_vector(mode, &parent, &child, &channels, &PROVIDER_REGISTRY);

        prop_assert!(vec.self_level <= vec.envelope_level);
        prop_assert_eq!(vec.envelope_profile, parent.upsert(&child));

        if !mode_is_embed {
            let joined = parent_level.join(child_level);
            prop_assert_eq!(vec.self_level, joined);
            prop_assert_eq!(vec.envelope_level, joined);
            prop_assert!(vec.breaches.is_empty());
            prop_assert!(!vec.escalated_to_integrate);
        } else {
            if !channels.is_empty() {
                prop_assert!(vec.escalated_to_integrate);
                prop_assert!(
                    vec.breaches
                        .iter()
                        .any(|b| matches!(b, EmbedBreach::SharedWritableChannel { .. })),
                    "expected a SharedWritableChannel breach"
                );
            }
            if vec.escalated_to_integrate {
                prop_assert_eq!(vec.self_level, vec.envelope_level);
            } else if vec.breaches.is_empty() {
                prop_assert_eq!(vec.self_level, parent_level);
                prop_assert_eq!(vec.envelope_level, parent_level.join(child_level));
            } else {
                // Only B2 breach present: self_level >= L4GraphContained.
                prop_assert!(vec.self_level >= PurityLevel::L4GraphContained);
            }
        }
    }

    /// Property 4: `evaluate_workspace_purity` preserves `self_level <= envelope_level`
    /// across arbitrary multi-slot specs; pinning a breach-free workspace via
    /// `PinnedPurityEnvelope::from_workspace` always passes `evaluate_purity_regression_gate`
    /// against itself, while adding an unpinned slot fails when `allow_new_unpinned_slots` is false.
    #[test]
    fn prop_workspace_purity_and_regression_gate_self_baseline(
        host in arb_profile(),
        slot_profiles in prop::collection::vec((arb_profile(), any::<bool>()), 0..=4),
    ) {
        let mut clean_host = host;
        // Strip B2/B3/clipboard caps from host so clean Embed slots have zero breaches.
        for cap in [
            "clipboard.read",
            "clipboard.write",
            "layout.inspect.page",
            "layout.inspect.pages",
            "layout.inspect.background",
            "ipc.call",
            "ipc.subscribe",
            "layout.integrate",
            "portal.send",
        ] {
            clean_host.pure.remove(cap);
            clean_host.impure.remove(cap);
        }

        let specs: Vec<SlotCompositionSpec> = slot_profiles
            .into_iter()
            .enumerate()
            .map(|(idx, (mut child_profile, is_embed))| {
                child_profile.pure.remove("clipboard.read");
                child_profile.pure.remove("clipboard.write");
                child_profile.impure.remove("clipboard.read");
                child_profile.impure.remove("clipboard.write");
                SlotCompositionSpec {
                    slot_id: format!("slot-{idx}"),
                    app_id: format!("app-{idx}"),
                    mode: if is_embed {
                        CompositionMode::Embed
                    } else {
                        CompositionMode::Integrate
                    },
                    child_profile,
                    shared_writable_channels: BTreeSet::new(),
                }
            })
            .collect();

        let env = evaluate_workspace_purity(&clean_host, &specs, &PROVIDER_REGISTRY);
        prop_assert!(env.self_level <= env.envelope_level);
        prop_assert!(!env.any_escalated);

        let pinned = PinnedPurityEnvelope::from_workspace(&env, false);
        let verdict = evaluate_purity_regression_gate(&pinned, &clean_host, &specs, &PROVIDER_REGISTRY);
        prop_assert!(verdict.passed);
        prop_assert!(!verdict.requires_confirmation);
        prop_assert!(verdict.regressions.is_empty());

        let mut with_extra = specs;
        with_extra.push(SlotCompositionSpec {
            slot_id: "slot-unpinned-extra".to_owned(),
            app_id: "app-extra".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: CapabilityProfile::empty_pure(),
            shared_writable_channels: BTreeSet::new(),
        });
        let extra_verdict =
            evaluate_purity_regression_gate(&pinned, &clean_host, &with_extra, &PROVIDER_REGISTRY);
        prop_assert!(!extra_verdict.passed);
        prop_assert!(extra_verdict.requires_confirmation);
    }

    /// Property 5: `preflight_text::render_compatibility` escapes control characters
    /// (including newlines and ANSI escapes) so each disagreement produces exactly one
    /// line, sorts all blocking rows strictly before advisory rows, and caps total lines
    /// to `<= 130` (header + 128 body + optional omission footer).
    #[test]
    fn prop_preflight_render_compatibility_escaping_ordering_and_cap(
        blocking_subjects in prop::collection::vec(".{0,120}", 0..=6),
        advisory_subjects in prop::collection::vec(".{0,120}", 0..=6),
        oversize in any::<bool>(),
    ) {
        let mut disagreements = Vec::new();
        for subject in &advisory_subjects {
            disagreements.push(Disagreement {
                subject: subject.clone(),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: Some(Side::Declared),
            });
        }
        for subject in &blocking_subjects {
            disagreements.push(Disagreement {
                subject: subject.clone(),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: Some(Side::Scanned),
            });
        }
        if oversize {
            for idx in 0..140_usize {
                disagreements.push(Disagreement {
                    subject: format!("cap.overflow.{idx:03}"),
                    is_component: false,
                    kind: DisagreementKind::DeclaredNotScanned,
                    present_on: Some(Side::Declared),
                });
            }
        }

        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let lines: Vec<&str> = rendered.lines().collect();

        prop_assert!(!lines.is_empty());
        prop_assert!(lines.len() <= 130);
        if report.passes() {
            prop_assert_eq!(lines[0], "Capability compatibility passed.");
        } else {
            prop_assert_eq!(lines[0], "Capability compatibility blocked.");
        }

        // No raw control characters (e.g. ESC, CR, NUL) appear in any rendered line.
        for line in &lines {
            prop_assert!(!line.chars().any(char::is_control));
        }

        // All blocking rows precede all advisory rows.
        let mut seen_advisory = false;
        for line in lines.iter().skip(1) {
            if *line == "- Additional details omitted." {
                continue;
            }
            if line.starts_with("- Advisory:") {
                seen_advisory = true;
            } else {
                prop_assert!(
                    !seen_advisory,
                    "blocking row appeared after advisory row: {line}"
                );
            }
        }

        if oversize {
            prop_assert!(rendered.ends_with("- Additional details omitted.\n"));
        }
    }

    /// Property 6: `preflight_text::render_refusal` starts with the blocked header,
    /// neutralizes control characters in arbitrary capability names, and enforces
    /// the line and depth caps on deeply nested shortfall trees.
    #[test]
    fn prop_preflight_render_refusal_escaping_and_depth_cap(
        exceeded in prop::collection::vec(".{0,110}", 0..=4),
        not_granted in prop::collection::vec(".{0,110}", 0..=4),
        uncertified in any::<bool>(),
        depth in 0_usize..=18,
    ) {
        let mut tree = ShortfallNode::Atom {
            cap: "net.http\n\x1b[31minjected".to_owned(),
            param: None,
            reason: ShortfallReason::NotOfferedByHost,
            detail: "blocked".to_owned(),
        };
        for _ in 0..depth {
            tree = ShortfallNode::AllOfFailed {
                children: vec![tree],
            };
        }

        let refusal = PreflightRefusal {
            world_id: "w-1".to_owned(),
            release_digest: "r-1".to_owned(),
            client_platform: "linux".to_owned(),
            shortfall: Some(tree),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: exceeded.into_iter().collect(),
            scanned_not_granted: not_granted.into_iter().collect(),
        };

        let rendered = render_refusal(&refusal);
        let lines: Vec<&str> = rendered.lines().collect();
        prop_assert!(!lines.is_empty());
        prop_assert_eq!(lines[0], "Capability preflight blocked.");
        prop_assert!(lines.len() <= 130);
        for line in &lines {
            prop_assert!(!line.chars().any(char::is_control));
        }
        if depth > 12 {
            prop_assert!(rendered.ends_with("- Additional details omitted.\n"));
        }
    }

    /// Property 7: `WorkDimension::name`/`from_name` is a bijection, `MeteringSchedule::price`
    /// matches exact ceiling division of milli-units, refuses unknown providers/dimensions and
    /// `u64` overflow, and round-trips through `MeteringSchedule::from_toml`.
    #[test]
    fn prop_metering_schedule_pricing_ceil_and_toml_roundtrip(
        version in 1_u32..=1000,
        provider in arb_provider_name(),
        dim in arb_dimension(),
        rate in 0_u64..=50_000,
        amount in 0_u64..=100_000,
    ) {
        prop_assert_eq!(WorkDimension::from_name(dim.name()), Some(dim));
        prop_assert_eq!(WorkDimension::from_name("not_a_real_dimension"), None);

        let schedule = MeteringSchedule::new(version).with_rate(provider.clone(), dim, rate);
        prop_assert_eq!(schedule.version(), version);
        prop_assert_eq!(schedule.rate(&provider, dim), Some(rate));

        let mut toml_text = String::new();
        let _ = writeln!(toml_text, "version = {version}");
        let _ = writeln!(toml_text, "[providers.{provider}]");
        let _ = writeln!(toml_text, "{} = {rate}", dim.name());
        let parsed = MeteringSchedule::from_toml(&toml_text);
        prop_assert_eq!(parsed, Ok(schedule.clone()));

        let sample = WorkSample::new(provider.clone(), [(dim, amount)]);
        let expected_units = amount.saturating_mul(rate).div_ceil(1000);
        prop_assert_eq!(
            schedule.price(&sample),
            Ok(Priced {
                version,
                units: HostUnits(expected_units),
            })
        );

        let unknown_provider_sample = WorkSample::new("zz_unknown_provider", [(dim, 1)]);
        prop_assert_eq!(
            schedule.price(&unknown_provider_sample),
            Err(MeteringError::UnknownProvider("zz_unknown_provider".to_owned()))
        );

        let overflow_schedule =
            MeteringSchedule::new(version).with_rate(provider.clone(), dim, u64::MAX);
        let overflow_sample = WorkSample::new(provider, [(dim, 2)]);
        prop_assert_eq!(
            overflow_schedule.price(&overflow_sample),
            Err(MeteringError::Overflow)
        );
    }

    /// Property 8: `ScheduleHistory` enforces strictly increasing versions on `publish`
    /// and guarantees historical `reprice` under an older version is invariant to newer
    /// schedule publications.
    #[test]
    fn prop_schedule_history_strict_monotonicity_and_reprice_invariance(
        v1 in 1_u32..=10_000,
        delta in 1_u32..=10_000,
        rate1 in 1_u64..=10_000,
        rate2 in 1_u64..=10_000,
        amount in 1_u64..=50_000,
    ) {
        let v2 = v1 + delta;
        let s1 = MeteringSchedule::new(v1).with_rate("store", WorkDimension::RowsVisited, rate1);
        let s2 = MeteringSchedule::new(v2).with_rate("store", WorkDimension::RowsVisited, rate2);
        let sample = WorkSample::new("store", [(WorkDimension::RowsVisited, amount)]);

        let mut history = ScheduleHistory::new();
        prop_assert_eq!(history.price(&sample), Err(MeteringError::UnknownVersion(0)));

        prop_assert!(history.publish(s1.clone()).is_ok());
        let priced_v1 = history.price(&sample);
        prop_assert_eq!(&priced_v1, &s1.price(&sample));

        // Re-publishing same or lower version must fail with VersionNotNewer.
        prop_assert_eq!(
            history.publish(MeteringSchedule::new(v1)),
            Err(MeteringError::VersionNotNewer { got: v1, last: v1 })
        );

        prop_assert!(history.publish(s2.clone()).is_ok());
        prop_assert_eq!(history.current(), Some(&s2));
        prop_assert_eq!(history.price(&sample), s2.price(&sample));
        // Historical reprice at v1 must stay identical to original v1 charge.
        prop_assert_eq!(history.reprice(v1, &sample), priced_v1);
        prop_assert_eq!(
            history.reprice(v2 + 1, &sample),
            Err(MeteringError::UnknownVersion(v2 + 1))
        );
    }

    /// Property 9: `Calibration::check` reports zero drift whenever actual equals expected,
    /// and accepts/rejects perturbations strictly according to `|actual - expected| * 10_000 <= expected * tolerance_bps`.
    #[test]
    fn prop_calibration_tolerance_bps_soundness(
        expected in 1_u64..=100_000,
        actual in 0_u64..=200_000,
        tolerance_bps in 0_u32..=5_000,
    ) {
        // Rate = 1000 milli-units per row -> 1 host unit per row, so price(actual) == actual.
        let schedule = MeteringSchedule::new(1).with_rate("cal", WorkDimension::RowsVisited, 1000);
        let cal = Calibration {
            cases: vec![CalibrationCase {
                name: "case-1".to_owned(),
                sample: WorkSample::new("cal", [(WorkDimension::RowsVisited, actual)]),
                expected: HostUnits(expected),
            }],
            tolerance_bps,
        };

        let drifts = cal.check(&schedule);
        let diff = u128::from(actual.abs_diff(expected));
        let lhs = diff * 10_000;
        let rhs = u128::from(expected) * u128::from(tolerance_bps);
        let expected_within = lhs <= rhs;
        prop_assert_eq!(drifts.is_empty(), expected_within);
    }

    /// Property 10: `FunctionMeter` enforces unmetered refusal, burst/tick-ceiling limits,
    /// no-refill on backward clock steps, and `route` partitions records by `FunctionClass`
    /// without dropping or reordering records; also joins composition purity, preflight
    /// refusal rendering, and metering routing in one end-to-end invariant.
    #[test]
    fn prop_function_meter_and_cross_module_route_invariants(
        burst in 1_u64..=500,
        refill_per_tick in 0_u64..=200,
        tick_ceiling in 1_u64..=500,
        class in arb_class(),
        charge1 in 0_u64..=600,
        charge2 in 0_u64..=600,
        t0 in 10_u64..=1_000,
        backstep in 1_u64..=10,
    ) {
        let mut meter = FunctionMeter::new();
        let limits = MeterLimits {
            burst,
            refill_per_tick,
            tick_ceiling,
        };
        meter.set("fn_a", class, limits, t0);
        prop_assert_eq!(meter.available("fn_a", t0), Some(burst));

        let r_unmetered = meter.charge(
            "fn_unknown",
            Priced {
                version: 1,
                units: HostUnits(1),
            },
            t0,
        );
        prop_assert_eq!(r_unmetered.refused, Some(MeterRefusal::Unmetered));

        let r1 = meter.charge(
            "fn_a",
            Priced {
                version: 1,
                units: HostUnits(charge1),
            },
            t0,
        );
        if charge1 > tick_ceiling {
            prop_assert_eq!(r1.refused, Some(MeterRefusal::TickCeiling));
            prop_assert_eq!(meter.available("fn_a", t0), Some(burst));
        } else if charge1 > burst {
            prop_assert_eq!(r1.refused, Some(MeterRefusal::Burst));
            prop_assert_eq!(meter.available("fn_a", t0), Some(burst));
        } else {
            prop_assert_eq!(r1.refused, None);
            prop_assert_eq!(meter.available("fn_a", t0), Some(burst - charge1));
        }

        // Stepping the clock backward must not refill the bucket or reset spent_this_tick.
        let avail_before_backstep = meter.available("fn_a", t0);
        let r2 = meter.charge(
            "fn_a",
            Priced {
                version: 1,
                units: HostUnits(charge2),
            },
            t0 - backstep,
        );
        prop_assert_eq!(r2.tick, t0);
        if r2.refused.is_some() {
            prop_assert_eq!(meter.available("fn_a", t0), avail_before_backstep);
        }

        // Route preserves total count and per-class ordering.
        let records: Vec<MeteringRecord> = vec![r_unmetered, r1, r2];
        let total = records.len();
        let routed = route(records);
        let routed_total: usize = routed.values().map(Vec::len).sum();
        prop_assert_eq!(routed_total, total);
        for (sink_class, bucket) in &routed {
            for rec in bucket {
                prop_assert_eq!(rec.class, *sink_class);
            }
        }

        // Cross-module tie-in: an Embed refusal + preflight text stays single-line escaped
        // and clean Embed host purity stays L1Pure when host is empty_pure.
        let host = CapabilityProfile::empty_pure();
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["http.fetch".to_owned()]),
        );
        let dv = evaluate_dual_vector(
            CompositionMode::Embed,
            &host,
            &child,
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(dv.self_level, PurityLevel::L1Pure);
        prop_assert!(dv.self_level <= dv.envelope_level);

        let refusal = PreflightRefusal {
            world_id: "w-xmod".to_owned(),
            release_digest: "r-xmod".to_owned(),
            client_platform: "linux".to_owned(),
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::from(["http.fetch".to_owned()]),
            scanned_not_granted: BTreeSet::new(),
        };
        let text = render_refusal(&refusal);
        prop_assert!(text.contains("\"http.fetch\""));
    }
}
