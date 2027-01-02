//! Low-cardinality, privacy-safe VM observability and budget evaluation (#31724).
//!
//! This module is pure: callers pass measured frame breakdowns and counters;
//! nothing here touches clocks, storage, or the Wasmtime sandbox (`sandbox.rs`
//! stays untouched and grandfathered). Every invariant fails closed:
//!
//! - [`MetricSlug`] restricts label cardinality to 64-byte ASCII slugs and
//!   rejects forbidden privacy tokens (`rom`, `transcript`, `save`, `key`,
//!   `secret`, `token`, `password`, `replay`, `email`, `user`, and compound
//!   variants) on segment boundaries and as delimiter-stripped compound names.
//! - [`RemotePhaseBreakdown`] enforces `wall_equals_cpu_claimed == false` and
//!   requires every remote timing to be `None` when `state` is
//!   [`RemotePhaseState::Unknown`].
//! - [`VmFrameMetrics::evaluate_budget`] enforces 60 Hz (`16.7 ms` / guest p95
//!   `<= 10.0 ms`), 30 Hz (`33.3 ms` / guest p95 `<= 20.0 ms`), and turn-based
//!   (`250.0 ms`) budgets without allowing silent tick skips.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Maximum allowed byte length for a [`MetricSlug`].
pub const MAX_METRIC_SLUG_LEN: usize = 64;

/// Forbidden privacy segment tokens rejected inside any [`MetricSlug`].
pub const FORBIDDEN_SLUG_TOKENS: &[&str] = &[
    "rom",
    "transcript",
    "save",
    "key",
    "secret",
    "token",
    "password",
    "replay",
    "email",
    "user",
    "username",
    "userid",
    "apikey",
    "authheader",
    "rombytes",
    "romcontents",
    "inputtranscript",
    "savepayload",
    "privatesave",
    "replaydata",
    "privatekey",
    "sessiontoken",
    "accesstoken",
];

/// Delimiter-stripped exact compound names rejected inside any [`MetricSlug`].
pub const FORBIDDEN_COMPOUND_SLUGS: &[&str] = &[
    "rombytes",
    "romcontents",
    "inputtranscript",
    "savepayload",
    "privatesave",
    "apikey",
    "accesstoken",
    "privatekey",
    "sessiontoken",
    "authheader",
    "replaydata",
    "userid",
    "username",
];

/// Execution tier matching `vm-result-v1.schema.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetTier {
    /// Browser WebAssembly JIT engine.
    BrowserWasm,
    /// Trusted pinned Wasmtime AOT tier.
    WasmtimeAot,
    /// Wasmtime interpreter tier.
    WasmtimeInterp,
    /// Wasmi portable interpreter tier.
    Wasmi,
    /// Optional direct native core tier (requires conformance parity).
    Native,
    /// Line-mode / terminal degraded presenter.
    Tui,
    /// Android `WebView` runtime tier.
    AndroidWebview,
}

/// Environment isolation classification for honesty in reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IsolationTag {
    /// Isolated software runner or container (e.g., devbox CI).
    Isolated,
    /// Emulated hardware/OS environment (never extrapolated as physical).
    Emulated,
    /// Physical named target hardware.
    Physical,
}

/// Frame or action latency budget class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BudgetClass {
    /// 60 Hz interactive target (`<= 16.7 ms` full frame, `<= 10.0 ms` guest p95).
    #[serde(rename = "60hz")]
    Hz60,
    /// 30 Hz interactive target (`<= 33.3 ms` full frame, `<= 20.0 ms` guest p95).
    #[serde(rename = "30hz")]
    Hz30,
    /// Turn-based action latency budget (`<= 250.0 ms` action latency).
    Turn,
}

impl BudgetClass {
    /// Target full-frame (or action) latency ceiling in milliseconds.
    #[must_use]
    pub const fn target_frame_ms(self) -> f64 {
        match self {
            Self::Hz60 => 16.7,
            Self::Hz30 => 33.3,
            Self::Turn => 250.0,
        }
    }

    /// Guest p95 CPU execution budget ceiling in milliseconds.
    #[must_use]
    pub const fn max_guest_p95_ms(self) -> f64 {
        match self {
            Self::Hz60 => 10.0,
            Self::Hz30 => 20.0,
            Self::Turn => 150.0,
        }
    }
}

/// Whether hosted remote phase timings were actually measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemotePhaseState {
    /// Remote phase timings were directly observed and reported.
    Measured,
    /// Local/offline or uninstrumented run; all phase fields must be `None`.
    Unknown,
}

/// Runtime fidelity support mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeSupportMode {
    /// Full declared capability support.
    Full,
    /// Degraded fallback mode (e.g., terminal line-mode or reduced audio).
    Degraded,
}

/// Device thermal status matching Android PowerManager / `vm-result-v1.schema.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThermalStatus {
    /// No thermal throttling.
    None,
    /// Light thermal pressure.
    Light,
    /// Moderate thermal pressure.
    Moderate,
    /// Severe thermal throttling.
    Severe,
    /// Critical thermal condition.
    Critical,
    /// Emergency thermal condition.
    Emergency,
    /// Imminent thermal shutdown.
    Shutdown,
}

/// Validation failure returned by telemetry constructors and validators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservabilityError {
    /// Slug was empty.
    EmptySlug,
    /// Slug exceeded [`MAX_METRIC_SLUG_LEN`].
    SlugTooLong {
        /// Observed byte length.
        len: usize,
    },
    /// Slug contained a byte outside `[a-z0-9-_.]`.
    InvalidSlugChar {
        /// Offending character.
        ch: char,
    },
    /// Slug contained a forbidden privacy token.
    ForbiddenSlugToken {
        /// Matched token from [`FORBIDDEN_SLUG_TOKENS`].
        token: &'static str,
    },
    /// A timing or baseline value was negative, `NaN`, or infinite.
    InvalidTiming {
        /// Name of the invalid field.
        field: &'static str,
    },
    /// A host sensor reading was `NaN`, infinite, or outside its physical bounds.
    InvalidSensorReading {
        /// Name of the invalid sensor field.
        field: &'static str,
    },
    /// `wall_equals_cpu_claimed` was erroneously set to `true`.
    WallEqualsCpuClaimed,
    /// A remote phase field was populated while state was `Unknown`.
    UnexpectedRemoteTiming {
        /// Name of the populated field.
        field: &'static str,
    },
    /// `degraded_reason` was empty/whitespace, or `None` while `support_mode` is `Degraded`.
    EmptyDegradedReason,
    /// `fuel_used` exceeded `fuel_limit` without setting `fuel_refused`.
    FuelOverLimitWithoutRefusal,
}

impl fmt::Display for ObservabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySlug => f.write_str("metric slug must not be empty"),
            Self::SlugTooLong { len } => {
                write!(
                    f,
                    "metric slug length {len} exceeds max {MAX_METRIC_SLUG_LEN}"
                )
            }
            Self::InvalidSlugChar { ch } => {
                write!(f, "metric slug contains disallowed character {ch:?}")
            }
            Self::ForbiddenSlugToken { token } => {
                write!(f, "metric slug contains forbidden privacy token {token:?}")
            }
            Self::InvalidTiming { field } => {
                write!(f, "timing field {field:?} must be finite and non-negative")
            }
            Self::InvalidSensorReading { field } => {
                write!(
                    f,
                    "host sensor field {field:?} must be finite and within physical bounds"
                )
            }
            Self::WallEqualsCpuClaimed => {
                f.write_str("remote_phases.wall_equals_cpu_claimed must always be false")
            }
            Self::UnexpectedRemoteTiming { field } => {
                write!(
                    f,
                    "remote_phases.{field} must be None when state is Unknown"
                )
            }
            Self::EmptyDegradedReason => f.write_str(
                "degraded_reason must be non-empty (and is required when support_mode is Degraded)",
            ),
            Self::FuelOverLimitWithoutRefusal => {
                f.write_str("fuel_used exceeds fuel_limit while fuel_refused is false")
            }
        }
    }
}

impl Error for ObservabilityError {}

/// Validated low-cardinality ASCII slug (`[a-z0-9-_.]`, max 64 bytes, privacy-checked).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MetricSlug(String);

impl MetricSlug {
    /// Validate and wrap a low-cardinality metric slug.
    pub fn new(raw: &str) -> Result<Self, ObservabilityError> {
        if raw.is_empty() {
            return Err(ObservabilityError::EmptySlug);
        }
        if raw.len() > MAX_METRIC_SLUG_LEN {
            return Err(ObservabilityError::SlugTooLong { len: raw.len() });
        }
        for ch in raw.chars() {
            let allowed =
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.');
            if !allowed {
                return Err(ObservabilityError::InvalidSlugChar { ch });
            }
        }
        for segment in raw.split(['-', '_', '.']) {
            if let Some(&token) = FORBIDDEN_SLUG_TOKENS.iter().find(|&&tok| segment == tok) {
                return Err(ObservabilityError::ForbiddenSlugToken { token });
            }
        }
        let normalized: String = raw
            .chars()
            .filter(|ch| !matches!(ch, '-' | '_' | '.'))
            .collect();
        if let Some(&token) = FORBIDDEN_COMPOUND_SLUGS
            .iter()
            .find(|&&tok| normalized == tok)
        {
            return Err(ObservabilityError::ForbiddenSlugToken { token });
        }
        Ok(Self(raw.to_owned()))
    }

    /// Borrow the validated slug text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for MetricSlug {
    type Error = ObservabilityError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<MetricSlug> for String {
    fn from(slug: MetricSlug) -> Self {
        slug.0
    }
}

fn validate_nonneg_finite(field: &'static str, value: f64) -> Result<(), ObservabilityError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(ObservabilityError::InvalidTiming { field })
    }
}

/// Per-phase local execution timings in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhaseBreakdown {
    /// End-to-end cold launch duration in milliseconds.
    pub cold_launch_ms: f64,
    /// Guest validation duration before execution.
    pub validate_ms: f64,
    /// Guest compilation duration (`0.0` for pure interpreters).
    pub compile_ms: f64,
    /// Guest frame execution time (mean per frame).
    pub guest_ms: f64,
    /// Guest frame execution p95 time in milliseconds.
    pub guest_p95_ms: f64,
    /// Host/guest ABI boundary overhead.
    pub abi_ms: f64,
    /// Dirty-region/framebuffer copy or presenter render cost.
    pub render_ms: f64,
    /// Snapshot serialization duration.
    pub snapshot_ms: f64,
    /// Snapshot restore duration.
    pub restore_ms: f64,
    /// Input-to-visible-frame latency.
    pub input_to_visible_ms: f64,
}

impl PhaseBreakdown {
    /// Validate that every phase duration is finite and non-negative.
    pub fn validate(&self) -> Result<(), ObservabilityError> {
        validate_nonneg_finite("cold_launch_ms", self.cold_launch_ms)?;
        validate_nonneg_finite("validate_ms", self.validate_ms)?;
        validate_nonneg_finite("compile_ms", self.compile_ms)?;
        validate_nonneg_finite("guest_ms", self.guest_ms)?;
        validate_nonneg_finite("guest_p95_ms", self.guest_p95_ms)?;
        validate_nonneg_finite("abi_ms", self.abi_ms)?;
        validate_nonneg_finite("render_ms", self.render_ms)?;
        validate_nonneg_finite("snapshot_ms", self.snapshot_ms)?;
        validate_nonneg_finite("restore_ms", self.restore_ms)?;
        validate_nonneg_finite("input_to_visible_ms", self.input_to_visible_ms)?;
        Ok(())
    }
}

/// Hosted Worker/DO/D1/queue/network phase timings with wall-vs-CPU honesty.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RemotePhaseBreakdown {
    /// Whether remote timings were actually measured.
    pub state: RemotePhaseState,
    /// Cloudflare Worker phase duration in milliseconds.
    pub worker_ms: Option<f64>,
    /// Durable Object phase duration in milliseconds.
    pub do_ms: Option<f64>,
    /// D1 database query duration in milliseconds.
    pub d1_ms: Option<f64>,
    /// Queue wait duration in milliseconds.
    pub queue_ms: Option<f64>,
    /// Network transport latency in milliseconds.
    pub network_ms: Option<f64>,
    /// Must always remain `false`; wall time is never equated to CPU time.
    pub wall_equals_cpu_claimed: bool,
}

impl RemotePhaseBreakdown {
    /// Construct an honest unmeasured local/offline breakdown.
    #[must_use]
    pub const fn unknown() -> Self {
        Self {
            state: RemotePhaseState::Unknown,
            worker_ms: None,
            do_ms: None,
            d1_ms: None,
            queue_ms: None,
            network_ms: None,
            wall_equals_cpu_claimed: false,
        }
    }

    /// Validate remote-phase honesty and numeric bounds.
    pub fn validate(&self) -> Result<(), ObservabilityError> {
        if self.wall_equals_cpu_claimed {
            return Err(ObservabilityError::WallEqualsCpuClaimed);
        }
        let fields = [
            ("worker_ms", self.worker_ms),
            ("do_ms", self.do_ms),
            ("d1_ms", self.d1_ms),
            ("queue_ms", self.queue_ms),
            ("network_ms", self.network_ms),
        ];
        for (field, value) in fields {
            match (self.state, value) {
                (RemotePhaseState::Unknown, Some(_)) => {
                    return Err(ObservabilityError::UnexpectedRemoteTiming { field });
                }
                (_, Some(ms)) => validate_nonneg_finite(field, ms)?,
                (_, None) => {}
            }
        }
        Ok(())
    }
}

/// Optional whole-device CPU/power/thermal sensor summary (`None` when unmeasured).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct HostSensorSummary {
    /// Hottest CPU/SoC temperature in degrees Celsius (`-40.0..=150.0`), or `None` if unreadable.
    pub cpu_temp_c: Option<f64>,
    /// Whole-device battery discharge power in Watts (`>= 0.0`), or `None` if unavailable/charging.
    pub battery_discharge_w: Option<f64>,
    /// OS-reported thermal status (never inferred from `cpu_temp_c`), or `None` if unavailable.
    pub thermal_status: Option<ThermalStatus>,
}

impl HostSensorSummary {
    /// Construct an honest unmeasured sensor summary where all fields are `None`.
    #[must_use]
    pub const fn unknown() -> Self {
        Self {
            cpu_temp_c: None,
            battery_discharge_w: None,
            thermal_status: None,
        }
    }

    /// Validate that any populated sensor reading is finite and within physical bounds.
    pub fn validate(&self) -> Result<(), ObservabilityError> {
        if let Some(temp) = self.cpu_temp_c
            && (!temp.is_finite() || !(-40.0..=150.0).contains(&temp))
        {
            return Err(ObservabilityError::InvalidSensorReading {
                field: "cpu_temp_c",
            });
        }
        if let Some(power) = self.battery_discharge_w
            && (!power.is_finite() || power < 0.0)
        {
            return Err(ObservabilityError::InvalidSensorReading {
                field: "battery_discharge_w",
            });
        }
        Ok(())
    }
}

/// Result of evaluating [`VmFrameMetrics`] against its [`BudgetClass`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BudgetVerdict {
    /// Evaluated budget class.
    pub budget_class: BudgetClass,
    /// Full-frame or action ceiling in milliseconds.
    pub target_frame_ms: f64,
    /// Guest p95 CPU ceiling in milliseconds.
    pub max_guest_p95_ms: f64,
    /// Whether all budget checks passed without silent tick skips.
    pub passed: bool,
    /// True when `ticks_skipped == 0`.
    pub no_silent_tick_skip: bool,
    /// Observed deadline misses.
    pub deadline_misses: u64,
    /// Whether execution stopped due to fuel refusal.
    pub fuel_refused: bool,
    /// Percentage delta relative to an optional baseline p95 (`None` if unbaselined or zero).
    pub regression_pct: Option<f64>,
}

/// Low-cardinality privacy-safe telemetry snapshot for one VM workload window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VmFrameMetrics {
    /// Build identifier slug.
    pub build_id: MetricSlug,
    /// Runtime identifier slug.
    pub runtime_id: MetricSlug,
    /// System identifier slug (e.g., `chip8`, `wasm4`).
    pub system_id: MetricSlug,
    /// Profile identifier slug (e.g., `default`, `chip8-classic`).
    pub profile_id: MetricSlug,
    /// Execution tier.
    pub tier: TargetTier,
    /// Isolation classification.
    pub isolation: IsolationTag,
    /// Full or degraded runtime support mode.
    pub support_mode: RuntimeSupportMode,
    /// Required non-empty reason when `support_mode` is `Degraded`.
    pub degraded_reason: Option<String>,
    /// Target frame or action latency budget class.
    pub budget_class: BudgetClass,
    /// Local execution phase breakdown.
    pub phases: PhaseBreakdown,
    /// Optional hosted remote phase breakdown.
    pub remote_phases: RemotePhaseBreakdown,
    /// Warm-frame p95 duration in milliseconds.
    pub frame_p95_ms: f64,
    /// Peak linear/working memory footprint in bytes.
    pub peak_memory_bytes: u64,
    /// Maximum fuel consumed in a frame.
    pub fuel_used: u64,
    /// Configured per-frame fuel limit.
    pub fuel_limit: u64,
    /// Observed audio underrun count.
    pub audio_underruns: u64,
    /// Simulation ticks executed.
    pub ticks_executed: u64,
    /// Simulation ticks skipped (must remain `0`).
    pub ticks_skipped: u64,
    /// Observed frame deadline misses.
    pub deadline_misses: u64,
    /// Whether the runtime refused execution due to fuel exhaustion.
    pub fuel_refused: bool,
    /// Optional process CPU-to-wall-time ratio (`None` when unmeasured; never synthesized).
    #[serde(default)]
    pub cpu_wall_ratio: Option<f64>,
    /// Optional whole-device CPU/power/thermal sensor summary (`None` when unmeasured).
    #[serde(default)]
    pub host_sensors: Option<HostSensorSummary>,
}

impl VmFrameMetrics {
    /// Validate all privacy, cardinality, numeric, sensor, and remote-phase invariants.
    pub fn validate(&self) -> Result<(), ObservabilityError> {
        self.phases.validate()?;
        self.remote_phases.validate()?;
        validate_nonneg_finite("frame_p95_ms", self.frame_p95_ms)?;
        if let Some(ratio) = self.cpu_wall_ratio {
            validate_nonneg_finite("cpu_wall_ratio", ratio)?;
        }
        if let Some(sensors) = &self.host_sensors {
            sensors.validate()?;
        }
        if self.support_mode == RuntimeSupportMode::Degraded && self.degraded_reason.is_none() {
            return Err(ObservabilityError::EmptyDegradedReason);
        }
        if let Some(reason) = &self.degraded_reason
            && reason.trim().is_empty()
        {
            return Err(ObservabilityError::EmptyDegradedReason);
        }
        if self.fuel_used > self.fuel_limit && !self.fuel_refused {
            return Err(ObservabilityError::FuelOverLimitWithoutRefusal);
        }
        Ok(())
    }

    /// Evaluate budget compliance and optional regression delta against a baseline p95.
    pub fn evaluate_budget(
        &self,
        baseline_p95_ms: Option<f64>,
    ) -> Result<BudgetVerdict, ObservabilityError> {
        self.validate()?;
        let regression_pct = match baseline_p95_ms {
            Some(base) => {
                validate_nonneg_finite("baseline_p95_ms", base)?;
                (base > 0.0).then_some(((self.frame_p95_ms - base) / base) * 100.0)
            }
            None => None,
        };
        let target_frame_ms = self.budget_class.target_frame_ms();
        let max_guest_p95_ms = self.budget_class.max_guest_p95_ms();
        let no_silent_tick_skip = self.ticks_skipped == 0;
        let passed = self.frame_p95_ms <= target_frame_ms
            && self.phases.guest_p95_ms <= max_guest_p95_ms
            && no_silent_tick_skip
            && !self.fuel_refused
            && self.audio_underruns == 0;

        Ok(BudgetVerdict {
            budget_class: self.budget_class,
            target_frame_ms,
            max_guest_p95_ms,
            passed,
            no_silent_tick_skip,
            deadline_misses: self.deadline_misses,
            fuel_refused: self.fuel_refused,
            regression_pct,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sample_metrics() -> Result<VmFrameMetrics, ObservabilityError> {
        Ok(VmFrameMetrics {
            build_id: MetricSlug::new("builtin-wasm4-v1")?,
            runtime_id: MetricSlug::new("wasmtime-49")?,
            system_id: MetricSlug::new("wasm4")?,
            profile_id: MetricSlug::new("default")?,
            tier: TargetTier::WasmtimeAot,
            isolation: IsolationTag::Isolated,
            support_mode: RuntimeSupportMode::Full,
            degraded_reason: None,
            budget_class: BudgetClass::Hz60,
            phases: PhaseBreakdown {
                cold_launch_ms: 2.0,
                validate_ms: 0.2,
                compile_ms: 1.5,
                guest_ms: 1.2,
                guest_p95_ms: 1.8,
                abi_ms: 0.1,
                render_ms: 0.4,
                snapshot_ms: 0.3,
                restore_ms: 0.1,
                input_to_visible_ms: 2.1,
            },
            remote_phases: RemotePhaseBreakdown::unknown(),
            frame_p95_ms: 4.5,
            peak_memory_bytes: 65_536,
            fuel_used: 160,
            fuel_limit: 10_000_000,
            audio_underruns: 0,
            ticks_executed: 120,
            ticks_skipped: 0,
            deadline_misses: 0,
            fuel_refused: false,
            cpu_wall_ratio: None,
            host_sensors: None,
        })
    }

    #[test]
    // Oracle: MetricSlug privacy/cardinality contract rejects forbidden tokens,
    // uppercase/spaces, empty strings, and lengths > 64.
    fn slug_rejects_forbidden_tokens_and_invalid_chars() {
        assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));
        let long = "a".repeat(MAX_METRIC_SLUG_LEN + 1);
        assert_eq!(
            MetricSlug::new(&long),
            Err(ObservabilityError::SlugTooLong {
                len: MAX_METRIC_SLUG_LEN + 1
            })
        );
        assert!(matches!(
            MetricSlug::new("BadSlug"),
            Err(ObservabilityError::InvalidSlugChar { ch: 'B' })
        ));
        for &tok in FORBIDDEN_SLUG_TOKENS {
            let candidate = format!("vm-{tok}-1");
            assert_eq!(
                MetricSlug::new(&candidate),
                Err(ObservabilityError::ForbiddenSlugToken { token: tok })
            );
        }
        // Reject exact compound forms with or without delimiters.
        for rejected in [
            "rom-dump",
            "api-key",
            "api.key",
            "user-id",
            "rombytes",
            "save.payload",
            "auth-header",
            "auth_header",
            "private-key",
            "session.token",
        ] {
            assert!(
                matches!(
                    MetricSlug::new(rejected),
                    Err(ObservabilityError::ForbiddenSlugToken { .. })
                ),
                "expected rejection for {rejected}"
            );
        }
        // Accept benign slugs containing forbidden tokens only as inner substrings.
        for accepted in [
            "chip8-classic_v1.0",
            "chrome-wasm",
            "chromium",
            "keypad",
            "hex-keypad-16",
            "autosave",
            "from-host",
        ] {
            assert!(
                MetricSlug::new(accepted).is_ok(),
                "expected acceptance for {accepted}"
            );
        }
    }

    #[test]
    // Oracle: RemotePhaseBreakdown invariant forbids wall_equals_cpu_claimed=true
    // and forbids any populated timing when state is Unknown.
    fn remote_phase_honesty_enforced() {
        let mut remote = RemotePhaseBreakdown::unknown();
        assert!(remote.validate().is_ok());
        remote.wall_equals_cpu_claimed = true;
        assert_eq!(
            remote.validate(),
            Err(ObservabilityError::WallEqualsCpuClaimed)
        );
        remote.wall_equals_cpu_claimed = false;
        remote.worker_ms = Some(1.0);
        assert_eq!(
            remote.validate(),
            Err(ObservabilityError::UnexpectedRemoteTiming { field: "worker_ms" })
        );
        remote.state = RemotePhaseState::Measured;
        assert!(remote.validate().is_ok());
    }

    #[test]
    // Oracle: BudgetClass thresholds (60Hz: 16.7/10.0, 30Hz: 33.3/20.0, turn: 250.0/150.0)
    // and silent tick skip refusal govern evaluate_budget().
    fn evaluate_budget_enforces_classes_and_no_silent_skip() -> Result<(), ObservabilityError> {
        let mut m = sample_metrics()?;
        let ok = m.evaluate_budget(Some(4.0))?;
        assert!(ok.passed);
        assert!(ok.no_silent_tick_skip);
        assert!(
            ok.regression_pct
                .is_some_and(|pct| (pct - 12.5).abs() < 1e-9)
        );

        m.ticks_skipped = 1;
        let skipped = m.evaluate_budget(None)?;
        assert!(!skipped.passed);
        assert!(!skipped.no_silent_tick_skip);

        m.ticks_skipped = 0;
        m.phases.guest_ms = 2.0;
        m.phases.guest_p95_ms = 10.5;
        assert!(!m.evaluate_budget(None)?.passed);

        m.budget_class = BudgetClass::Hz30;
        m.frame_p95_ms = 25.0;
        m.phases.guest_ms = 18.0;
        m.phases.guest_p95_ms = 19.5;
        assert!(m.evaluate_budget(None)?.passed);

        m.budget_class = BudgetClass::Turn;
        m.frame_p95_ms = 200.0;
        m.phases.guest_ms = 120.0;
        m.phases.guest_p95_ms = 140.0;
        assert!(m.evaluate_budget(None)?.passed);
        Ok(())
    }

    #[test]
    // Oracle: Missing/empty degraded_reason (when Degraded or Some) and unflagged
    // fuel overrun must fail closed.
    fn validation_rejects_empty_degraded_reason_and_unflagged_fuel_overrun()
    -> Result<(), ObservabilityError> {
        let mut m = sample_metrics()?;
        m.support_mode = RuntimeSupportMode::Degraded;
        assert_eq!(m.validate(), Err(ObservabilityError::EmptyDegradedReason));

        m.degraded_reason = Some("   ".to_owned());
        assert_eq!(m.validate(), Err(ObservabilityError::EmptyDegradedReason));

        m.degraded_reason = Some("line-mode terminal".to_owned());
        m.fuel_used = m.fuel_limit + 1;
        assert_eq!(
            m.validate(),
            Err(ObservabilityError::FuelOverLimitWithoutRefusal)
        );
        m.fuel_refused = true;
        assert!(m.validate().is_ok());
        assert!(!m.evaluate_budget(None)?.passed);
        Ok(())
    }

    #[test]
    // Oracle: cpu_wall_ratio and HostSensorSummary enforce finite physical bounds,
    // keep None when unmeasured, preserve wall_equals_cpu_claimed == false, and
    // deserialize cleanly when omitted from older JSON payloads.
    fn cpu_wall_ratio_and_host_sensors_enforce_honesty_and_bounds() -> Result<(), ObservabilityError>
    {
        let mut m = sample_metrics()?;
        assert!(m.validate().is_ok());

        m.cpu_wall_ratio = Some(0.0);
        assert!(m.validate().is_ok());
        m.cpu_wall_ratio = Some(1.42);
        assert!(m.validate().is_ok());
        for bad in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            m.cpu_wall_ratio = Some(bad);
            assert_eq!(
                m.validate(),
                Err(ObservabilityError::InvalidTiming {
                    field: "cpu_wall_ratio",
                })
            );
        }
        m.cpu_wall_ratio = Some(0.85);

        assert_eq!(HostSensorSummary::unknown().validate(), Ok(()));
        m.host_sensors = Some(HostSensorSummary {
            cpu_temp_c: Some(54.5),
            battery_discharge_w: Some(2.75),
            thermal_status: Some(ThermalStatus::Light),
        });
        assert!(m.validate().is_ok());

        for bad_temp in [-40.1, 150.1, f64::NAN, f64::INFINITY] {
            m.host_sensors = Some(HostSensorSummary {
                cpu_temp_c: Some(bad_temp),
                battery_discharge_w: None,
                thermal_status: None,
            });
            assert_eq!(
                m.validate(),
                Err(ObservabilityError::InvalidSensorReading {
                    field: "cpu_temp_c",
                })
            );
        }
        for bad_power in [-0.001, f64::NAN, f64::INFINITY] {
            m.host_sensors = Some(HostSensorSummary {
                cpu_temp_c: Some(42.0),
                battery_discharge_w: Some(bad_power),
                thermal_status: None,
            });
            assert_eq!(
                m.validate(),
                Err(ObservabilityError::InvalidSensorReading {
                    field: "battery_discharge_w",
                })
            );
        }

        // Preserve remote_phases.wall_equals_cpu_claimed == false invariant even with sensors set.
        m.host_sensors = Some(HostSensorSummary::unknown());
        m.remote_phases.wall_equals_cpu_claimed = true;
        assert_eq!(m.validate(), Err(ObservabilityError::WallEqualsCpuClaimed));
        m.remote_phases.wall_equals_cpu_claimed = false;

        // Backward-compatible deserialization when optional fields are omitted.
        let mut val = serde_json::to_value(&m).expect("serialize VmFrameMetrics");
        let obj = val.as_object_mut().expect("JSON object");
        obj.remove("cpu_wall_ratio");
        obj.remove("host_sensors");
        let decoded: VmFrameMetrics =
            serde_json::from_value(val).expect("deserialize legacy VmFrameMetrics");
        assert_eq!(decoded.cpu_wall_ratio, None);
        assert_eq!(decoded.host_sensors, None);
        assert!(decoded.validate().is_ok());
        Ok(())
    }

    proptest! {
        #[test]
        // Oracle: Any generated valid slug contains only [a-z0-9-_.] and rejects
        // forbidden tokens on segment boundaries or as exact delimiter-stripped compounds.
        fn prop_valid_slug_invariants(raw in "[a-z0-9_.-]{1,64}") {
            let has_segment_token = raw
                .split(['-', '_', '.'])
                .any(|seg| FORBIDDEN_SLUG_TOKENS.contains(&seg));
            let normalized: String = raw
                .chars()
                .filter(|ch| !matches!(ch, '-' | '_' | '.'))
                .collect();
            let has_compound = FORBIDDEN_COMPOUND_SLUGS.contains(&normalized.as_str());
            let has_forbidden = has_segment_token || has_compound;
            let res = MetricSlug::new(&raw);
            if has_forbidden {
                let is_forbidden = matches!(res, Err(ObservabilityError::ForbiddenSlugToken { .. }));
                prop_assert!(is_forbidden);
            } else {
                prop_assert!(res.is_ok());
            }
        }

        #[test]
        // Oracle: PhaseBreakdown::validate accepts iff guest_ms and guest_p95_ms are finite and >= 0.
        fn prop_guest_timing_finite_nonneg(
            guest_ms in prop_oneof![-1000.0_f64..1000.0_f64, prop::num::f64::ANY],
            guest_p95_ms in prop_oneof![-1000.0_f64..1000.0_f64, prop::num::f64::ANY],
        ) {
            let Ok(mut m) = sample_metrics() else {
                return Err(TestCaseError::fail("sample_metrics failed"));
            };
            m.phases.guest_ms = guest_ms;
            m.phases.guest_p95_ms = guest_p95_ms;
            let res = m.validate();
            if !guest_ms.is_finite() || guest_ms < 0.0 {
                prop_assert_eq!(
                    res,
                    Err(ObservabilityError::InvalidTiming { field: "guest_ms" })
                );
            } else if !guest_p95_ms.is_finite() || guest_p95_ms < 0.0 {
                prop_assert_eq!(
                    res,
                    Err(ObservabilityError::InvalidTiming {
                        field: "guest_p95_ms",
                    })
                );
            } else {
                prop_assert!(res.is_ok());
            }
        }

        #[test]
        // Oracle: RemotePhaseBreakdown Unknown state rejects any Some(_) timing field.
        fn prop_remote_unknown_rejects_any_timing(worker in any::<Option<u32>>()) {
            let remote = RemotePhaseBreakdown {
                state: RemotePhaseState::Unknown,
                worker_ms: worker.map(f64::from),
                do_ms: None,
                d1_ms: None,
                queue_ms: None,
                network_ms: None,
                wall_equals_cpu_claimed: false,
            };
            prop_assert_eq!(remote.validate().is_ok(), worker.is_none());
        }
    }
}
