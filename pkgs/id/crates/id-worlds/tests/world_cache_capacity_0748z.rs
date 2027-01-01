//! Cloud capacity forecasting and observability integration tests for
//! `id_worlds::capacity_honesty` covering rising/flat/at-cap curves,
//! unavailable reasons (`NoCap`, `NoSamples`, `Stale`), and report urgency
//! ranking across `Members`, `StorageBytes`, and `FanOut`.
//!
//! Refs #4408.
//!
//! ## ABI.md Boundary Note
//! Cloud capacity forecasting integration tests in `id-worlds` exercise Rust `capacity_honesty` logic only and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `3e085b864d676c8e4fef87a3905f38c7b256ea49` (Refs #20792, Refs #20785).

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, Trend, UnavailableReason, capacity_report, forecast,
};

#[test]
fn forecast_detects_rising_eta_at_cap_and_flat_curves() {
    let thresholds = HonestyThresholds::default();
    let day = 86_400_u64;
    let now = 10 * day;

    let rising = CapacityCurve {
        dimension: CapacityDimension::StorageBytes,
        cap: 10_000,
        samples: vec![
            CapacitySample {
                at_unix: 8 * day,
                value: 7_000,
            },
            CapacitySample {
                at_unix: 9 * day,
                value: 8_000,
            },
            CapacitySample {
                at_unix: 10 * day,
                value: 9_000,
            },
        ],
    };
    let rising_fc = forecast(&rising, now, &thresholds);
    assert!(rising_fc.is_available());
    assert_eq!(rising_fc.dimension.as_str(), "storage_bytes");
    assert!(
        rising_fc
            .level()
            .is_some_and(CapacityLevel::requires_attention)
    );
    assert!(rising_fc.measured().is_some_and(|m| {
        m.current == 9_000
            && m.remaining == 1_000
            && m.used_permille == 900
            && matches!(m.trend, Some(Trend::Rising { per_day }) if per_day > 0)
            && m.eta_secs.is_some()
    }));

    let at_cap = CapacityCurve {
        dimension: CapacityDimension::FanOut,
        cap: 500,
        samples: vec![CapacitySample {
            at_unix: now,
            value: 520,
        }],
    };
    let cap_fc = forecast(&at_cap, now, &thresholds);
    assert_eq!(cap_fc.level(), Some(CapacityLevel::AtCap));
    assert!(cap_fc.measured().is_some_and(|m| m.remaining == 0));

    let flat = CapacityCurve {
        dimension: CapacityDimension::Members,
        cap: 1_000,
        samples: vec![
            CapacitySample {
                at_unix: 9 * day,
                value: 100,
            },
            CapacitySample {
                at_unix: 10 * day,
                value: 100,
            },
        ],
    };
    let flat_fc = forecast(&flat, now, &thresholds);
    assert_eq!(flat_fc.level(), Some(CapacityLevel::Ok));
    assert!(
        flat_fc
            .measured()
            .is_some_and(|m| { m.trend == Some(Trend::Flat) && m.eta_secs.is_none() })
    );
}

#[test]
fn unavailable_dimensions_report_reason_and_report_ranks_most_urgent() {
    let thresholds = HonestyThresholds::default();
    let now = 1_000_000_u64;

    let no_cap = CapacityCurve {
        dimension: CapacityDimension::Members,
        cap: 0,
        samples: vec![CapacitySample {
            at_unix: now,
            value: 42,
        }],
    };
    assert!(matches!(
        forecast(&no_cap, now, &thresholds).status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoCap,
            ..
        }
    ));

    let no_samples = CapacityCurve {
        dimension: CapacityDimension::StorageBytes,
        cap: 4_096,
        samples: Vec::new(),
    };
    assert!(matches!(
        forecast(&no_samples, now, &thresholds).status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoSamples,
            measured_at_unix: None,
        }
    ));

    let stale = CapacityCurve {
        dimension: CapacityDimension::FanOut,
        cap: 100,
        samples: vec![CapacitySample {
            at_unix: now - thresholds.stale_after_secs - 10,
            value: 50,
        }],
    };
    let stale_fc = forecast(&stale, now, &thresholds);
    assert!(!stale_fc.is_available());
    assert!(matches!(
        stale_fc.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::Stale,
            measured_at_unix: Some(_),
        }
    ));

    let healthy = CapacityCurve {
        dimension: CapacityDimension::Members,
        cap: 1_000,
        samples: vec![CapacitySample {
            at_unix: now,
            value: 50,
        }],
    };
    let saturated = CapacityCurve {
        dimension: CapacityDimension::FanOut,
        cap: 100,
        samples: vec![CapacitySample {
            at_unix: now,
            value: 100,
        }],
    };
    let report = capacity_report(&[saturated, no_samples, healthy], now, &thresholds);
    assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
    assert_eq!(report.generated_at_unix, now);
    assert!(report.has_unavailable());
    assert_eq!(report.unavailable().count(), 1);
    assert_eq!(report.highest_level(), Some(CapacityLevel::AtCap));
    assert_eq!(
        report.most_urgent().map(|d| d.dimension),
        Some(CapacityDimension::FanOut)
    );
    assert!(report.dimension(CapacityDimension::Members).is_some());
}
