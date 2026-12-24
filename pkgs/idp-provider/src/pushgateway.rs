//! Pushgateway telemetry teardown + staleness helpers (#24981).
//!
//! Batch jobs push to a Prometheus Pushgateway under a grouping key
//! (`job` plus instance/label pairs) and the series linger after the
//! job exits — the gateway never expires them. Completion therefore
//! needs an explicit teardown: `DELETE /metrics/job/<job>[/<name>/
//! <value>...]`, which removes exactly the series carrying that
//! grouping key. The second half of the lifecycle is detection: a
//! job that died before teardown leaves stale series behind, which
//! the alert `time() - push_time_seconds > <threshold>` catches
//! because `push_time_seconds` is the gateway-stamped time of the
//! last push for the grouping key.
//!
//! This module is transport-free: it builds the DELETE request path
//! (with the gateway's `@base64` escaping for label values that
//! contain `/`) and evaluates staleness the same way the alert
//! expression does, so both sides are unit-testable without a live
//! gateway. Oracles: the Pushgateway HTTP API (grouping-key delete
//! semantics; label names must be valid Prometheus identifiers) and
//! the alert expression shape above.

/// Errors building a teardown path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushgatewayError {
    EmptyJob,
    InvalidLabelName(String),
    EmptyLabelValue(String),
    DuplicateLabel(String),
}

impl std::fmt::Display for PushgatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyJob => write!(f, "job name must not be empty"),
            Self::InvalidLabelName(n) => write!(f, "invalid label name: {n:?}"),
            Self::EmptyLabelValue(n) => write!(f, "label {n:?} must have a non-empty value"),
            Self::DuplicateLabel(n) => write!(f, "duplicate label name: {n:?}"),
        }
    }
}

impl std::error::Error for PushgatewayError {}

fn is_valid_label_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

const B64URL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding (the alphabet the gateway's `@base64`
/// escaping uses).
fn base64url_nopad(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64URL[(n >> 18) as usize & 63] as char);
        out.push(B64URL[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(B64URL[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL[n as usize & 63] as char);
        }
    }
    out
}

/// Escape one path segment. Values without `/` pass through
/// unchanged; a value containing `/` cannot be a literal segment
/// (it would change the grouping-key arity), so the caller-visible
/// form is the `@base64` marker plus the base64url encoding.
pub fn escape_segment(value: &str) -> String {
    if value.contains('/') {
        format!("@base64{}", base64url_nopad(value.as_bytes()))
    } else {
        value.to_string()
    }
}

/// A grouping key: a job plus ordered label pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupingKey {
    pub job: String,
    pub labels: Vec<(String, String)>,
}

impl GroupingKey {
    pub fn new(job: &str, labels: &[(&str, &str)]) -> Result<Self, PushgatewayError> {
        if job.trim().is_empty() {
            return Err(PushgatewayError::EmptyJob);
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut pairs = Vec::new();
        for (name, value) in labels {
            if !is_valid_label_name(name) {
                return Err(PushgatewayError::InvalidLabelName(name.to_string()));
            }
            if value.is_empty() {
                return Err(PushgatewayError::EmptyLabelValue(name.to_string()));
            }
            if seen.contains(name) {
                return Err(PushgatewayError::DuplicateLabel(name.to_string()));
            }
            seen.push(name);
            pairs.push((name.to_string(), value.to_string()));
        }
        Ok(Self {
            job: job.to_string(),
            labels: pairs,
        })
    }

    /// The `/metrics/...` path for this grouping key.
    pub fn metrics_path(&self) -> String {
        let mut path = format!("/metrics/job/{}", escape_segment(&self.job));
        for (name, value) in &self.labels {
            path.push('/');
            path.push_str(name);
            path.push('/');
            path.push_str(&escape_segment(value));
        }
        path
    }

    /// The teardown request issued on batch completion: an HTTP
    /// DELETE against the grouping-key path.
    pub fn teardown_request(&self) -> TeardownRequest {
        TeardownRequest {
            method: "DELETE",
            path: self.metrics_path(),
        }
    }
}

/// A transport-free description of the teardown HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeardownRequest {
    pub method: &'static str,
    pub path: String,
}

/// Staleness verdict for one grouping key, mirroring the alert
/// expression `time() - push_time_seconds > threshold`.
#[derive(Debug, Clone, PartialEq)]
pub enum Staleness {
    /// Within the threshold: no alert.
    Fresh { age_seconds: f64 },
    /// Past the threshold: the alert fires.
    Stale { age_seconds: f64 },
    /// The gateway has no `push_time_seconds` for the key at all:
    /// nothing was ever pushed (or teardown already removed it) —
    /// the alert expression has no series to fire on.
    NeverPushed,
    /// `push_time_seconds` is in the future: clock skew between the
    /// gateway and the evaluator; the age would be negative, so the
    /// alert must not treat it as fresh evidence of health.
    ClockSkew { ahead_seconds: f64 },
}

/// Evaluate staleness at `now_seconds` (seconds since the epoch,
/// the `time()` of the alert expression).
pub fn evaluate_staleness(
    now_seconds: f64,
    push_time_seconds: Option<f64>,
    threshold_seconds: f64,
) -> Staleness {
    let pushed = match push_time_seconds {
        None => return Staleness::NeverPushed,
        Some(t) => t,
    };
    let age = now_seconds - pushed;
    if age < 0.0 {
        return Staleness::ClockSkew {
            ahead_seconds: -age,
        };
    }
    if age > threshold_seconds {
        Staleness::Stale { age_seconds: age }
    } else {
        Staleness::Fresh { age_seconds: age }
    }
}

/// Render the alert expression for a threshold, e.g.
/// `time() - push_time_seconds > 300`.
pub fn staleness_alert_expression(threshold_seconds: u64) -> String {
    format!("time() - push_time_seconds > {threshold_seconds}")
}

/// Whether the alert fires for this verdict.
pub fn alerts(staleness: &Staleness) -> bool {
    matches!(staleness, Staleness::Stale { .. })
}
