//! Rust time-source policy lint (issue #25448).
//!
//! Oracles: `std::time::SystemTime` is a wall clock — it can
//! step backwards or forwards under NTP correction, leap
//! smearing, or a manual change — so an elapsed-duration
//! measurement taken as the difference of two `SystemTime`
//! reads can be negative or wildly wrong, and
//! `duration_since` on it returns `Err(SystemTimeError)`.
//! `std::time::Instant` is monotonic and exists exactly for
//! timeout/backoff/elapsed measurement. The mirror-image bug
//! is `.duration_since(UNIX_EPOCH).unwrap()` (or the equivalent
//! on any two SystemTimes): a clock set before the epoch makes
//! it panic in production code; the `SystemTimeError` must be
//! handled — fall back, saturate, or propagate — never unwrapped.

/// What a time value is used for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimePurpose {
    /// Measuring elapsed time: timeouts, backoff, deadlines.
    DurationMeasurement,
    /// Stamping a wall-clock point in time for display/storage.
    WallClockTimestamp,
}

/// Which clock the code reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeSource {
    Instant,
    SystemTime,
}

/// How a `duration_since(UNIX_EPOCH)` result is consumed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EpochExtraction {
    /// The code never extracts an epoch duration.
    None,
    /// `.duration_since(UNIX_EPOCH).unwrap()` — panics on
    /// `SystemTimeError` (a pre-epoch clock).
    Unwrap,
    /// The `Result` is handled: fallback, saturation, or `?`.
    Handled,
}

/// One time read in the audited code, reduced to policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeUse {
    pub name: String,
    pub purpose: TimePurpose,
    pub source: TimeSource,
    pub epoch_extraction: EpochExtraction,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeRule {
    /// Elapsed durations measured with the non-monotonic wall
    /// clock instead of `Instant`.
    DurationMeasuredWithSystemTime,
    /// A `duration_since` result is unwrapped, so a
    /// `SystemTimeError` becomes a panic.
    UnwrapOnEpochDuration,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeFinding {
    pub rule: TimeRule,
    pub detail: String,
}

/// Lint one time read.
#[must_use]
pub fn lint_time_use(u: &TimeUse) -> Vec<TimeFinding> {
    let mut out = Vec::new();
    if u.purpose == TimePurpose::DurationMeasurement && u.source == TimeSource::SystemTime {
        out.push(TimeFinding {
            rule: TimeRule::DurationMeasuredWithSystemTime,
            detail: format!(
                "{}: elapsed durations must be measured with Instant, not the non-monotonic SystemTime wall clock",
                u.name
            ),
        });
    }
    if u.epoch_extraction == EpochExtraction::Unwrap {
        out.push(TimeFinding {
            rule: TimeRule::UnwrapOnEpochDuration,
            detail: format!(
                "{}: duration_since(...).unwrap() panics on SystemTimeError; handle the error instead",
                u.name
            ),
        });
    }
    out
}

/// Lint a whole audit set.
#[must_use]
pub fn lint_time_uses(us: &[TimeUse]) -> Vec<TimeFinding> {
    us.iter().flat_map(lint_time_use).collect()
}
