//! Versioned host metering schedule and per-function metering (IDEA-0412, IDEA-0410, refs #23061).
//!
//! Guest fuel ([`crate::fuel_budget`]) measures what a guest's code did. Payment turns a debit into
//! money. Between the two sits the host's own cost: the rows a provider visited, the bytes it
//! hashed, the frames it decoded. This module prices that work in **host units**, a measure that
//! is neither fuel nor currency, so the three never mix:
//!
//! - **Per-provider work dimensions.** A [`MeteringSchedule`] gives a rate, in milli-units per unit
//!   of work, for each `(provider, dimension)` pair it lists. Pricing a [`WorkSample`] that names a
//!   provider or dimension the schedule does not list is refused, never priced at zero, so a new
//!   provider cannot run unmetered by omission.
//! - **Versioned.** Every schedule has a version, and every price names the version it was
//!   computed under. A [`ScheduleHistory`] keeps each published version, refuses a version that
//!   goes backwards or repeats, and reprices a recorded sample only under the version its record
//!   names, so a rate change never silently rewrites an old charge.
//! - **Calibrated.** A [`Calibration`] fixture pairs samples with the host units they should cost.
//!   [`Calibration::check`] reports each sample whose price drifted past the fixture's tolerance,
//!   so a schedule edit that moves costs is visible before it ships.
//! - **Two-level per-function metering.** A [`FunctionMeter`] gives each function a burst bucket
//!   that refills per tick, and a hard per-tick ceiling the bucket cannot exceed. A charge that
//!   fits both is taken from both. Each charge, taken or refused, becomes a [`MeteringRecord`],
//!   and [`route`] sends records to a sink by function class.
//!
//! All arithmetic is checked: an overflow is a refusal, not a wrap.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// A kind of host work a provider does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkDimension {
    /// Store rows or graph assertions visited.
    RowsVisited,
    /// Bytes fed to a hash function.
    BytesHashed,
    /// Wire or media frames decoded.
    FramesDecoded,
    /// Bytes read from storage.
    BytesRead,
    /// Bytes written to storage.
    BytesWritten,
}

impl WorkDimension {
    /// The name used in schedule files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RowsVisited => "rows_visited",
            Self::BytesHashed => "bytes_hashed",
            Self::FramesDecoded => "frames_decoded",
            Self::BytesRead => "bytes_read",
            Self::BytesWritten => "bytes_written",
        }
    }

    /// The dimension a schedule file names, if it is one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::RowsVisited,
            Self::BytesHashed,
            Self::FramesDecoded,
            Self::BytesRead,
            Self::BytesWritten,
        ]
        .into_iter()
        .find(|dimension| dimension.name() == name)
    }
}

/// Host units: the host's own cost measure, separate from guest fuel and from payment.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct HostUnits(pub u64);

/// Work one provider did, by dimension.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkSample {
    /// The provider that did the work.
    pub provider: String,
    /// Units of work per dimension.
    pub work: BTreeMap<WorkDimension, u64>,
}

impl WorkSample {
    /// A sample for `provider` with the given work.
    pub fn new(
        provider: impl Into<String>,
        work: impl IntoIterator<Item = (WorkDimension, u64)>,
    ) -> Self {
        let mut sample = Self {
            provider: provider.into(),
            work: BTreeMap::new(),
        };
        for (dimension, amount) in work {
            let slot = sample.work.entry(dimension).or_insert(0);
            *slot = slot.saturating_add(amount);
        }
        sample
    }
}

/// A price and the schedule version it was computed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Priced {
    /// The schedule version.
    pub version: u32,
    /// The cost.
    pub units: HostUnits,
}

/// Why a schedule or a price was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeteringError {
    /// The schedule file could not be read.
    Schedule(String),
    /// The schedule lists no rate for the provider.
    UnknownProvider(String),
    /// The schedule lists the provider but no rate for this dimension.
    UnknownDimension {
        /// The provider.
        provider: String,
        /// The dimension's name.
        dimension: &'static str,
    },
    /// The price does not fit in a `u64`.
    Overflow,
    /// A published version is not newer than the last one.
    VersionNotNewer {
        /// The version offered.
        got: u32,
        /// The newest version kept.
        last: u32,
    },
    /// No schedule with this version is kept.
    UnknownVersion(u32),
}

impl fmt::Display for MeteringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Schedule(why) => write!(f, "metering schedule: {why}"),
            Self::UnknownProvider(provider) => {
                write!(f, "no metering rates for provider {provider:?}")
            }
            Self::UnknownDimension {
                provider,
                dimension,
            } => write!(f, "no metering rate for {provider:?} {dimension}"),
            Self::Overflow => f.write_str("metered cost overflows"),
            Self::VersionNotNewer { got, last } => {
                write!(f, "schedule version {got} is not newer than {last}")
            }
            Self::UnknownVersion(version) => write!(f, "no metering schedule version {version}"),
        }
    }
}

impl std::error::Error for MeteringError {}

/// A versioned set of rates, in milli-units per unit of work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeteringSchedule {
    version: u32,
    rates: BTreeMap<String, BTreeMap<WorkDimension, u64>>,
}

impl MeteringSchedule {
    /// A schedule at `version` with no rates.
    #[must_use]
    pub const fn new(version: u32) -> Self {
        Self {
            version,
            rates: BTreeMap::new(),
        }
    }

    /// Sets the rate for `provider` and `dimension`, in milli-units per unit of work.
    #[must_use]
    pub fn with_rate(
        mut self,
        provider: impl Into<String>,
        dimension: WorkDimension,
        milli_units: u64,
    ) -> Self {
        self.rates
            .entry(provider.into())
            .or_default()
            .insert(dimension, milli_units);
        self
    }

    /// Reads a schedule from TOML: a top-level `version`, then one table per provider under
    /// `[providers.<name>]` mapping dimension names to milli-unit rates.
    ///
    /// # Errors
    ///
    /// [`MeteringError::Schedule`] for bad TOML, a missing or out-of-range version, an unknown
    /// dimension name, or a rate that is not a non-negative integer.
    pub fn from_toml(text: &str) -> Result<Self, MeteringError> {
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| MeteringError::Schedule(error.to_string()))?;
        let version = table
            .get("version")
            .and_then(toml::Value::as_integer)
            .and_then(|version| u32::try_from(version).ok())
            .ok_or_else(|| MeteringError::Schedule("version must be a u32".to_owned()))?;
        let mut schedule = Self::new(version);
        let Some(providers) = table.get("providers") else {
            return Ok(schedule);
        };
        let providers = providers
            .as_table()
            .ok_or_else(|| MeteringError::Schedule("providers is not a table".to_owned()))?;
        for (provider, rates) in providers {
            let rates = rates.as_table().ok_or_else(|| {
                MeteringError::Schedule(format!("provider {provider:?} is not a table"))
            })?;
            for (name, rate) in rates {
                let dimension = WorkDimension::from_name(name).ok_or_else(|| {
                    MeteringError::Schedule(format!("unknown dimension {name:?}"))
                })?;
                let rate = rate
                    .as_integer()
                    .and_then(|rate| u64::try_from(rate).ok())
                    .ok_or_else(|| {
                        MeteringError::Schedule(format!(
                            "rate {provider}.{name} must be a non-negative integer"
                        ))
                    })?;
                schedule = schedule.with_rate(provider.clone(), dimension, rate);
            }
        }
        Ok(schedule)
    }

    /// The schedule's version.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }

    /// The rate for `provider` and `dimension`, if the schedule lists one.
    #[must_use]
    pub fn rate(&self, provider: &str, dimension: WorkDimension) -> Option<u64> {
        self.rates.get(provider)?.get(&dimension).copied()
    }

    /// Prices `sample`, rounding the total of milli-units up to whole host units.
    ///
    /// # Errors
    ///
    /// [`MeteringError::UnknownProvider`] or [`MeteringError::UnknownDimension`] when the
    /// schedule has no rate for work the sample did, and [`MeteringError::Overflow`] when the
    /// total does not fit.
    pub fn price(&self, sample: &WorkSample) -> Result<Priced, MeteringError> {
        let rates = self
            .rates
            .get(&sample.provider)
            .ok_or_else(|| MeteringError::UnknownProvider(sample.provider.clone()))?;
        let mut milli: u64 = 0;
        for (dimension, amount) in &sample.work {
            if *amount == 0 {
                continue;
            }
            let rate = rates
                .get(dimension)
                .ok_or_else(|| MeteringError::UnknownDimension {
                    provider: sample.provider.clone(),
                    dimension: dimension.name(),
                })?;
            let cost = amount.checked_mul(*rate).ok_or(MeteringError::Overflow)?;
            milli = milli.checked_add(cost).ok_or(MeteringError::Overflow)?;
        }
        Ok(Priced {
            version: self.version,
            units: HostUnits(milli.div_ceil(1000)),
        })
    }
}

/// Every published schedule, by version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleHistory {
    versions: BTreeMap<u32, MeteringSchedule>,
}

impl ScheduleHistory {
    /// An empty history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Publishes `schedule` as the newest version.
    ///
    /// # Errors
    ///
    /// [`MeteringError::VersionNotNewer`] when its version is not above the newest kept.
    pub fn publish(&mut self, schedule: MeteringSchedule) -> Result<(), MeteringError> {
        if let Some(last) = self.versions.keys().next_back().copied()
            && schedule.version <= last
        {
            return Err(MeteringError::VersionNotNewer {
                got: schedule.version,
                last,
            });
        }
        self.versions.insert(schedule.version, schedule);
        Ok(())
    }

    /// The newest schedule, if any.
    #[must_use]
    pub fn current(&self) -> Option<&MeteringSchedule> {
        self.versions.values().next_back()
    }

    /// The schedule at `version`, if kept.
    #[must_use]
    pub fn at(&self, version: u32) -> Option<&MeteringSchedule> {
        self.versions.get(&version)
    }

    /// Prices `sample` under the newest schedule.
    ///
    /// # Errors
    ///
    /// [`MeteringError::UnknownVersion`] with version 0 when nothing is published, or the
    /// schedule's own pricing errors.
    pub fn price(&self, sample: &WorkSample) -> Result<Priced, MeteringError> {
        self.current()
            .ok_or(MeteringError::UnknownVersion(0))?
            .price(sample)
    }

    /// Reprices `sample` under the version a record names, so an old charge is checked against
    /// the rates it was made under, not today's.
    ///
    /// # Errors
    ///
    /// [`MeteringError::UnknownVersion`] when that version is not kept, or its pricing errors.
    pub fn reprice(&self, version: u32, sample: &WorkSample) -> Result<Priced, MeteringError> {
        self.at(version)
            .ok_or(MeteringError::UnknownVersion(version))?
            .price(sample)
    }
}

/// One calibration case: a sample and the host units it should cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalibrationCase {
    /// A name for reports.
    pub name: String,
    /// The work.
    pub sample: WorkSample,
    /// The expected cost.
    pub expected: HostUnits,
}

/// A calibration case whose price drifted, or could not be computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    /// The case's name.
    pub name: String,
    /// The expected cost.
    pub expected: HostUnits,
    /// The schedule's price, or the reason it has none.
    pub actual: Result<HostUnits, MeteringError>,
}

/// A fixture of expected costs, with a tolerance in basis points (1/100 of a percent).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Calibration {
    /// The cases.
    pub cases: Vec<CalibrationCase>,
    /// How far a price may move from its expected cost, in basis points.
    pub tolerance_bps: u32,
}

impl Calibration {
    /// Prices every case under `schedule` and returns those outside the tolerance.
    #[must_use]
    pub fn check(&self, schedule: &MeteringSchedule) -> Vec<Drift> {
        self.cases
            .iter()
            .filter_map(|case| {
                let actual = schedule.price(&case.sample).map(|priced| priced.units);
                let within = actual
                    .as_ref()
                    .is_ok_and(|units| within_tolerance(case.expected, *units, self.tolerance_bps));
                (!within).then(|| Drift {
                    name: case.name.clone(),
                    expected: case.expected,
                    actual,
                })
            })
            .collect()
    }
}

fn within_tolerance(expected: HostUnits, actual: HostUnits, tolerance_bps: u32) -> bool {
    let difference = u128::from(expected.0.abs_diff(actual.0));
    difference * 10_000 <= u128::from(expected.0) * u128::from(tolerance_bps)
}

/// The class a function belongs to, which decides where its metering records go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FunctionClass {
    /// A world function a guest installed.
    Guest,
    /// A host-provided capability provider.
    Provider,
    /// The host's own maintenance work (compaction, replay).
    Maintenance,
}

/// The two limits on one function's metering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterLimits {
    /// The most the burst bucket holds.
    pub burst: u64,
    /// How much the bucket refills each tick.
    pub refill_per_tick: u64,
    /// The most the function may spend in one tick, however full its bucket.
    pub tick_ceiling: u64,
}

/// Which limit refused a charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterRefusal {
    /// The function has no limits set.
    Unmetered,
    /// The burst bucket does not hold enough.
    Burst,
    /// The charge would pass the per-tick ceiling.
    TickCeiling,
}

/// One charge against a function, taken or refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeteringRecord {
    /// The function.
    pub function: String,
    /// Its class.
    pub class: FunctionClass,
    /// The tick the charge fell in.
    pub tick: u64,
    /// The host units asked for.
    pub units: HostUnits,
    /// The schedule version the units were priced under.
    pub schedule_version: u32,
    /// `None` when the charge was taken, or the limit that refused it.
    pub refused: Option<MeterRefusal>,
}

#[derive(Debug, Clone)]
struct FunctionState {
    class: FunctionClass,
    limits: MeterLimits,
    bucket: u64,
    tick: u64,
    spent_this_tick: u64,
}

/// Per-function two-level metering: a burst bucket that refills per tick, under a hard per-tick
/// ceiling. It holds no clock: the caller passes the tick.
#[derive(Debug, Clone, Default)]
pub struct FunctionMeter {
    functions: BTreeMap<String, FunctionState>,
}

impl FunctionMeter {
    /// An empty meter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `function`'s class and limits. The bucket starts full at `tick`.
    pub fn set(
        &mut self,
        function: impl Into<String>,
        class: FunctionClass,
        limits: MeterLimits,
        tick: u64,
    ) {
        self.functions.insert(
            function.into(),
            FunctionState {
                class,
                limits,
                bucket: limits.burst,
                tick,
                spent_this_tick: 0,
            },
        );
    }

    /// What `function`'s bucket holds at `tick`, after refilling, or `None` if it is not set.
    #[must_use]
    pub fn available(&self, function: &str, tick: u64) -> Option<u64> {
        let state = self.functions.get(function)?;
        Some(refilled(state, tick))
    }

    /// Charges `priced` to `function` at `tick`. A charge that fits both the bucket and the
    /// per-tick ceiling is taken from both. A tick earlier than the function's last is treated as
    /// that tick, so a clock that steps back refills nothing.
    pub fn charge(&mut self, function: &str, priced: Priced, tick: u64) -> MeteringRecord {
        let units = priced.units.0;
        let Some(state) = self.functions.get_mut(function) else {
            return MeteringRecord {
                function: function.to_owned(),
                class: FunctionClass::Guest,
                tick,
                units: priced.units,
                schedule_version: priced.version,
                refused: Some(MeterRefusal::Unmetered),
            };
        };
        let tick = tick.max(state.tick);
        state.bucket = refilled(state, tick);
        if tick > state.tick {
            state.tick = tick;
            state.spent_this_tick = 0;
        }
        let refused = if state
            .spent_this_tick
            .checked_add(units)
            .is_none_or(|total| total > state.limits.tick_ceiling)
        {
            Some(MeterRefusal::TickCeiling)
        } else if units > state.bucket {
            Some(MeterRefusal::Burst)
        } else {
            state.bucket -= units;
            state.spent_this_tick += units;
            None
        };
        MeteringRecord {
            function: function.to_owned(),
            class: state.class,
            tick,
            units: priced.units,
            schedule_version: priced.version,
            refused,
        }
    }
}

fn refilled(state: &FunctionState, tick: u64) -> u64 {
    let elapsed = tick.saturating_sub(state.tick);
    state
        .bucket
        .saturating_add(elapsed.saturating_mul(state.limits.refill_per_tick))
        .min(state.limits.burst)
}

/// Sends each record to the sink for its function's class, keeping each sink in record order.
#[must_use]
pub fn route(records: Vec<MeteringRecord>) -> BTreeMap<FunctionClass, Vec<MeteringRecord>> {
    let mut sinks: BTreeMap<FunctionClass, Vec<MeteringRecord>> = BTreeMap::new();
    for record in records {
        sinks.entry(record.class).or_default().push(record);
    }
    sinks
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const SCHEDULE_V1: &str = r"
version = 1

[providers.graph]
rows_visited = 250
bytes_hashed = 1

[providers.media]
frames_decoded = 4000
bytes_read = 2
";

    fn v1() -> MeteringSchedule {
        MeteringSchedule::from_toml(SCHEDULE_V1).unwrap()
    }

    fn sample(provider: &str, work: &[(WorkDimension, u64)]) -> WorkSample {
        WorkSample::new(provider, work.iter().copied())
    }

    #[test]
    fn a_schedule_prices_each_dimension_and_rounds_up() {
        let schedule = v1();
        assert_eq!(schedule.version(), 1);
        assert_eq!(
            schedule.rate("graph", WorkDimension::RowsVisited),
            Some(250)
        );
        let priced = schedule
            .price(&sample(
                "graph",
                &[
                    (WorkDimension::RowsVisited, 10),
                    (WorkDimension::BytesHashed, 1),
                ],
            ))
            .unwrap();
        // 10 * 250 + 1 * 1 = 2501 milli-units, rounded up to 3.
        assert_eq!(
            priced,
            Priced {
                version: 1,
                units: HostUnits(3)
            }
        );
        let free = schedule.price(&sample("graph", &[])).unwrap();
        assert_eq!(free.units, HostUnits(0));
    }

    #[test]
    fn unlisted_work_is_refused_not_free() {
        let schedule = v1();
        assert_eq!(
            schedule.price(&sample("search", &[(WorkDimension::RowsVisited, 1)])),
            Err(MeteringError::UnknownProvider("search".to_owned()))
        );
        assert_eq!(
            schedule.price(&sample("graph", &[(WorkDimension::FramesDecoded, 1)])),
            Err(MeteringError::UnknownDimension {
                provider: "graph".to_owned(),
                dimension: "frames_decoded",
            })
        );
        // Zero work in an unlisted dimension costs nothing and is not refused.
        assert!(
            schedule
                .price(&sample("graph", &[(WorkDimension::FramesDecoded, 0)]))
                .is_ok()
        );
    }

    #[test]
    fn overflow_is_refused() {
        let schedule = MeteringSchedule::new(1).with_rate("p", WorkDimension::BytesRead, u64::MAX);
        assert_eq!(
            schedule.price(&sample("p", &[(WorkDimension::BytesRead, 2)])),
            Err(MeteringError::Overflow)
        );
    }

    #[test]
    fn bad_schedule_files_are_refused() {
        for bad in [
            "version = -1",
            "providers = {}",
            "version = 1\n[providers.graph]\nrows_seen = 1",
            "version = 1\n[providers.graph]\nrows_visited = -5",
            "version = 1\nproviders = 3",
        ] {
            assert!(
                matches!(
                    MeteringSchedule::from_toml(bad),
                    Err(MeteringError::Schedule(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn history_only_moves_forward_and_reprices_under_the_recorded_version() {
        let mut history = ScheduleHistory::new();
        assert_eq!(
            history.price(&sample("graph", &[])),
            Err(MeteringError::UnknownVersion(0))
        );
        history.publish(v1()).unwrap();
        let v2 = MeteringSchedule::new(2).with_rate("graph", WorkDimension::RowsVisited, 500);
        history.publish(v2).unwrap();
        assert_eq!(
            history.publish(MeteringSchedule::new(2)),
            Err(MeteringError::VersionNotNewer { got: 2, last: 2 })
        );
        let rows = sample("graph", &[(WorkDimension::RowsVisited, 4)]);
        assert_eq!(
            history.price(&rows).unwrap(),
            Priced {
                version: 2,
                units: HostUnits(2)
            }
        );
        assert_eq!(
            history.reprice(1, &rows).unwrap(),
            Priced {
                version: 1,
                units: HostUnits(1)
            },
            "an old record is checked against its own rates"
        );
        assert_eq!(
            history.reprice(9, &rows),
            Err(MeteringError::UnknownVersion(9))
        );
    }

    #[test]
    fn calibration_reports_only_drift_past_the_tolerance() {
        let calibration = Calibration {
            cases: vec![
                CalibrationCase {
                    name: "graph scan".to_owned(),
                    sample: sample("graph", &[(WorkDimension::RowsVisited, 4000)]),
                    expected: HostUnits(1000),
                },
                CalibrationCase {
                    name: "video frame".to_owned(),
                    sample: sample("media", &[(WorkDimension::FramesDecoded, 1)]),
                    expected: HostUnits(4),
                },
                CalibrationCase {
                    name: "new provider".to_owned(),
                    sample: sample("search", &[(WorkDimension::RowsVisited, 1)]),
                    expected: HostUnits(1),
                },
            ],
            tolerance_bps: 500,
        };
        let drift = calibration.check(&v1());
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].name, "new provider");

        // Graph rows 5% dearer is inside a 5% tolerance; 6% is not.
        let near = v1().with_rate("graph", WorkDimension::RowsVisited, 262);
        assert!(
            calibration
                .check(&near)
                .iter()
                .all(|d| d.name == "new provider")
        );
        let far = v1().with_rate("graph", WorkDimension::RowsVisited, 265);
        let names: Vec<String> = calibration
            .check(&far)
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(
            names,
            vec!["graph scan".to_owned(), "new provider".to_owned()]
        );
    }

    fn priced(units: u64) -> Priced {
        Priced {
            version: 1,
            units: HostUnits(units),
        }
    }

    #[test]
    fn the_bucket_allows_a_burst_then_refills_per_tick() {
        let mut meter = FunctionMeter::new();
        let limits = MeterLimits {
            burst: 10,
            refill_per_tick: 3,
            tick_ceiling: 8,
        };
        meter.set("render", FunctionClass::Guest, limits, 0);
        assert_eq!(meter.charge("render", priced(8), 0).refused, None);
        assert_eq!(
            meter.charge("render", priced(1), 0).refused,
            Some(MeterRefusal::TickCeiling),
            "the ceiling caps a tick even with fuel in the bucket"
        );
        assert_eq!(meter.available("render", 0), Some(2));
        assert_eq!(
            meter.charge("render", priced(3), 1).refused,
            None,
            "2 left plus 3 refilled"
        );
        assert_eq!(
            meter.charge("render", priced(3), 1).refused,
            Some(MeterRefusal::Burst)
        );
        assert_eq!(
            meter.available("render", 100),
            Some(10),
            "refill stops at the burst size"
        );
        assert_eq!(
            meter.charge("render", priced(1), 0).tick,
            1,
            "a clock that steps back stays at the last tick"
        );
    }

    #[test]
    fn records_name_the_version_and_route_by_class() {
        let mut meter = FunctionMeter::new();
        let roomy = MeterLimits {
            burst: 100,
            refill_per_tick: 100,
            tick_ceiling: 100,
        };
        meter.set("feed", FunctionClass::Guest, roomy, 0);
        meter.set("graph", FunctionClass::Provider, roomy, 0);
        meter.set("compact", FunctionClass::Maintenance, roomy, 0);
        let records = vec![
            meter.charge("feed", priced(1), 0),
            meter.charge("graph", priced(2), 0),
            meter.charge("feed", priced(3), 0),
            meter.charge("compact", priced(4), 0),
            meter.charge("unknown", priced(5), 0),
        ];
        assert!(records.iter().all(|record| record.schedule_version == 1));
        assert_eq!(records[4].refused, Some(MeterRefusal::Unmetered));
        let sinks = route(records);
        let guest: Vec<u64> = sinks[&FunctionClass::Guest]
            .iter()
            .map(|r| r.units.0)
            .collect();
        assert_eq!(guest, vec![1, 3, 5]);
        assert_eq!(sinks[&FunctionClass::Provider].len(), 1);
        assert_eq!(sinks[&FunctionClass::Maintenance].len(), 1);
    }
}
