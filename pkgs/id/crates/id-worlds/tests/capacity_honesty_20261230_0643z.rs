//! Integration tests for `id_worlds::capacity_honesty` unavailability gaps,
//! burst handling, trend/ETA forecasting, and operator report ordering (Refs #23054).

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};

const DAY: u64 = 86_400;
const NOW: u64 = 1_800_000_000;

#[test]
fn forecast_reports_unavailability_for_zero_cap_empty_window_and_stale_samples() {
    let thresholds = HonestyThresholds::default();

    let no_cap = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: NOW,
                value: 10,
            }],
        },
        NOW,
        &thresholds,
    );
    assert!(!no_cap.is_available());
    assert_eq!(no_cap.level(), None);
    assert_eq!(no_cap.measured(), None);
    assert_eq!(
        no_cap.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoCap,
            measured_at_unix: None,
        }
    );

    let no_samples = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 1_000,
            samples: vec![
                CapacitySample {
                    at_unix: NOW + 10,
                    value: 500,
                },
                CapacitySample {
                    at_unix: NOW - thresholds.window_secs - 1,
                    value: 400,
                },
            ],
        },
        NOW,
        &thresholds,
    );
    assert_eq!(
        no_samples.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoSamples,
            measured_at_unix: None,
        }
    );

    let stale_ts = NOW - thresholds.stale_after_secs - 1;
    let stale = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 500,
            samples: vec![CapacitySample {
                at_unix: stale_ts,
                value: 200,
            }],
        },
        NOW,
        &thresholds,
    );
    assert_eq!(
        stale.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::Stale,
            measured_at_unix: Some(stale_ts),
        }
    );
}

#[test]
fn forecast_takes_highest_burst_at_newest_timestamp_and_ignores_future_skew() {
    let thresholds = HonestyThresholds::default();
    let result = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1_000,
            samples: vec![
                CapacitySample {
                    at_unix: NOW,
                    value: 250,
                },
                CapacitySample {
                    at_unix: NOW,
                    value: 800,
                },
                CapacitySample {
                    at_unix: NOW,
                    value: 400,
                },
                CapacitySample {
                    at_unix: NOW + 60,
                    value: 999,
                },
            ],
        },
        NOW,
        &thresholds,
    );

    assert!(result.is_available());
    assert_eq!(result.level(), Some(CapacityLevel::Watch));
    let Some(measured) = result.measured() else {
        assert!(result.is_available());
        return;
    };
    assert_eq!(measured.current, 800);
    assert_eq!(measured.remaining, 200);
    assert_eq!(measured.used_permille, 800);
    assert_eq!(measured.measured_at_unix, NOW);
    assert_eq!(measured.level, CapacityLevel::Watch);
    assert!(measured.reasons.contains(&LevelReason::UsedAboveWatch));
}

#[test]
fn forecast_marks_at_cap_with_zero_remaining_and_zero_eta() {
    let thresholds = HonestyThresholds::default();
    for observed in [1_000, 1_250] {
        let result = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 1_000,
                samples: vec![CapacitySample {
                    at_unix: NOW,
                    value: observed,
                }],
            },
            NOW,
            &thresholds,
        );
        assert_eq!(result.level(), Some(CapacityLevel::AtCap));
        assert!(CapacityLevel::AtCap.requires_attention());
        assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");
        let Some(measured) = result.measured() else {
            assert!(result.is_available());
            return;
        };
        assert_eq!(measured.remaining, 0);
        assert_eq!(measured.eta_secs, Some(0));
        assert_eq!(measured.reasons, vec![LevelReason::AtCap]);
    }
}

#[test]
fn forecast_classifies_rising_flat_and_falling_trends_and_eta_horizons() {
    let thresholds = HonestyThresholds::default();

    let rising = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1_000,
            samples: vec![
                CapacitySample {
                    at_unix: NOW - 3 * DAY,
                    value: 100,
                },
                CapacitySample {
                    at_unix: NOW,
                    value: 400,
                },
            ],
        },
        NOW,
        &thresholds,
    );
    let Some(rising_m) = rising.measured() else {
        assert!(rising.is_available());
        return;
    };
    assert_eq!(rising_m.trend, Some(Trend::Rising { per_day: 100 }));
    assert!(rising_m.eta_secs.is_some());
    assert_eq!(rising_m.level, CapacityLevel::Warn);
    assert!(
        rising_m
            .reasons
            .contains(&LevelReason::EtaWithinWarnHorizon)
    );

    let flat = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1_000,
            samples: vec![
                CapacitySample {
                    at_unix: NOW - 2 * DAY,
                    value: 200,
                },
                CapacitySample {
                    at_unix: NOW,
                    value: 200,
                },
            ],
        },
        NOW,
        &thresholds,
    );
    let Some(flat_m) = flat.measured() else {
        assert!(flat.is_available());
        return;
    };
    assert_eq!(flat_m.trend, Some(Trend::Flat));
    assert_eq!(flat_m.eta_secs, None);
    assert_eq!(flat_m.level, CapacityLevel::Ok);
    assert!(!flat_m.level.requires_attention());

    let falling = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1_000,
            samples: vec![
                CapacitySample {
                    at_unix: NOW - 2 * DAY,
                    value: 500,
                },
                CapacitySample {
                    at_unix: NOW,
                    value: 300,
                },
            ],
        },
        NOW,
        &thresholds,
    );
    let Some(falling_m) = falling.measured() else {
        assert!(falling.is_available());
        return;
    };
    assert_eq!(falling_m.trend, Some(Trend::Falling { per_day: 100 }));
    assert_eq!(falling_m.eta_secs, None);
    assert_eq!(falling_m.level, CapacityLevel::Ok);
}

#[test]
fn capacity_report_sorts_dimensions_surfaces_most_urgent_and_tracks_gaps() {
    let thresholds = HonestyThresholds::default();
    let curves = vec![
        CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 1_000,
            samples: vec![CapacitySample {
                at_unix: NOW,
                value: 750,
            }],
        },
        CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 1_000,
            samples: vec![CapacitySample {
                at_unix: NOW - thresholds.stale_after_secs - 10,
                value: 100,
            }],
        },
        CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 1_000,
            samples: vec![CapacitySample {
                at_unix: NOW,
                value: 920,
            }],
        },
    ];

    let report = capacity_report(&curves, NOW, &thresholds);
    assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
    assert_eq!(report.generated_at_unix, NOW);
    assert_eq!(report.dimensions.len(), 3);
    assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
    assert_eq!(
        report.dimensions[1].dimension,
        CapacityDimension::StorageBytes
    );
    assert_eq!(report.dimensions[2].dimension, CapacityDimension::FanOut);

    assert!(report.has_unavailable());
    assert_eq!(report.unavailable().count(), 1);
    assert_eq!(report.highest_level(), Some(CapacityLevel::Warn));
    assert_eq!(
        report.most_urgent().map(|entry| entry.dimension),
        Some(CapacityDimension::Members)
    );
    assert_eq!(
        report
            .dimension(CapacityDimension::FanOut)
            .and_then(id_worlds::capacity_honesty::DimensionForecast::level),
        Some(CapacityLevel::Watch)
    );
}
