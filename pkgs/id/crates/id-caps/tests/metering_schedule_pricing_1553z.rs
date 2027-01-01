//! Pricing, schedule history, calibration drift, and two-level per-function
//! metering invariants for [`id_caps::metering_schedule`].

use id_caps::metering_schedule::{
    Calibration, CalibrationCase, FunctionClass, FunctionMeter, HostUnits, MeterLimits,
    MeterRefusal, MeteringError, MeteringSchedule, Priced, ScheduleHistory, WorkDimension,
    WorkSample, route,
};

#[test]
fn work_dimension_names_round_trip_and_reject_unknown() {
    let all = [
        WorkDimension::RowsVisited,
        WorkDimension::BytesHashed,
        WorkDimension::FramesDecoded,
        WorkDimension::BytesRead,
        WorkDimension::BytesWritten,
    ];
    for dim in all {
        assert_eq!(WorkDimension::from_name(dim.name()), Some(dim));
    }
    assert_eq!(WorkDimension::from_name("cpu_cycles"), None);
    assert_eq!(WorkDimension::from_name(""), None);
}

#[test]
fn schedule_pricing_rounds_up_and_reports_errors_and_overflow() {
    let schedule = MeteringSchedule::new(1)
        .with_rate("kv", WorkDimension::BytesRead, 250)
        .with_rate("kv", WorkDimension::BytesWritten, 1_500)
        .with_rate("crypto", WorkDimension::BytesHashed, u64::MAX);

    assert_eq!(schedule.version(), 1);
    assert_eq!(schedule.rate("kv", WorkDimension::BytesRead), Some(250));
    assert_eq!(schedule.rate("kv", WorkDimension::RowsVisited), None);

    // Zero work prices to zero units.
    let zero_sample = WorkSample::new("kv", [(WorkDimension::BytesRead, 0)]);
    assert_eq!(
        schedule.price(&zero_sample),
        Ok(Priced {
            version: 1,
            units: HostUnits(0),
        })
    );

    // Sub-unit milli-units round up via ceiling division: 1 * 250 = 250 -> 1 unit; 4 * 250 = 1000 -> 1 unit; 5 * 250 = 1250 -> 2 units.
    let one_byte = WorkSample::new("kv", [(WorkDimension::BytesRead, 1)]);
    assert_eq!(
        schedule.price(&one_byte),
        Ok(Priced {
            version: 1,
            units: HostUnits(1),
        })
    );
    let four_bytes = WorkSample::new("kv", [(WorkDimension::BytesRead, 4)]);
    assert_eq!(
        schedule.price(&four_bytes),
        Ok(Priced {
            version: 1,
            units: HostUnits(1),
        })
    );
    let five_bytes = WorkSample::new("kv", [(WorkDimension::BytesRead, 5)]);
    assert_eq!(
        schedule.price(&five_bytes),
        Ok(Priced {
            version: 1,
            units: HostUnits(2),
        })
    );

    // Multi-dimension sum before ceiling: (2 * 250) + (1 * 1500) = 2000 -> 2 units.
    let mixed = WorkSample::new(
        "kv",
        [
            (WorkDimension::BytesRead, 2),
            (WorkDimension::BytesWritten, 1),
        ],
    );
    assert_eq!(
        schedule.price(&mixed),
        Ok(Priced {
            version: 1,
            units: HostUnits(2),
        })
    );

    // Unknown provider, unknown dimension, and overflow.
    let bad_provider = WorkSample::new("sql", [(WorkDimension::RowsVisited, 1)]);
    assert_eq!(
        schedule.price(&bad_provider),
        Err(MeteringError::UnknownProvider("sql".to_owned()))
    );

    let bad_dim = WorkSample::new("kv", [(WorkDimension::RowsVisited, 1)]);
    assert_eq!(
        schedule.price(&bad_dim),
        Err(MeteringError::UnknownDimension {
            provider: "kv".to_owned(),
            dimension: "rows_visited",
        })
    );

    let huge = WorkSample::new("crypto", [(WorkDimension::BytesHashed, u64::MAX)]);
    assert_eq!(schedule.price(&huge), Err(MeteringError::Overflow));
}

#[test]
fn schedule_toml_history_monotonicity_and_repricing() {
    let toml_v1 = r#"
version = 1

[providers.sql]
rows_visited = 500
bytes_read = 100
"#;
    let parsed_v1 = MeteringSchedule::from_toml(toml_v1);
    assert!(parsed_v1.is_ok());
    let Ok(v1) = parsed_v1 else {
        return;
    };

    let bad_toml = "version = \"not-a-number\"";
    assert!(matches!(
        MeteringSchedule::from_toml(bad_toml),
        Err(MeteringError::Schedule(_))
    ));

    let v2 = MeteringSchedule::new(2)
        .with_rate("sql", WorkDimension::RowsVisited, 1_000)
        .with_rate("sql", WorkDimension::BytesRead, 200);

    let mut history = ScheduleHistory::new();
    let sample = WorkSample::new("sql", [(WorkDimension::RowsVisited, 3)]);
    assert_eq!(history.current(), None);
    assert_eq!(
        history.price(&sample),
        Err(MeteringError::UnknownVersion(0))
    );

    assert_eq!(history.publish(v1), Ok(()));
    assert_eq!(
        history.publish(MeteringSchedule::new(1)),
        Err(MeteringError::VersionNotNewer { got: 1, last: 1 })
    );
    assert_eq!(
        history.publish(MeteringSchedule::new(0)),
        Err(MeteringError::VersionNotNewer { got: 0, last: 1 })
    );
    assert_eq!(history.publish(v2), Ok(()));

    assert_eq!(history.current().map(MeteringSchedule::version), Some(2));
    assert!(history.at(1).is_some());
    assert!(history.at(99).is_none());

    // Current pricing uses v2 (3 * 1000 = 3 units); repricing at v1 uses v1 (3 * 500 = 1500 -> 2 units).
    assert_eq!(
        history.price(&sample),
        Ok(Priced {
            version: 2,
            units: HostUnits(3),
        })
    );
    assert_eq!(
        history.reprice(1, &sample),
        Ok(Priced {
            version: 1,
            units: HostUnits(2),
        })
    );
    assert_eq!(
        history.reprice(7, &sample),
        Err(MeteringError::UnknownVersion(7))
    );
}

#[test]
fn calibration_detects_basis_point_drift_and_pricing_errors() {
    let schedule = MeteringSchedule::new(4)
        .with_rate("kv", WorkDimension::BytesRead, 1_000)
        .with_rate("kv", WorkDimension::BytesWritten, 2_000);

    let calibration = Calibration {
        tolerance_bps: 500, // 5%
        cases: vec![
            CalibrationCase {
                name: "exact-read".to_owned(),
                sample: WorkSample::new("kv", [(WorkDimension::BytesRead, 100)]),
                expected: HostUnits(100),
            },
            CalibrationCase {
                name: "within-five-percent".to_owned(),
                sample: WorkSample::new("kv", [(WorkDimension::BytesRead, 105)]),
                expected: HostUnits(100),
            },
            CalibrationCase {
                name: "outside-five-percent".to_owned(),
                sample: WorkSample::new("kv", [(WorkDimension::BytesRead, 106)]),
                expected: HostUnits(100),
            },
            CalibrationCase {
                name: "missing-provider".to_owned(),
                sample: WorkSample::new("blob", [(WorkDimension::BytesRead, 10)]),
                expected: HostUnits(10),
            },
        ],
    };

    let drifts = calibration.check(&schedule);
    assert_eq!(drifts.len(), 2);
    assert_eq!(drifts[0].name, "outside-five-percent");
    assert_eq!(drifts[0].expected, HostUnits(100));
    assert_eq!(drifts[0].actual, Ok(HostUnits(106)));
    assert_eq!(drifts[1].name, "missing-provider");
    assert_eq!(
        drifts[1].actual,
        Err(MeteringError::UnknownProvider("blob".to_owned()))
    );
}

#[test]
fn function_meter_enforces_tick_ceiling_burst_refill_backward_clock_and_routing() {
    let mut meter = FunctionMeter::new();
    let limits = MeterLimits {
        burst: 100,
        refill_per_tick: 20,
        tick_ceiling: 60,
    };
    meter.set("fn.guest", FunctionClass::Guest, limits, 10);
    meter.set("fn.provider", FunctionClass::Provider, limits, 10);
    meter.set("fn.compact", FunctionClass::Maintenance, limits, 10);

    // Unmetered function is refused with MeterRefusal::Unmetered.
    let unmetered = meter.charge(
        "fn.unknown",
        Priced {
            version: 1,
            units: HostUnits(5),
        },
        10,
    );
    assert_eq!(unmetered.refused, Some(MeterRefusal::Unmetered));
    assert_eq!(meter.available("fn.unknown", 10), None);

    // Spend 50 at tick 10: accepted, bucket drops 100 -> 50.
    let r1 = meter.charge(
        "fn.guest",
        Priced {
            version: 2,
            units: HostUnits(50),
        },
        10,
    );
    assert_eq!(r1.refused, None);
    assert_eq!(meter.available("fn.guest", 10), Some(50));

    // Another 15 at tick 10 hits tick_ceiling (50 + 15 = 65 > 60) even though bucket has 50.
    let r2 = meter.charge(
        "fn.guest",
        Priced {
            version: 2,
            units: HostUnits(15),
        },
        10,
    );
    assert_eq!(r2.refused, Some(MeterRefusal::TickCeiling));

    // Backward clock (tick 8 < 10) refills nothing and stays at tick 10's spent_this_tick.
    let r3 = meter.charge(
        "fn.guest",
        Priced {
            version: 2,
            units: HostUnits(15),
        },
        8,
    );
    assert_eq!(r3.tick, 10);
    assert_eq!(r3.refused, Some(MeterRefusal::TickCeiling));

    // Advance to tick 11: bucket refills 50 + 20 = 70, spent_this_tick resets.
    assert_eq!(meter.available("fn.guest", 11), Some(70));
    let r4 = meter.charge(
        "fn.guest",
        Priced {
            version: 2,
            units: HostUnits(60),
        },
        11,
    );
    assert_eq!(r4.refused, None);
    assert_eq!(meter.available("fn.guest", 11), Some(10));

    // Advance to tick 12: bucket refills 10 + 20 = 30. Asking for 40 fits tick_ceiling (60) but fails Burst.
    let r5 = meter.charge(
        "fn.guest",
        Priced {
            version: 2,
            units: HostUnits(40),
        },
        12,
    );
    assert_eq!(r5.refused, Some(MeterRefusal::Burst));

    // Refill caps at burst (100) even after many ticks.
    assert_eq!(meter.available("fn.guest", 100), Some(100));

    let rp = meter.charge(
        "fn.provider",
        Priced {
            version: 2,
            units: HostUnits(10),
        },
        10,
    );
    let rm = meter.charge(
        "fn.compact",
        Priced {
            version: 2,
            units: HostUnits(10),
        },
        10,
    );

    let routed = route(vec![r1.clone(), rp, rm, r4.clone()]);
    assert_eq!(routed.get(&FunctionClass::Guest).map(Vec::len), Some(2));
    assert_eq!(routed.get(&FunctionClass::Provider).map(Vec::len), Some(1));
    assert_eq!(
        routed.get(&FunctionClass::Maintenance).map(Vec::len),
        Some(1)
    );
    if let Some(guest_sink) = routed.get(&FunctionClass::Guest) {
        assert_eq!(guest_sink[0], r1);
        assert_eq!(guest_sink[1], r4);
    }
}
