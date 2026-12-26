//! Contract tests pinning `id_caps::metering_schedule` (IDEA-0412, IDEA-0410,
//! refs #23061) against `WANTS_PROTOCOL.md`.
//!
//! `pkgs/id/crates/id-caps/src/metering_schedule.rs` is publicly exported by
//! `id-caps` while `WANTS_PROTOCOL.md` currently has zero mentions of
//! `metering_schedule`, `MeteringSchedule`, `ScheduleHistory`, `Calibration`,
//! or `FunctionMeter`. These contract tests pin the live wire names, TOML
//! schema, checked milli-unit pricing, versioned repricing history, basis-point
//! calibration drift detection, and two-level per-function metering/routing.

use std::error::Error;

use id_caps::metering_schedule::{
    Calibration, CalibrationCase, FunctionClass, FunctionMeter, HostUnits, MeterLimits,
    MeterRefusal, MeteringError, MeteringSchedule, Priced, ScheduleHistory, WorkDimension,
    WorkSample, route,
};

type TestResult = Result<(), Box<dyn Error>>;

const SAMPLE_TOML: &str = r"
version = 1

[providers.graph]
rows_visited = 250
bytes_hashed = 1

[providers.media]
frames_decoded = 4000
bytes_read = 2
bytes_written = 5
";

#[test]
fn work_dimensions_match_wire_names_and_serde_roundtrip() -> TestResult {
    let all = [
        (WorkDimension::RowsVisited, "rows_visited"),
        (WorkDimension::BytesHashed, "bytes_hashed"),
        (WorkDimension::FramesDecoded, "frames_decoded"),
        (WorkDimension::BytesRead, "bytes_read"),
        (WorkDimension::BytesWritten, "bytes_written"),
    ];
    for (dim, expected) in all {
        assert_eq!(dim.name(), expected);
        assert_eq!(WorkDimension::from_name(expected), Some(dim));
        let json = serde_json::to_string(&dim)?;
        assert_eq!(json, format!("\"{expected}\""));
        let back: WorkDimension = serde_json::from_str(&json)?;
        assert_eq!(back, dim);
    }
    assert_eq!(WorkDimension::from_name("unknown_dim"), None);
    Ok(())
}

#[test]
fn work_sample_accumulates_duplicates_with_saturation() {
    let sample = WorkSample::new(
        "graph",
        [
            (WorkDimension::RowsVisited, u64::MAX - 2),
            (WorkDimension::RowsVisited, 10),
            (WorkDimension::BytesHashed, 7),
        ],
    );
    assert_eq!(sample.provider, "graph");
    assert_eq!(
        sample.work.get(&WorkDimension::RowsVisited),
        Some(&u64::MAX)
    );
    assert_eq!(sample.work.get(&WorkDimension::BytesHashed), Some(&7));
}

#[test]
fn schedule_from_toml_pricing_rounding_and_error_refusals() -> TestResult {
    let schedule = MeteringSchedule::from_toml(SAMPLE_TOML)?;
    assert_eq!(schedule.version(), 1);
    assert_eq!(
        schedule.rate("graph", WorkDimension::RowsVisited),
        Some(250)
    );
    assert_eq!(schedule.rate("graph", WorkDimension::BytesWritten), None);

    // 10 * 250 + 1 * 1 = 2501 milli-units -> ceil(2501 / 1000) = 3 host units.
    let priced = schedule.price(&WorkSample::new(
        "graph",
        [
            (WorkDimension::RowsVisited, 10),
            (WorkDimension::BytesHashed, 1),
        ],
    ))?;
    assert_eq!(
        priced,
        Priced {
            version: 1,
            units: HostUnits(3),
        }
    );

    // Exact multiple of 1000 does not round up; empty work costs 0.
    let exact = schedule.price(&WorkSample::new("graph", [(WorkDimension::RowsVisited, 4)]))?;
    assert_eq!(exact.units, HostUnits(1));
    assert_eq!(
        schedule.price(&WorkSample::new("graph", []))?.units,
        HostUnits(0)
    );

    // Zero amount on an unlisted dimension is allowed, non-zero is refused.
    assert_eq!(
        schedule
            .price(&WorkSample::new(
                "graph",
                [(WorkDimension::FramesDecoded, 0)],
            ))?
            .units,
        HostUnits(0)
    );
    assert_eq!(
        schedule.price(&WorkSample::new(
            "graph",
            [(WorkDimension::FramesDecoded, 1)],
        )),
        Err(MeteringError::UnknownDimension {
            provider: String::from("graph"),
            dimension: "frames_decoded",
        })
    );
    assert_eq!(
        schedule.price(&WorkSample::new(
            "search",
            [(WorkDimension::RowsVisited, 1)],
        )),
        Err(MeteringError::UnknownProvider(String::from("search")))
    );

    // Checked multiplication and addition both refuse overflow.
    let mul_overflow = MeteringSchedule::new(1).with_rate("p", WorkDimension::BytesRead, u64::MAX);
    assert_eq!(
        mul_overflow.price(&WorkSample::new("p", [(WorkDimension::BytesRead, 2)])),
        Err(MeteringError::Overflow)
    );
    let add_overflow = MeteringSchedule::new(1)
        .with_rate("p", WorkDimension::BytesRead, u64::MAX)
        .with_rate("p", WorkDimension::BytesWritten, 1);
    assert_eq!(
        add_overflow.price(&WorkSample::new(
            "p",
            [
                (WorkDimension::BytesRead, 1),
                (WorkDimension::BytesWritten, 1),
            ],
        )),
        Err(MeteringError::Overflow)
    );
    Ok(())
}

#[test]
fn schedule_from_toml_accepts_empty_providers_and_rejects_malformed_inputs() -> TestResult {
    let bare = MeteringSchedule::from_toml("version = 7\n")?;
    assert_eq!(bare.version(), 7);
    assert_eq!(bare.rate("graph", WorkDimension::RowsVisited), None);

    let invalid_cases = [
        "not = [valid",
        "providers = {}",
        "version = -1",
        "version = 4294967296",
        "version = 1\nproviders = 42",
        "version = 1\n[providers]\ngraph = 1",
        "version = 1\n[providers.graph]\nrows_seen = 10",
        "version = 1\n[providers.graph]\nrows_visited = -1",
        "version = 1\n[providers.graph]\nrows_visited = \"10\"",
    ];
    for text in invalid_cases {
        let err = MeteringSchedule::from_toml(text);
        assert!(
            matches!(err, Err(MeteringError::Schedule(_))),
            "expected MeteringError::Schedule for {text:?}, got {err:?}"
        );
    }
    Ok(())
}

#[test]
fn schedule_history_is_strictly_monotonic_and_reprices_by_recorded_version() -> TestResult {
    let mut history = ScheduleHistory::new();
    assert_eq!(history.current(), None);
    assert_eq!(history.at(1), None);
    assert_eq!(
        history.price(&WorkSample::new("graph", [])),
        Err(MeteringError::UnknownVersion(0))
    );

    let v1 = MeteringSchedule::from_toml(SAMPLE_TOML)?;
    let v2 = MeteringSchedule::new(2).with_rate("graph", WorkDimension::RowsVisited, 500);
    history.publish(v1)?;
    history.publish(v2)?;

    assert_eq!(history.current().map(MeteringSchedule::version), Some(2));
    assert_eq!(history.at(1).map(MeteringSchedule::version), Some(1));

    // Equal and older versions are refused.
    assert_eq!(
        history.publish(MeteringSchedule::new(2)),
        Err(MeteringError::VersionNotNewer { got: 2, last: 2 })
    );
    assert_eq!(
        history.publish(MeteringSchedule::new(1)),
        Err(MeteringError::VersionNotNewer { got: 1, last: 2 })
    );

    let sample = WorkSample::new("graph", [(WorkDimension::RowsVisited, 4)]);
    assert_eq!(
        history.price(&sample)?,
        Priced {
            version: 2,
            units: HostUnits(2),
        }
    );
    assert_eq!(
        history.reprice(1, &sample)?,
        Priced {
            version: 1,
            units: HostUnits(1),
        }
    );
    assert_eq!(
        history.reprice(99, &sample),
        Err(MeteringError::UnknownVersion(99))
    );
    Ok(())
}

#[test]
fn calibration_enforces_exact_basis_point_tolerance_and_surfaces_errors() -> TestResult {
    let calibration = Calibration {
        cases: vec![
            CalibrationCase {
                name: String::from("graph scan"),
                sample: WorkSample::new("graph", [(WorkDimension::RowsVisited, 4000)]),
                expected: HostUnits(1000),
            },
            CalibrationCase {
                name: String::from("missing provider"),
                sample: WorkSample::new("search", [(WorkDimension::RowsVisited, 1)]),
                expected: HostUnits(1),
            },
        ],
        tolerance_bps: 500, // 5.00% -> [950, 1050] inclusive for expected=1000
    };

    // At 1050 (rate = 262.5 -> 262 gives 1048, 263 gives 1052), verify boundary.
    let within_schedule =
        MeteringSchedule::new(1).with_rate("graph", WorkDimension::RowsVisited, 262);
    let drifts_within = calibration.check(&within_schedule);
    assert_eq!(drifts_within.len(), 1);
    assert_eq!(drifts_within[0].name, "missing provider");
    assert_eq!(
        drifts_within[0].actual,
        Err(MeteringError::UnknownProvider(String::from("search")))
    );

    // Rate 263 yields 4000 * 263 / 1000 = 1052 (> 1050), triggering drift.
    let drifted_schedule =
        MeteringSchedule::new(1).with_rate("graph", WorkDimension::RowsVisited, 263);
    let drifts_over = calibration.check(&drifted_schedule);
    assert_eq!(drifts_over.len(), 2);
    assert_eq!(drifts_over[0].name, "graph scan");
    assert_eq!(drifts_over[0].expected, HostUnits(1000));
    assert_eq!(drifts_over[0].actual, Ok(HostUnits(1052)));
    Ok(())
}

#[test]
fn function_meter_two_level_limits_clock_clamp_and_class_routing() {
    let mut meter = FunctionMeter::new();
    let limits = MeterLimits {
        burst: 10,
        refill_per_tick: 3,
        tick_ceiling: 8,
    };
    meter.set("render", FunctionClass::Guest, limits, 10);
    meter.set(
        "graph",
        FunctionClass::Provider,
        MeterLimits {
            burst: 50,
            refill_per_tick: 50,
            tick_ceiling: 50,
        },
        10,
    );
    meter.set(
        "compact",
        FunctionClass::Maintenance,
        MeterLimits {
            burst: 50,
            refill_per_tick: 50,
            tick_ceiling: 50,
        },
        10,
    );

    assert_eq!(meter.available("unknown", 10), None);
    assert_eq!(meter.available("render", 10), Some(10));

    let p = |units: u64| Priced {
        version: 2,
        units: HostUnits(units),
    };

    // Unmetered function returns Guest class with MeterRefusal::Unmetered.
    let unmetered = meter.charge("unregistered", p(4), 10);
    assert_eq!(unmetered.class, FunctionClass::Guest);
    assert_eq!(unmetered.refused, Some(MeterRefusal::Unmetered));
    assert_eq!(unmetered.schedule_version, 2);

    // Tick ceiling (8) is checked before burst (10).
    let r1 = meter.charge("render", p(8), 10);
    assert_eq!(r1.refused, None);
    let r2 = meter.charge("render", p(1), 10);
    assert_eq!(r2.refused, Some(MeterRefusal::TickCeiling));
    assert_eq!(meter.available("render", 10), Some(2));

    // At tick 11: bucket refills by 3 -> 5; charge 4 succeeds, next charge 2 hits Burst.
    let r3 = meter.charge("render", p(4), 11);
    assert_eq!(r3.refused, None);
    let r4 = meter.charge("render", p(2), 11);
    assert_eq!(r4.refused, Some(MeterRefusal::Burst));

    // Backwards tick clamps to 11 (does not reset spent_this_tick or refill).
    let r5 = meter.charge("render", p(1), 5);
    assert_eq!(r5.tick, 11);
    assert_eq!(r5.refused, None);
    assert_eq!(meter.available("render", 11), Some(0));

    // Refill caps at burst = 10 over long idle periods.
    assert_eq!(meter.available("render", 10_000), Some(10));

    let r_prov = meter.charge("graph", p(6), 11);
    let r_maint = meter.charge("compact", p(7), 11);

    let sinks = route(vec![unmetered, r1, r2, r_prov, r3, r_maint]);
    let guest_units: Vec<u64> = sinks
        .get(&FunctionClass::Guest)
        .map(|v| v.iter().map(|r| r.units.0).collect())
        .unwrap_or_default();
    assert_eq!(guest_units, vec![4, 8, 1, 4]);
    assert_eq!(sinks.get(&FunctionClass::Provider).map(Vec::len), Some(1));
    assert_eq!(
        sinks.get(&FunctionClass::Maintenance).map(Vec::len),
        Some(1)
    );
}
