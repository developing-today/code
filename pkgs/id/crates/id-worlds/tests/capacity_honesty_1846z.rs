#![allow(missing_docs)]

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};

const DAY: u64 = 86_400;

#[test]
fn unavailable_for_zero_cap_empty_window_future_only_and_stale_samples() {
    let thresholds = HonestyThresholds::default();
    let now = 1_700_000_000;

    let no_cap = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: now,
                value: 10,
            }],
        },
        now,
        &thresholds,
    );
    assert_eq!(
        no_cap.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoCap,
            measured_at_unix: None,
        }
    );
    assert!(no_cap.level().is_none());
    assert!(!no_cap.is_available());
    assert!(no_cap.measured().is_none());

    // Only samples outside the window or in the future -> NoSamples.
    let no_samples = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 10_000,
            samples: vec![
                CapacitySample {
                    at_unix: now - thresholds.window_secs - 1,
                    value: 500,
                },
                CapacitySample {
                    at_unix: now + 60,
                    value: 600,
                },
            ],
        },
        now,
        &thresholds,
    );
    assert_eq!(
        no_samples.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoSamples,
            measured_at_unix: None,
        }
    );

    // Newest sample older than stale_after_secs -> Stale with measured_at_unix preserved.
    let stale_at = now - thresholds.stale_after_secs - 1;
    let stale = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 500,
            samples: vec![CapacitySample {
                at_unix: stale_at,
                value: 100,
            }],
        },
        now,
        &thresholds,
    );
    assert_eq!(
        stale.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::Stale,
            measured_at_unix: Some(stale_at),
        }
    );
}

#[test]
fn single_sample_burst_and_over_cap_reporting() {
    let thresholds = HonestyThresholds::default();
    let now = 1_700_000_000;

    let single = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 100,
            samples: vec![CapacitySample {
                at_unix: now - 10,
                value: 25,
            }],
        },
        now,
        &thresholds,
    );
    assert!(single.is_available());
    let Some(measured) = single.measured() else {
        assert!(single.is_available());
        return;
    };
    assert_eq!(measured.current, 25);
    assert_eq!(measured.remaining, 75);
    assert_eq!(measured.used_permille, 250);
    assert_eq!(measured.samples_used, 1);
    assert_eq!(measured.trend, None);
    assert_eq!(measured.eta_secs, None);
    assert_eq!(measured.level, CapacityLevel::Ok);
    assert!(!measured.level.requires_attention());
    assert!(measured.reasons.is_empty());

    // Multiple readings at the newest timestamp preserve the burst maximum.
    let burst = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 100,
            samples: vec![
                CapacitySample {
                    at_unix: now,
                    value: 40,
                },
                CapacitySample {
                    at_unix: now,
                    value: 120,
                },
                CapacitySample {
                    at_unix: now,
                    value: 60,
                },
            ],
        },
        now,
        &thresholds,
    );
    let Some(over) = burst.measured() else {
        assert!(burst.is_available());
        return;
    };
    assert_eq!(over.current, 120);
    assert_eq!(over.remaining, 0);
    assert_eq!(over.used_permille, 1200);
    assert_eq!(over.eta_secs, Some(0));
    assert_eq!(over.level, CapacityLevel::AtCap);
    assert!(over.level.requires_attention());
    assert_eq!(over.reasons, vec![LevelReason::AtCap]);
}

#[test]
fn rising_flat_and_falling_trends_classify_horizons_and_reasons() {
    let thresholds = HonestyThresholds::default();
    let now = 1_700_000_000;

    // Growing 100/day toward cap 1000: at 910 (91% used, ~0.9 days left) -> Warn with both reasons.
    let rising = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 1000,
            samples: vec![
                CapacitySample {
                    at_unix: now - 2 * DAY,
                    value: 710,
                },
                CapacitySample {
                    at_unix: now - DAY,
                    value: 810,
                },
                CapacitySample {
                    at_unix: now,
                    value: 910,
                },
            ],
        },
        now,
        &thresholds,
    );
    let Some(m) = rising.measured() else {
        assert!(rising.is_available());
        return;
    };
    assert_eq!(m.level, CapacityLevel::Warn);
    assert_eq!(m.samples_used, 3);
    assert!(matches!(m.trend, Some(Trend::Rising { per_day }) if per_day >= 99));
    assert!(
        m.eta_secs
            .is_some_and(|eta| eta <= thresholds.warn_horizon_secs)
    );
    assert!(m.reasons.contains(&LevelReason::UsedAboveWarn));
    assert!(m.reasons.contains(&LevelReason::EtaWithinWarnHorizon));

    // Falling curve has no ETA and stays Ok below watch share.
    let falling = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1000,
            samples: vec![
                CapacitySample {
                    at_unix: now - 2 * DAY,
                    value: 400,
                },
                CapacitySample {
                    at_unix: now,
                    value: 200,
                },
            ],
        },
        now,
        &thresholds,
    );
    let Some(f) = falling.measured() else {
        assert!(falling.is_available());
        return;
    };
    assert!(matches!(f.trend, Some(Trend::Falling { per_day }) if per_day >= 99));
    assert_eq!(f.eta_secs, None);
    assert_eq!(f.level, CapacityLevel::Ok);

    // Flat curve yields Trend::Flat and no ETA.
    let flat = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 1000,
            samples: vec![
                CapacitySample {
                    at_unix: now - DAY,
                    value: 750,
                },
                CapacitySample {
                    at_unix: now,
                    value: 750,
                },
            ],
        },
        now,
        &thresholds,
    );
    let Some(fl) = flat.measured() else {
        assert!(flat.is_available());
        return;
    };
    assert_eq!(fl.trend, Some(Trend::Flat));
    assert_eq!(fl.eta_secs, None);
    assert_eq!(fl.level, CapacityLevel::Watch);
    assert_eq!(fl.reasons, vec![LevelReason::UsedAboveWatch]);
}

#[test]
fn capacity_report_sorts_dimensions_and_surfaces_urgency_and_gaps() {
    let thresholds = HonestyThresholds::default();
    let now = 1_700_000_000;

    let report = capacity_report(
        &[
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: 100,
                samples: vec![],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: 95,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: 20,
                }],
            },
        ],
        now,
        &thresholds,
    );

    assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
    assert_eq!(report.generated_at_unix, now);
    let order: Vec<CapacityDimension> = report.dimensions.iter().map(|d| d.dimension).collect();
    assert_eq!(
        order,
        vec![
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ]
    );
    assert_eq!(report.highest_level(), Some(CapacityLevel::Warn));
    assert_eq!(
        report.most_urgent().map(|d| d.dimension),
        Some(CapacityDimension::StorageBytes)
    );
    assert!(report.has_unavailable());
    assert_eq!(report.unavailable().count(), 1);
    assert!(report.dimension(CapacityDimension::Members).is_some());

    assert_eq!(CapacityDimension::Members.as_str(), "members");
    assert_eq!(CapacityDimension::StorageBytes.as_str(), "storage_bytes");
    assert_eq!(CapacityDimension::FanOut.as_str(), "fan_out");
    assert_eq!(CapacityLevel::Ok.as_str(), "ok");
    assert_eq!(CapacityLevel::Watch.as_str(), "watch");
    assert_eq!(CapacityLevel::Warn.as_str(), "warn");
    assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");
}
