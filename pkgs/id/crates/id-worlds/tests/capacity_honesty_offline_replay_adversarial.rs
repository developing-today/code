//! Defensive offline-replay verification tests for `id_worlds::capacity_honesty` (Refs #23054).
//!
//! Exercises replay order-independence and exact-retry deduplication,
//! clock-skew future-sample exclusion and exact window/staleness boundaries,
//! zero-cap precedence and extreme over-cap permille saturation, least-squares
//! ceiling-rounded ETA and overflow degradation, dual-axis alert reason
//! ordering, multi-dimension report canonical sorting and tie-breaking,
//! duplicate-dimension curve handling, and byte-identical JSON wire parity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn sample(at_unix: u64, value: u64) -> CapacitySample {
    CapacitySample { at_unix, value }
}

fn curve(dimension: CapacityDimension, cap: u64, samples: Vec<CapacitySample>) -> CapacityCurve {
    CapacityCurve {
        dimension,
        cap,
        samples,
    }
}

#[test]
fn offline_replay_order_independence_dedup_idempotency_and_same_second_burst_peak() {
    let thresholds = HonestyThresholds::default();
    let ordered = curve(
        CapacityDimension::Members,
        1_000,
        vec![
            sample(NOW - 2 * DAY, 400),
            sample(NOW - DAY, 600),
            sample(NOW, 750),
            sample(NOW, 800),
        ],
    );

    // Shuffled and heavily duplicated replay of the exact same samples must yield
    // a bit-identical forecast, and the burst peak (800) at NOW must not be hidden by 750.
    let replayed = curve(
        CapacityDimension::Members,
        1_000,
        vec![
            sample(NOW, 750),
            sample(NOW - DAY, 600),
            sample(NOW, 800),
            sample(NOW - 2 * DAY, 400),
            sample(NOW - DAY, 600),
            sample(NOW, 800),
            sample(NOW - 2 * DAY, 400),
        ],
    );

    let f_ordered = forecast(&ordered, NOW, &thresholds);
    let f_replayed = forecast(&replayed, NOW, &thresholds);
    assert_eq!(f_ordered, f_replayed);

    let measured = f_ordered.measured().expect("measured forecast");
    assert_eq!(measured.current, 800);
    assert_eq!(measured.remaining, 200);
    assert_eq!(measured.used_permille, 800);
    assert_eq!(measured.samples_used, 4);
    assert_eq!(measured.measured_at_unix, NOW);
}

#[test]
fn offline_replay_clock_skew_future_exclusion_and_exact_window_staleness_boundaries() {
    let thresholds = HonestyThresholds {
        window_secs: 10_000,
        stale_after_secs: 300,
        ..HonestyThresholds::default()
    };

    // 1. All samples strictly in the future (clock skew) => Unavailable(NoSamples, None).
    let future_only = curve(
        CapacityDimension::FanOut,
        100,
        vec![sample(NOW + 1, 90), sample(u64::MAX, 100)],
    );
    assert_eq!(
        forecast(&future_only, NOW, &thresholds).status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoSamples,
            measured_at_unix: None,
        }
    );

    // 2. Exact staleness boundary: age == stale_after_secs is fresh; age == stale_after_secs + 1 is Stale.
    let exact_fresh = curve(CapacityDimension::FanOut, 100, vec![sample(NOW - 300, 50)]);
    let m_fresh = forecast(&exact_fresh, NOW, &thresholds);
    assert!(m_fresh.is_available());
    assert_eq!(m_fresh.measured().expect("fresh").current, 50);

    let just_stale = curve(CapacityDimension::FanOut, 100, vec![sample(NOW - 301, 50)]);
    assert_eq!(
        forecast(&just_stale, NOW, &thresholds).status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::Stale,
            measured_at_unix: Some(NOW - 301),
        }
    );

    // 3. Window lower bound is inclusive: NOW - window_secs counts, NOW - window_secs - 1 is ignored.
    let window_edge = curve(
        CapacityDimension::FanOut,
        100,
        vec![
            sample(NOW - 10_001, 1),
            sample(NOW - 10_000, 20),
            sample(NOW, 40),
        ],
    );
    let m_edge = forecast(&window_edge, NOW, &thresholds)
        .measured()
        .expect("window edge measured")
        .clone();
    assert_eq!(m_edge.samples_used, 2);
    assert_eq!(m_edge.current, 40);

    // 4. Small `now < window_secs` saturates window_start to 0 without underflow.
    let early_epoch = curve(
        CapacityDimension::Members,
        100,
        vec![sample(0, 10), sample(50, 20)],
    );
    let m_early = forecast(&early_epoch, 50, &thresholds);
    assert!(m_early.is_available());
    assert_eq!(m_early.measured().expect("early").samples_used, 2);
}

#[test]
fn offline_replay_zero_cap_precedence_and_extreme_over_cap_saturation() {
    let thresholds = HonestyThresholds::default();

    // Zero cap always reports NoCap with measured_at_unix: None, even when stale or populated.
    let zero_cap = curve(
        CapacityDimension::StorageBytes,
        0,
        vec![sample(NOW - 10_000, 500), sample(NOW, 999)],
    );
    assert_eq!(
        forecast(&zero_cap, NOW, &thresholds).status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoCap,
            measured_at_unix: None,
        }
    );

    // Extreme over-cap usage saturates used_permille to u32::MAX without panic,
    // sets remaining = 0, eta_secs = Some(0), level = AtCap, reasons = [AtCap].
    let extreme = curve(
        CapacityDimension::StorageBytes,
        1,
        vec![sample(NOW - 10, 5), sample(NOW, u64::MAX)],
    );
    let m = forecast(&extreme, NOW, &thresholds)
        .measured()
        .expect("extreme measured")
        .clone();
    assert_eq!(m.current, u64::MAX);
    assert_eq!(m.remaining, 0);
    assert_eq!(m.used_permille, u32::MAX);
    assert_eq!(m.eta_secs, Some(0));
    assert_eq!(m.level, CapacityLevel::AtCap);
    assert_eq!(m.reasons, vec![LevelReason::AtCap]);
}

#[test]
fn offline_replay_eta_ceiling_rounding_single_instant_and_i128_overflow_degradation() {
    let thresholds = HonestyThresholds::default();

    // 1. Multiple distinct values at a single instant => no trend, no ETA.
    let single_instant = curve(
        CapacityDimension::Members,
        1_000,
        vec![sample(NOW, 100), sample(NOW, 200), sample(NOW, 300)],
    );
    let m_single = forecast(&single_instant, NOW, &thresholds)
        .measured()
        .expect("single instant")
        .clone();
    assert_eq!(m_single.samples_used, 3);
    assert_eq!(m_single.current, 300);
    assert_eq!(m_single.trend, None);
    assert_eq!(m_single.eta_secs, None);

    // 2. Ceiling rounding of ETA: rising at 2 units/sec (10 -> 30 in 10s), cap = 35 => remaining 5 => ceil(5/2) = 3s.
    let ceil_curve = curve(
        CapacityDimension::FanOut,
        35,
        vec![sample(NOW - 10, 10), sample(NOW, 30)],
    );
    let m_ceil = forecast(&ceil_curve, NOW, &thresholds)
        .measured()
        .expect("ceil curve")
        .clone();
    assert_eq!(m_ceil.remaining, 5);
    assert_eq!(m_ceil.eta_secs, Some(3));
    assert_eq!(m_ceil.trend, Some(Trend::Rising { per_day: 2 * DAY }));

    // 3. Extreme time span causing i128 overflow in least_squares_slope degrades gracefully
    // to trend = None, eta_secs = None without panicking.
    let wide_thresholds = HonestyThresholds {
        window_secs: u64::MAX,
        stale_after_secs: u64::MAX,
        ..HonestyThresholds::default()
    };
    let overflow_curve = curve(
        CapacityDimension::StorageBytes,
        u64::MAX,
        vec![
            sample(0, 1),
            sample(u64::MAX / 2, u64::MAX / 4),
            sample(u64::MAX, u64::MAX / 2),
        ],
    );
    let m_ovf = forecast(&overflow_curve, u64::MAX, &wide_thresholds)
        .measured()
        .expect("overflow curve still measured")
        .clone();
    assert_eq!(m_ovf.current, u64::MAX / 2);
    assert_eq!(m_ovf.trend, None);
    assert_eq!(m_ovf.eta_secs, None);
}

#[test]
fn offline_replay_dual_axis_alert_reason_precedence_and_ordering() {
    let thresholds = HonestyThresholds::default();

    // Case A: Share is Watch (750 permille), ETA is Warn (250 remaining at 50/day => 5 days <= 7 days).
    // Reason ordering must place EtaWithinWarnHorizon (Warn) before UsedAboveWatch (Watch).
    let eta_warn_share_watch = curve(
        CapacityDimension::Members,
        1_000,
        vec![sample(NOW - DAY, 700), sample(NOW, 750)],
    );
    let m_a = forecast(&eta_warn_share_watch, NOW, &thresholds)
        .measured()
        .expect("case A")
        .clone();
    assert_eq!(m_a.level, CapacityLevel::Warn);
    assert_eq!(
        m_a.reasons,
        vec![
            LevelReason::EtaWithinWarnHorizon,
            LevelReason::UsedAboveWatch,
        ]
    );

    // Case B: Share is Warn (920 permille), ETA is Watch (80 remaining at 4/day => 20 days <= 30 days).
    // Reason ordering must place UsedAboveWarn (Warn) before EtaWithinWatchHorizon (Watch).
    let share_warn_eta_watch = curve(
        CapacityDimension::Members,
        1_000,
        vec![sample(NOW - DAY, 916), sample(NOW, 920)],
    );
    let m_b = forecast(&share_warn_eta_watch, NOW, &thresholds)
        .measured()
        .expect("case B")
        .clone();
    assert_eq!(m_b.level, CapacityLevel::Warn);
    assert_eq!(
        m_b.reasons,
        vec![
            LevelReason::UsedAboveWarn,
            LevelReason::EtaWithinWatchHorizon,
        ]
    );

    // Case C: Both Warn (920 permille, 80 remaining at 20/day => 4 days).
    let both_warn = curve(
        CapacityDimension::Members,
        1_000,
        vec![sample(NOW - DAY, 900), sample(NOW, 920)],
    );
    let m_c = forecast(&both_warn, NOW, &thresholds)
        .measured()
        .expect("case C")
        .clone();
    assert_eq!(m_c.level, CapacityLevel::Warn);
    assert_eq!(
        m_c.reasons,
        vec![
            LevelReason::UsedAboveWarn,
            LevelReason::EtaWithinWarnHorizon,
        ]
    );
}

#[test]
fn offline_replay_multi_dimension_canonical_ordering_tie_breaking_and_all_unavailable() {
    let thresholds = HonestyThresholds::default();

    // Two dimensions tie at Warn; canonical order is Members < StorageBytes < FanOut,
    // so StorageBytes must win over FanOut regardless of input slice order.
    let report = capacity_report(
        &[
            curve(CapacityDimension::FanOut, 100, vec![sample(NOW, 95)]),
            curve(CapacityDimension::Members, 100, vec![]),
            curve(CapacityDimension::StorageBytes, 100, vec![sample(NOW, 92)]),
        ],
        NOW,
        &thresholds,
    );
    assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
    assert_eq!(report.generated_at_unix, NOW);
    assert_eq!(
        report
            .dimensions
            .iter()
            .map(|d| d.dimension)
            .collect::<Vec<_>>(),
        vec![
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ]
    );
    assert_eq!(report.highest_level(), Some(CapacityLevel::Warn));
    assert_eq!(
        report.most_urgent().expect("most urgent").dimension,
        CapacityDimension::StorageBytes
    );
    assert!(report.has_unavailable());
    assert_eq!(report.unavailable().count(), 1);

    // When every dimension is unavailable, most_urgent() and highest_level() are None.
    let all_unavail = capacity_report(
        &[
            curve(CapacityDimension::Members, 0, vec![sample(NOW, 10)]),
            curve(CapacityDimension::StorageBytes, 100, vec![]),
            curve(
                CapacityDimension::FanOut,
                100,
                vec![sample(NOW - 7_200, 50)],
            ),
        ],
        NOW,
        &thresholds,
    );
    assert!(all_unavail.most_urgent().is_none());
    assert_eq!(all_unavail.highest_level(), None);
    assert!(all_unavail.has_unavailable());
    assert_eq!(all_unavail.unavailable().count(), 3);
}

#[test]
fn offline_replay_duplicate_dimension_curves_preserve_both_entries_and_first_lookup() {
    let thresholds = HonestyThresholds::default();
    let ok_members = curve(CapacityDimension::Members, 100, vec![sample(NOW, 10)]);
    let at_cap_members = curve(CapacityDimension::Members, 100, vec![sample(NOW, 100)]);

    let report = capacity_report(&[ok_members, at_cap_members], NOW, &thresholds);
    assert_eq!(report.dimensions.len(), 2);
    // `most_urgent()` scans all entries and finds the AtCap entry,
    // while `dimension()` returns the first matching entry.
    assert_eq!(report.highest_level(), Some(CapacityLevel::AtCap));
    assert_eq!(
        report
            .dimension(CapacityDimension::Members)
            .expect("first members")
            .level(),
        Some(CapacityLevel::Ok)
    );
}

#[test]
fn offline_replay_wire_json_serialization_is_byte_identical_across_input_permutations() {
    let thresholds = HonestyThresholds::default();
    let c_members = curve(
        CapacityDimension::Members,
        1_000,
        vec![sample(NOW - DAY, 400), sample(NOW, 350)],
    );
    let c_storage = curve(
        CapacityDimension::StorageBytes,
        1_000,
        vec![sample(NOW - DAY, 500), sample(NOW, 500)],
    );
    let c_fanout = curve(
        CapacityDimension::FanOut,
        100,
        vec![sample(NOW - 7_200, 80)],
    );

    let r_a = capacity_report(
        &[c_members.clone(), c_storage.clone(), c_fanout.clone()],
        NOW,
        &thresholds,
    );
    let r_b = capacity_report(&[c_fanout, c_storage, c_members], NOW, &thresholds);

    let json_a = serde_json::to_string(&r_a).expect("serialize r_a");
    let json_b = serde_json::to_string(&r_b).expect("serialize r_b");
    assert_eq!(json_a, json_b);

    let val: serde_json::Value = serde_json::from_str(&json_a).expect("parse json_a");
    assert_eq!(val["schema"], CAPACITY_REPORT_SCHEMA);
    assert_eq!(val["dimensions"][0]["trend"]["direction"], "falling");
    assert_eq!(val["dimensions"][1]["trend"]["direction"], "flat");
    assert_eq!(val["dimensions"][2]["status"], "unavailable");
    assert_eq!(val["dimensions"][2]["reason"], "stale");
}
