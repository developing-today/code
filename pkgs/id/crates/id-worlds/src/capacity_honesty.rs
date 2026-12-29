//! Capacity honesty for operators (#23054, IDEA-0521).
//!
//! A host has caps: members it will admit, bytes it will store, the
//! fan-out it will carry. Today a world finds a cap when something is
//! refused. This module turns measured usage curves into a report an
//! operator can read *before* that: for each dimension, how far the
//! world is from its cap, which way the curve is moving, and, when it
//! is rising, how long until it meets the cap at the measured rate.
//!
//! The report is pure. Callers pass the cap and the samples they
//! measured ([`CapacityCurve`]); nothing here reads a store or a clock.
//! Three rules keep it honest:
//!
//! - **Measured, never assumed.** A dimension with no sample in the
//!   window, or whose newest sample is older than
//!   [`HonestyThresholds::stale_after_secs`], is reported as
//!   [`ForecastStatus::Unavailable`] with the reason, never as zero
//!   usage and never with an old number shown as current.
//! - **A forecast says what it rests on.** The trend is a least-squares
//!   line through the samples in the window, and the report carries how
//!   many samples it used. With one sample there is no trend and no
//!   time-to-cap, only the distance.
//! - **Every alert names its reason.** A level above
//!   [`CapacityLevel::Ok`] lists the [`LevelReason`]s that raised it:
//!   the share of the cap already used, the time left at the measured
//!   rate, or both.
//!
//! Over-cap usage is reported as measured: `used_permille` may exceed
//! 1000 and `remaining` is then zero.

use serde::Serialize;

/// The report's schema name.
pub const CAPACITY_REPORT_SCHEMA: &str = "id.capacity-honesty/v1";

const SECONDS_PER_DAY: u64 = 86_400;

/// A capped quantity a host reports on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapacityDimension {
    /// Members admitted to the world.
    Members,
    /// Bytes stored for the world.
    StorageBytes,
    /// Concurrent fan-out: sessions or streams one event reaches.
    FanOut,
}

impl CapacityDimension {
    /// The dimension's name as the report spells it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Members => "members",
            Self::StorageBytes => "storage_bytes",
            Self::FanOut => "fan_out",
        }
    }
}

/// One measurement: the value seen at an instant (unix seconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CapacitySample {
    /// When it was measured, in unix seconds.
    pub at_unix: u64,
    /// What was measured.
    pub value: u64,
}

/// A dimension's cap and the samples measured against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapacityCurve {
    /// The dimension.
    pub dimension: CapacityDimension,
    /// The cap; zero means the host states no cap for it.
    pub cap: u64,
    /// The measurements, in any order.
    pub samples: Vec<CapacitySample>,
}

/// When a dimension is worth an operator's attention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HonestyThresholds {
    /// Share of the cap used, in thousandths, at which to watch.
    pub watch_permille: u32,
    /// Share of the cap used, in thousandths, at which to warn.
    pub warn_permille: u32,
    /// Warn when the cap is this many seconds away at the measured rate.
    pub warn_horizon_secs: u64,
    /// Watch when the cap is this many seconds away at the measured rate.
    pub watch_horizon_secs: u64,
    /// Only samples this many seconds before the report count.
    pub window_secs: u64,
    /// A newest sample older than this is stale, and the dimension is
    /// reported unavailable rather than shown as current.
    pub stale_after_secs: u64,
}

impl Default for HonestyThresholds {
    /// Watch at 70 % or 30 days out, warn at 90 % or 7 days out, over a
    /// 30-day window, with samples stale after one hour.
    fn default() -> Self {
        Self {
            watch_permille: 700,
            warn_permille: 900,
            warn_horizon_secs: 7 * SECONDS_PER_DAY,
            watch_horizon_secs: 30 * SECONDS_PER_DAY,
            window_secs: 30 * SECONDS_PER_DAY,
            stale_after_secs: 3_600,
        }
    }
}

/// How urgent a dimension is, from least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapacityLevel {
    /// Nothing to report.
    Ok,
    /// Worth watching.
    Watch,
    /// Act before the cap is met.
    Warn,
    /// The cap is met or exceeded: refusals happen now.
    AtCap,
}

impl CapacityLevel {
    /// The level's stable wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Watch => "watch",
            Self::Warn => "warn",
            Self::AtCap => "at_cap",
        }
    }

    /// Whether this level warrants operator attention (`Watch`, `Warn`, or `AtCap`).
    #[must_use]
    pub const fn requires_attention(self) -> bool {
        !matches!(self, Self::Ok)
    }
}

/// Why a dimension's level was raised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelReason {
    /// Usage has met the cap.
    AtCap,
    /// Usage is at or above the warn share.
    UsedAboveWarn,
    /// Usage is at or above the watch share.
    UsedAboveWatch,
    /// At the measured rate the cap is within the warn horizon.
    EtaWithinWarnHorizon,
    /// At the measured rate the cap is within the watch horizon.
    EtaWithinWatchHorizon,
}

impl LevelReason {
    const fn level(self) -> CapacityLevel {
        match self {
            Self::AtCap => CapacityLevel::AtCap,
            Self::UsedAboveWarn | Self::EtaWithinWarnHorizon => CapacityLevel::Warn,
            Self::UsedAboveWatch | Self::EtaWithinWatchHorizon => CapacityLevel::Watch,
        }
    }
}

/// Which way the measured curve moves, per day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Trend {
    /// Growing by about this much per day.
    Rising {
        /// Units per day, rounded down.
        per_day: u64,
    },
    /// Not moving.
    Flat,
    /// Shrinking by about this much per day.
    Falling {
        /// Units per day, rounded down.
        per_day: u64,
    },
}

/// Why a dimension has no forecast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableReason {
    /// The host states no cap for this dimension.
    NoCap,
    /// No sample falls in the window.
    NoSamples,
    /// The newest sample is older than the staleness limit.
    Stale,
}

/// A dimension's measured distance to its cap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MeasuredForecast {
    /// The newest measured value.
    pub current: u64,
    /// How far below the cap that is; zero at or over the cap.
    pub remaining: u64,
    /// `current` as thousandths of the cap; above 1000 when over it.
    pub used_permille: u32,
    /// When the newest value was measured.
    pub measured_at_unix: u64,
    /// How many distinct timestamp/value samples the trend rests on.
    pub samples_used: usize,
    /// The trend; `None` when fewer than two instants were measured.
    pub trend: Option<Trend>,
    /// Seconds until the cap at the measured rate: zero at or over the
    /// cap, `None` when the curve is not rising or has no trend.
    pub eta_secs: Option<u64>,
    /// How urgent the dimension is.
    pub level: CapacityLevel,
    /// Why the level is above [`CapacityLevel::Ok`], most urgent first.
    pub reasons: Vec<LevelReason>,
}

/// A dimension's forecast, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ForecastStatus {
    /// The dimension was measured.
    Measured(MeasuredForecast),
    /// The dimension could not be reported.
    Unavailable {
        /// Why.
        reason: UnavailableReason,
        /// The newest sample's time, when one exists but is stale.
        measured_at_unix: Option<u64>,
    },
}

/// One dimension of the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DimensionForecast {
    /// The dimension.
    pub dimension: CapacityDimension,
    /// Its cap.
    pub cap: u64,
    /// The forecast.
    #[serde(flatten)]
    pub status: ForecastStatus,
}

impl DimensionForecast {
    /// The level, when the dimension was measured.
    #[must_use]
    pub const fn level(&self) -> Option<CapacityLevel> {
        match &self.status {
            ForecastStatus::Measured(measured) => Some(measured.level),
            ForecastStatus::Unavailable { .. } => None,
        }
    }

    /// Whether this dimension produced a measured forecast rather than an unavailability gap.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self.status, ForecastStatus::Measured(_))
    }

    /// Borrow the measured forecast details when available.
    #[must_use]
    pub const fn measured(&self) -> Option<&MeasuredForecast> {
        match &self.status {
            ForecastStatus::Measured(measured) => Some(measured),
            ForecastStatus::Unavailable { .. } => None,
        }
    }
}

/// The operator's capacity report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CapacityReport {
    /// [`CAPACITY_REPORT_SCHEMA`].
    pub schema: &'static str,
    /// When the report was made, in unix seconds.
    pub generated_at_unix: u64,
    /// The thresholds it applied.
    pub thresholds: HonestyThresholds,
    /// One entry per curve, in dimension order.
    pub dimensions: Vec<DimensionForecast>,
}

impl CapacityReport {
    /// The most urgent measured dimension, if any was measured. Ties go
    /// to the first in dimension order.
    #[must_use]
    pub fn most_urgent(&self) -> Option<&DimensionForecast> {
        let mut best: Option<&DimensionForecast> = None;
        for dimension in &self.dimensions {
            let Some(level) = dimension.level() else {
                continue;
            };
            if best
                .and_then(DimensionForecast::level)
                .is_none_or(|best| level > best)
            {
                best = Some(dimension);
            }
        }
        best
    }

    /// The dimensions that could not be reported. An operator reads
    /// these as gaps in what the host can see, not as safe.
    pub fn unavailable(&self) -> impl Iterator<Item = &DimensionForecast> {
        self.dimensions
            .iter()
            .filter(|dimension| dimension.level().is_none())
    }

    /// Highest urgency level across all measured dimensions, if any.
    #[must_use]
    pub fn highest_level(&self) -> Option<CapacityLevel> {
        self.most_urgent().and_then(DimensionForecast::level)
    }

    /// Whether any dimension in this report could not be measured.
    #[must_use]
    pub fn has_unavailable(&self) -> bool {
        self.unavailable().next().is_some()
    }

    /// Look up one dimension's forecast by [`CapacityDimension`].
    #[must_use]
    pub fn dimension(&self, dimension: CapacityDimension) -> Option<&DimensionForecast> {
        self.dimensions
            .iter()
            .find(|entry| entry.dimension == dimension)
    }
}

/// Forecast every curve at `now` (unix seconds).
#[must_use]
pub fn capacity_report(
    curves: &[CapacityCurve],
    now: u64,
    thresholds: &HonestyThresholds,
) -> CapacityReport {
    let mut dimensions: Vec<DimensionForecast> = curves
        .iter()
        .map(|curve| forecast(curve, now, thresholds))
        .collect();
    dimensions.sort_by_key(|forecast| forecast.dimension);
    CapacityReport {
        schema: CAPACITY_REPORT_SCHEMA,
        generated_at_unix: now,
        thresholds: *thresholds,
        dimensions,
    }
}

/// Forecast one curve at `now` (unix seconds).
///
/// Samples after `now` (clock skew) and before the window are ignored.
/// Exact timestamp/value repeats are one observation for trend fitting;
/// distinct values at a shared timestamp remain distinct observations.
/// Several samples at the newest instant are read as one: the largest
/// value is taken as current, so a burst is never hidden by a lower
/// reading at the same second.
#[must_use]
pub fn forecast(
    curve: &CapacityCurve,
    now: u64,
    thresholds: &HonestyThresholds,
) -> DimensionForecast {
    let unavailable = |reason, measured_at_unix| DimensionForecast {
        dimension: curve.dimension,
        cap: curve.cap,
        status: ForecastStatus::Unavailable {
            reason,
            measured_at_unix,
        },
    };
    if curve.cap == 0 {
        return unavailable(UnavailableReason::NoCap, None);
    }
    let window_start = now.saturating_sub(thresholds.window_secs);
    let mut samples: Vec<CapacitySample> = curve
        .samples
        .iter()
        .filter(|sample| sample.at_unix <= now && sample.at_unix >= window_start)
        .copied()
        .collect();
    samples.sort_by_key(|sample| (sample.at_unix, sample.value));
    samples.dedup();
    let Some(latest) = samples.last().copied() else {
        return unavailable(UnavailableReason::NoSamples, None);
    };
    if now.saturating_sub(latest.at_unix) > thresholds.stale_after_secs {
        return unavailable(UnavailableReason::Stale, Some(latest.at_unix));
    }

    let current = latest.value;
    let remaining = curve.cap.saturating_sub(current);
    let used_permille =
        u32::try_from(u128::from(current) * 1000 / u128::from(curve.cap)).unwrap_or(u32::MAX);
    let slope = least_squares_slope(&samples);
    let trend = slope.map(|(numerator, denominator)| trend_of(numerator, denominator));
    let eta_secs = if current >= curve.cap {
        Some(0)
    } else {
        slope.and_then(|(numerator, denominator)| eta(remaining, numerator, denominator))
    };

    let mut reasons = Vec::new();
    if current >= curve.cap {
        reasons.push(LevelReason::AtCap);
    } else {
        if used_permille >= thresholds.warn_permille {
            reasons.push(LevelReason::UsedAboveWarn);
        } else if used_permille >= thresholds.watch_permille {
            reasons.push(LevelReason::UsedAboveWatch);
        }
        if let Some(eta) = eta_secs {
            if eta <= thresholds.warn_horizon_secs {
                reasons.push(LevelReason::EtaWithinWarnHorizon);
            } else if eta <= thresholds.watch_horizon_secs {
                reasons.push(LevelReason::EtaWithinWatchHorizon);
            }
        }
    }
    reasons.sort_by_key(|reason| (std::cmp::Reverse(reason.level()), *reason));
    let level = reasons
        .iter()
        .map(|reason| reason.level())
        .max()
        .unwrap_or(CapacityLevel::Ok);

    DimensionForecast {
        dimension: curve.dimension,
        cap: curve.cap,
        status: ForecastStatus::Measured(MeasuredForecast {
            current,
            remaining,
            used_permille,
            measured_at_unix: latest.at_unix,
            samples_used: samples.len(),
            trend,
            eta_secs,
            level,
            reasons,
        }),
    }
}

/// The least-squares slope of `samples` (value per second) as a
/// fraction `(numerator, denominator)` with a positive denominator, or
/// `None` when every sample shares one instant or the sums overflow.
/// Times are taken relative to the first sample to keep the sums small.
fn least_squares_slope(samples: &[CapacitySample]) -> Option<(i128, i128)> {
    let first = samples.first()?.at_unix;
    let count = i128::try_from(samples.len()).ok()?;
    let (mut sum_t, mut sum_v, mut sum_tt, mut sum_tv) = (0_i128, 0_i128, 0_i128, 0_i128);
    for sample in samples {
        let t = i128::from(sample.at_unix.saturating_sub(first));
        let v = i128::from(sample.value);
        sum_t = sum_t.checked_add(t)?;
        sum_v = sum_v.checked_add(v)?;
        sum_tt = sum_tt.checked_add(t.checked_mul(t)?)?;
        sum_tv = sum_tv.checked_add(t.checked_mul(v)?)?;
    }
    let denominator = count
        .checked_mul(sum_tt)?
        .checked_sub(sum_t.checked_mul(sum_t)?)?;
    if denominator <= 0 {
        return None;
    }
    let numerator = count
        .checked_mul(sum_tv)?
        .checked_sub(sum_t.checked_mul(sum_v)?)?;
    Some((numerator, denominator))
}

fn trend_of(numerator: i128, denominator: i128) -> Trend {
    let per_day = |magnitude: i128| {
        magnitude
            .checked_mul(i128::from(SECONDS_PER_DAY))
            .map_or(u64::MAX, |scaled| {
                u64::try_from(scaled / denominator).unwrap_or(u64::MAX)
            })
    };
    match numerator.signum() {
        1 => Trend::Rising {
            per_day: per_day(numerator),
        },
        -1 => Trend::Falling {
            per_day: per_day(numerator.saturating_neg()),
        },
        _ => Trend::Flat,
    }
}

/// Seconds until `remaining` is used up at `numerator / denominator`
/// per second, rounded up; `None` unless the slope is positive.
fn eta(remaining: u64, numerator: i128, denominator: i128) -> Option<u64> {
    if numerator <= 0 {
        return None;
    }
    // Least squares yields an unreduced fraction. Cancel common factors
    // before scaling the remaining units so those factors cannot create
    // a spurious overflow for an otherwise representable ETA.
    let (mut gcd, mut remainder) = (numerator, denominator);
    while remainder != 0 {
        (gcd, remainder) = (remainder, gcd % remainder);
    }
    let numerator = numerator / gcd;
    let denominator = denominator / gcd;
    let scaled = i128::from(remaining).checked_mul(denominator)?;
    let seconds = (scaled / numerator).saturating_add(i128::from(scaled % numerator != 0));
    Some(u64::try_from(seconds).unwrap_or(u64::MAX))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = SECONDS_PER_DAY;

    fn curve(dimension: CapacityDimension, cap: u64, points: &[(u64, u64)]) -> CapacityCurve {
        CapacityCurve {
            dimension,
            cap,
            samples: points
                .iter()
                .map(|&(ago, value)| CapacitySample {
                    at_unix: NOW - ago,
                    value,
                })
                .collect(),
        }
    }

    fn measured(forecast: &DimensionForecast) -> &MeasuredForecast {
        match &forecast.status {
            ForecastStatus::Measured(measured) => measured,
            ForecastStatus::Unavailable { reason, .. } => {
                panic!("expected a measured forecast, got {reason:?}")
            }
        }
    }

    #[test]
    fn a_steady_rise_forecasts_the_day_the_cap_is_met() {
        // Oracle (#23054): members rise 10 a day from 500 to 800 over
        // 30 days against a cap of 1000. 200 are left at 10 a day, so
        // the cap is 20 days out: inside the watch horizon (30 days),
        // outside the warn horizon (7 days); 80 % used is above the
        // watch share. The level is Watch, for both reasons.
        let points: Vec<(u64, u64)> = (0..=30).map(|day| (day * DAY, 800 - day * 10)).collect();
        let forecast = forecast(
            &curve(CapacityDimension::Members, 1000, &points),
            NOW,
            &HonestyThresholds::default(),
        );
        let measured = measured(&forecast);
        assert_eq!(measured.current, 800);
        assert_eq!(measured.remaining, 200);
        assert_eq!(measured.used_permille, 800);
        assert_eq!(measured.samples_used, 31);
        assert_eq!(measured.trend, Some(Trend::Rising { per_day: 10 }));
        assert_eq!(measured.eta_secs, Some(20 * DAY));
        assert_eq!(measured.level, CapacityLevel::Watch);
        assert_eq!(
            measured.reasons,
            [
                LevelReason::UsedAboveWatch,
                LevelReason::EtaWithinWatchHorizon
            ]
        );
    }

    #[test]
    fn a_reducible_rising_rate_keeps_its_eta() {
        let span = 1_u64 << 40;
        let current = 1_u64 << 63;
        let thresholds = HonestyThresholds {
            window_secs: span,
            ..HonestyThresholds::default()
        };
        let curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: u64::MAX,
            samples: vec![
                CapacitySample {
                    at_unix: 0,
                    value: 0,
                },
                CapacitySample {
                    at_unix: span,
                    value: current,
                },
            ],
        };

        // This rise is exactly 2^23 units per second. The unreduced
        // denominator is 2^80, so multiplying it by 2^63 - 1 would
        // overflow before the division, even though the ETA fits.
        let report = forecast(&curve, span, &thresholds);
        assert_eq!(measured(&report).remaining, current - 1);
        assert_eq!(measured(&report).eta_secs, Some(span));
    }

    #[test]
    fn a_fast_rise_warns_before_the_share_does() {
        // Oracle (#23054): storage at 50 % of the cap but rising by 10 %
        // of the cap a day is five days from the cap. The share alone
        // would say Ok; the forecast says Warn, and names why.
        let cap = 1_000_000;
        let points = [(2 * DAY, 300_000), (DAY, 400_000), (0, 500_000)];
        let forecast = forecast(
            &curve(CapacityDimension::StorageBytes, cap, &points),
            NOW,
            &HonestyThresholds::default(),
        );
        let measured = measured(&forecast);
        assert_eq!(measured.used_permille, 500);
        assert_eq!(measured.eta_secs, Some(5 * DAY));
        assert_eq!(measured.level, CapacityLevel::Warn);
        assert_eq!(measured.reasons, [LevelReason::EtaWithinWarnHorizon]);
    }

    #[test]
    fn at_or_over_the_cap_is_reported_as_measured() {
        // Oracle (#23054): fan-out over its cap is AtCap with no time
        // left, and the share is reported as measured (above 1000), not
        // clamped to the cap.
        let forecast = forecast(
            &curve(CapacityDimension::FanOut, 64, &[(60, 70)]),
            NOW,
            &HonestyThresholds::default(),
        );
        let measured = measured(&forecast);
        assert_eq!(measured.remaining, 0);
        assert_eq!(measured.used_permille, 1093);
        assert_eq!(measured.eta_secs, Some(0));
        assert_eq!(measured.trend, None);
        assert_eq!(measured.level, CapacityLevel::AtCap);
        assert_eq!(measured.reasons, [LevelReason::AtCap]);
    }

    #[test]
    fn flat_and_falling_curves_have_no_time_to_cap() {
        // Oracle (#23054): a flat curve and a falling one report their
        // trend and no time-to-cap; at a low share they are Ok with no
        // reasons.
        let thresholds = HonestyThresholds::default();
        let flat = forecast(
            &curve(CapacityDimension::Members, 100, &[(DAY, 20), (0, 20)]),
            NOW,
            &thresholds,
        );
        assert_eq!(measured(&flat).trend, Some(Trend::Flat));
        assert_eq!(measured(&flat).eta_secs, None);
        assert_eq!(measured(&flat).level, CapacityLevel::Ok);
        assert!(measured(&flat).reasons.is_empty());

        let falling = forecast(
            &curve(CapacityDimension::Members, 100, &[(2 * DAY, 40), (0, 20)]),
            NOW,
            &thresholds,
        );
        assert_eq!(
            measured(&falling).trend,
            Some(Trend::Falling { per_day: 10 })
        );
        assert_eq!(measured(&falling).eta_secs, None);
    }

    #[test]
    fn missing_stale_or_uncapped_dimensions_are_unavailable_not_zero() {
        // Oracle (#23054): no samples, samples only outside the window,
        // a newest sample older than the staleness limit, and a zero cap
        // are each reported unavailable with their reason. None of them
        // is reported as zero usage.
        let thresholds = HonestyThresholds::default();
        let cases = [
            (
                curve(CapacityDimension::Members, 100, &[]),
                UnavailableReason::NoSamples,
                None,
            ),
            (
                curve(CapacityDimension::Members, 100, &[(31 * DAY, 5)]),
                UnavailableReason::NoSamples,
                None,
            ),
            (
                curve(CapacityDimension::Members, 100, &[(2 * 3_600, 5)]),
                UnavailableReason::Stale,
                Some(NOW - 2 * 3_600),
            ),
            (
                curve(CapacityDimension::Members, 0, &[(0, 5)]),
                UnavailableReason::NoCap,
                None,
            ),
        ];
        for (curve, want, at) in cases {
            assert_eq!(
                forecast(&curve, NOW, &thresholds).status,
                ForecastStatus::Unavailable {
                    reason: want,
                    measured_at_unix: at,
                },
                "{curve:?}"
            );
        }
    }

    #[test]
    fn future_samples_are_ignored_and_a_same_second_burst_is_not_hidden() {
        // Oracle (#23054): a sample stamped after the report (clock
        // skew) does not count; two samples in the newest second count
        // as the larger one, and one instant gives no trend.
        let mut skewed = curve(CapacityDimension::FanOut, 100, &[(0, 10), (0, 30)]);
        skewed.samples.push(CapacitySample {
            at_unix: NOW + 60,
            value: 99,
        });
        let forecast = forecast(&skewed, NOW, &HonestyThresholds::default());
        let measured = measured(&forecast);
        assert_eq!(measured.current, 30);
        assert_eq!(measured.samples_used, 2);
        assert_eq!(measured.trend, None);
        assert_eq!(measured.eta_secs, None);
    }

    #[test]
    fn exact_retries_do_not_reweight_the_capacity_forecast() {
        let baseline = curve(
            CapacityDimension::Members,
            1000,
            &[(0, 800), (DAY, 300), (2 * DAY, 350), (DAY, 500)],
        );
        let mut retried = baseline.clone();
        for _ in 0..200 {
            retried.samples.push(baseline.samples[1]);
        }
        retried.samples.reverse();
        let thresholds = HonestyThresholds::default();
        let expected = forecast(&baseline, NOW, &thresholds);
        let actual = forecast(&retried, NOW, &thresholds);
        assert_eq!(actual, expected);
        assert_eq!(measured(&actual).samples_used, 4);
        assert!(measured(&actual).eta_secs.is_some());
    }

    #[test]
    fn the_report_orders_dimensions_and_names_the_most_urgent() {
        // Oracle (#23054): the report lists dimensions in a fixed order
        // whatever the input order, names the most urgent measured one,
        // lists the unavailable ones separately, and serializes with
        // its schema and a status tag per dimension.
        let thresholds = HonestyThresholds::default();
        let report = capacity_report(
            &[
                curve(CapacityDimension::FanOut, 64, &[(60, 64)]),
                curve(CapacityDimension::StorageBytes, 1000, &[]),
                curve(CapacityDimension::Members, 1000, &[(DAY, 100), (0, 100)]),
            ],
            NOW,
            &thresholds,
        );
        assert_eq!(
            report
                .dimensions
                .iter()
                .map(|forecast| forecast.dimension)
                .collect::<Vec<_>>(),
            [
                CapacityDimension::Members,
                CapacityDimension::StorageBytes,
                CapacityDimension::FanOut
            ]
        );
        let urgent = report.most_urgent().expect("one dimension was measured");
        assert_eq!(urgent.dimension, CapacityDimension::FanOut);
        assert_eq!(urgent.level(), Some(CapacityLevel::AtCap));
        assert_eq!(
            report
                .unavailable()
                .map(|forecast| forecast.dimension)
                .collect::<Vec<_>>(),
            [CapacityDimension::StorageBytes]
        );

        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["schema"], CAPACITY_REPORT_SCHEMA);
        assert_eq!(json["dimensions"][0]["dimension"], "members");
        assert_eq!(json["dimensions"][0]["status"], "measured");
        assert_eq!(json["dimensions"][0]["trend"]["direction"], "flat");
        assert_eq!(json["dimensions"][1]["status"], "unavailable");
        assert_eq!(json["dimensions"][1]["reason"], "no_samples");
        assert_eq!(json["dimensions"][2]["level"], "at_cap");
        assert_eq!(json["dimensions"][2]["reasons"][0], "at_cap");
        for dimension in [
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ] {
            assert_eq!(serde_json::to_value(dimension).unwrap(), dimension.as_str());
        }
    }

    #[test]
    fn an_empty_report_has_nothing_urgent() {
        let report = capacity_report(&[], NOW, &HonestyThresholds::default());
        assert!(report.most_urgent().is_none());
        assert_eq!(report.unavailable().count(), 0);
        assert_eq!(report.highest_level(), None);
        assert!(!report.has_unavailable());
        assert!(report.dimension(CapacityDimension::Members).is_none());
    }

    #[test]
    fn capacity_level_and_report_query_helpers() {
        assert_eq!(CapacityLevel::Ok.as_str(), "ok");
        assert!(!CapacityLevel::Ok.requires_attention());
        assert_eq!(CapacityLevel::Watch.as_str(), "watch");
        assert!(CapacityLevel::Watch.requires_attention());
        assert_eq!(CapacityLevel::Warn.as_str(), "warn");
        assert!(CapacityLevel::Warn.requires_attention());
        assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");
        assert!(CapacityLevel::AtCap.requires_attention());

        let thresholds = HonestyThresholds::default();
        let report = capacity_report(
            &[
                CapacityCurve {
                    dimension: CapacityDimension::Members,
                    cap: 100,
                    samples: vec![CapacitySample {
                        at_unix: NOW - 60,
                        value: 95,
                    }],
                },
                CapacityCurve {
                    dimension: CapacityDimension::StorageBytes,
                    cap: 1_000,
                    samples: Vec::new(),
                },
            ],
            NOW,
            &thresholds,
        );
        assert_eq!(report.highest_level(), Some(CapacityLevel::Warn));
        assert!(report.has_unavailable());

        let members = report.dimension(CapacityDimension::Members).unwrap();
        assert!(members.is_available());
        assert_eq!(members.measured().unwrap().current, 95);

        let storage = report.dimension(CapacityDimension::StorageBytes).unwrap();
        assert!(!storage.is_available());
        assert!(storage.measured().is_none());
    }
}
#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn forecast_zero_cap_always_reports_no_cap(
            now in any::<u64>(),
            pairs in prop::collection::vec((any::<u64>(), any::<u64>()), 0..16),
        ) {
            let samples = pairs
                .into_iter()
                .map(|(at_unix, value)| CapacitySample { at_unix, value })
                .collect();
            let curve = CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 0,
                samples,
            };
            let result = forecast(&curve, now, &HonestyThresholds::default());
            prop_assert_eq!(
                result.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoCap,
                    measured_at_unix: None,
                }
            );
        }

        #[test]
        fn forecast_never_panics_on_arbitrary_unsorted_samples(
            cap in any::<u64>(),
            now in any::<u64>(),
            pairs in prop::collection::vec((any::<u64>(), any::<u64>()), 0..24),
        ) {
            let samples = pairs
                .into_iter()
                .map(|(at_unix, value)| CapacitySample { at_unix, value })
                .collect();
            let curve = CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap,
                samples,
            };
            let result = forecast(&curve, now, &HonestyThresholds::default());
            prop_assert_eq!(result.dimension, CapacityDimension::StorageBytes);
            prop_assert_eq!(result.cap, cap);
            if let ForecastStatus::Measured(measured) = result.status {
                prop_assert!(measured.measured_at_unix <= now);
                prop_assert_eq!(measured.remaining, cap.saturating_sub(measured.current));
                if measured.current >= cap {
                    prop_assert_eq!(measured.eta_secs, Some(0));
                    prop_assert_eq!(measured.level, CapacityLevel::AtCap);
                }
            }
        }

        #[test]
        fn capacity_report_most_urgent_has_maximal_level(
            cap in 1u64..10_000,
            now in 10_000u64..1_000_000,
            v1 in 0u64..12_000,
            v2 in 0u64..12_000,
            v3 in 0u64..12_000,
        ) {
            let thresholds = HonestyThresholds::default();
            let curves = vec![
                CapacityCurve {
                    dimension: CapacityDimension::Members,
                    cap,
                    samples: vec![CapacitySample { at_unix: now, value: v1 }],
                },
                CapacityCurve {
                    dimension: CapacityDimension::StorageBytes,
                    cap,
                    samples: vec![CapacitySample { at_unix: now, value: v2 }],
                },
                CapacityCurve {
                    dimension: CapacityDimension::FanOut,
                    cap,
                    samples: vec![CapacitySample { at_unix: now, value: v3 }],
                },
            ];
            let report = capacity_report(&curves, now, &thresholds);
            let max_level = report
                .dimensions
                .iter()
                .filter_map(|d| match &d.status {
                    ForecastStatus::Measured(m) => Some(m.level),
                    ForecastStatus::Unavailable { .. } => None,
                })
                .max();
            let urgent_level = report.most_urgent().and_then(|d| match &d.status {
                ForecastStatus::Measured(m) => Some(m.level),
                ForecastStatus::Unavailable { .. } => None,
            });
            prop_assert_eq!(urgent_level, max_level);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod capacity_honesty_proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
        prop_oneof![
            Just(CapacityDimension::Members),
            Just(CapacityDimension::StorageBytes),
            Just(CapacityDimension::FanOut),
        ]
    }

    fn arb_thresholds() -> impl Strategy<Value = HonestyThresholds> {
        (
            0u32..=1000,
            0u32..=1000,
            0u64..=30 * SECONDS_PER_DAY,
            0u64..=60 * SECONDS_PER_DAY,
            1u64..=90 * SECONDS_PER_DAY,
            0u64..=7 * SECONDS_PER_DAY,
        )
            .prop_map(
                |(watch_p, warn_p, warn_h, watch_h, window_secs, stale_after_secs)| {
                    let (watch_permille, warn_permille) = if watch_p <= warn_p {
                        (watch_p, warn_p)
                    } else {
                        (warn_p, watch_p)
                    };
                    let (warn_horizon_secs, watch_horizon_secs) = if warn_h <= watch_h {
                        (warn_h, watch_h)
                    } else {
                        (watch_h, warn_h)
                    };
                    HonestyThresholds {
                        watch_permille,
                        warn_permille,
                        warn_horizon_secs,
                        watch_horizon_secs,
                        window_secs,
                        stale_after_secs,
                    }
                },
            )
    }

    proptest! {
        #[test]
        fn zero_cap_is_always_unavailable_no_cap(
            dimension in arb_dimension(),
            now in any::<u64>(),
            raw_samples in prop::collection::vec((any::<u64>(), any::<u64>()), 0..16),
            thresholds in arb_thresholds(),
        ) {
            let curve = CapacityCurve {
                dimension,
                cap: 0,
                samples: raw_samples
                    .into_iter()
                    .map(|(at_unix, value)| CapacitySample { at_unix, value })
                    .collect(),
            };
            let result = forecast(&curve, now, &thresholds);
            let level = result.level();
            prop_assert_eq!(
                result.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoCap,
                    measured_at_unix: None,
                }
            );
            prop_assert_eq!(level, None);
        }

        #[test]
        fn sample_order_and_exact_duplicate_invariance(
            dimension in arb_dimension(),
            cap in 1u64..=10_000_000,
            now in 1_000_000u64..=2_000_000_000,
            offsets in prop::collection::vec((0u64..=100_000, 0u64..=20_000_000), 1..20),
            dup_count in 1usize..=4,
            thresholds in arb_thresholds(),
        ) {
            let samples: Vec<CapacitySample> = offsets
                .into_iter()
                .map(|(ago, value)| CapacitySample {
                    at_unix: now.saturating_sub(ago),
                    value,
                })
                .collect();
            let base = CapacityCurve {
                dimension,
                cap,
                samples: samples.clone(),
            };
            let mut duplicated = Vec::with_capacity(samples.len() * dup_count);
            for _ in 0..dup_count {
                duplicated.extend(samples.iter().rev().copied());
            }
            let retried = CapacityCurve {
                dimension,
                cap,
                samples: duplicated,
            };
            prop_assert_eq!(
                forecast(&base, now, &thresholds),
                forecast(&retried, now, &thresholds)
            );
        }

        #[test]
        fn future_and_out_of_window_samples_are_ignored(
            dimension in arb_dimension(),
            cap in 1u64..=1_000_000,
            now in 10_000_000u64..=1_900_000_000,
            future_deltas in prop::collection::vec((1u64..=100_000, any::<u64>()), 1..8),
            stale_old_deltas in prop::collection::vec((1u64..=100_000, any::<u64>()), 1..8),
            thresholds in arb_thresholds(),
        ) {
            let mut samples = Vec::new();
            for (delta, value) in future_deltas {
                samples.push(CapacitySample {
                    at_unix: now.saturating_add(delta),
                    value,
                });
            }
            let window_start = now.saturating_sub(thresholds.window_secs);
            for (delta, value) in stale_old_deltas {
                if let Some(at_unix) = window_start.checked_sub(delta) {
                    samples.push(CapacitySample { at_unix, value });
                }
            }
            let curve = CapacityCurve {
                dimension,
                cap,
                samples,
            };
            prop_assert_eq!(
                forecast(&curve, now, &thresholds).status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoSamples,
                    measured_at_unix: None,
                }
            );
        }

        #[test]
        fn measured_forecast_invariants_hold_for_arbitrary_curves(
            dimension in arb_dimension(),
            cap in 1u64..=10_000_000,
            now in 10_000_000u64..=1_900_000_000,
            offsets in prop::collection::vec((0u64..=3_600, 0u64..=15_000_000), 1..24),
            thresholds in arb_thresholds(),
        ) {
            let curve = CapacityCurve {
                dimension,
                cap,
                samples: offsets
                    .into_iter()
                    .map(|(ago, value)| CapacitySample {
                        at_unix: now.saturating_sub(ago),
                        value,
                    })
                    .collect(),
            };
            let result = forecast(&curve, now, &thresholds);
            if let ForecastStatus::Measured(m) = result.status {
                prop_assert_eq!(m.remaining, cap.saturating_sub(m.current));
                prop_assert!(m.measured_at_unix <= now);
                prop_assert!(now.saturating_sub(m.measured_at_unix) <= thresholds.stale_after_secs);
                prop_assert!(m.samples_used >= 1);
                if m.current >= cap {
                    prop_assert_eq!(m.level, CapacityLevel::AtCap);
                    prop_assert_eq!(m.reasons, vec![LevelReason::AtCap]);
                    prop_assert_eq!(m.eta_secs, Some(0));
                } else {
                    let expected_level = m
                        .reasons
                        .iter()
                        .map(|r| r.level())
                        .max()
                        .unwrap_or(CapacityLevel::Ok);
                    prop_assert_eq!(m.level, expected_level);
                    for pair in m.reasons.windows(2) {
                        prop_assert!(pair[0].level() >= pair[1].level());
                    }
                    if matches!(m.trend, None | Some(Trend::Flat | Trend::Falling { .. })) {
                        prop_assert_eq!(m.eta_secs, None);
                    }
                }
            }
        }

        #[test]
        fn linear_rising_curve_matches_exact_slope_and_eta(
            rate_per_day in 1u64..=500,
            days in 2u64..=10,
            headroom_days in 1u64..=20,
        ) {
            let now = 1_800_000_000u64;
            let start_val = 1_000u64;
            let end_val = start_val + rate_per_day * days;
            let cap = end_val + rate_per_day * headroom_days;
            let samples: Vec<CapacitySample> = (0..=days)
                .map(|d| CapacitySample {
                    at_unix: now - (days - d) * SECONDS_PER_DAY,
                    value: start_val + rate_per_day * d,
                })
                .collect();
            let curve = CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples,
            };
            let result = forecast(&curve, now, &HonestyThresholds::default());
            match result.status {
                ForecastStatus::Measured(m) => {
                    prop_assert_eq!(m.current, end_val);
                    prop_assert_eq!(m.remaining, rate_per_day * headroom_days);
                    prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: rate_per_day }));
                    prop_assert_eq!(m.eta_secs, Some(headroom_days * SECONDS_PER_DAY));
                }
                ForecastStatus::Unavailable { reason, .. } => {
                    prop_assert!(false, "expected measured forecast, got {reason:?}");
                }
            }
        }

        #[test]
        fn capacity_report_orders_dimensions_and_tracks_most_urgent(
            cap_m in 0u64..=1_000,
            cap_s in 0u64..=1_000,
            cap_f in 0u64..=1_000,
            val_m in 0u64..=1_200,
            val_s in 0u64..=1_200,
            val_f in 0u64..=1_200,
        ) {
            let now = 1_800_000_000u64;
            let thresholds = HonestyThresholds::default();
            let curves = vec![
                CapacityCurve {
                    dimension: CapacityDimension::FanOut,
                    cap: cap_f,
                    samples: vec![CapacitySample { at_unix: now, value: val_f }],
                },
                CapacityCurve {
                    dimension: CapacityDimension::StorageBytes,
                    cap: cap_s,
                    samples: vec![CapacitySample { at_unix: now, value: val_s }],
                },
                CapacityCurve {
                    dimension: CapacityDimension::Members,
                    cap: cap_m,
                    samples: vec![CapacitySample { at_unix: now, value: val_m }],
                },
            ];
            let report = capacity_report(&curves, now, &thresholds);
            prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
            for pair in report.dimensions.windows(2) {
                prop_assert!(pair[0].dimension <= pair[1].dimension);
            }
            let max_level = report.dimensions.iter().filter_map(DimensionForecast::level).max();
            prop_assert_eq!(report.most_urgent().and_then(DimensionForecast::level), max_level);
            let unavail_count = report
                .dimensions
                .iter()
                .filter(|d| matches!(d.status, ForecastStatus::Unavailable { .. }))
                .count();
            prop_assert_eq!(report.unavailable().count(), unavail_count);
        }
    }
}
