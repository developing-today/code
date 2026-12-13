//! Prometheus Pushgateway telemetry teardown helpers (issue #24981).
//!
//! Oracles: the Pushgateway README / Prometheus docs — a batch job
//! that pushed metrics under a grouping key removes them again with
//! `DELETE /metrics/job/<job>/<label_name>/<label_value>/...`; the
//! `job` label is mandatory and every other grouping label must be
//! present in the delete path exactly as it was in the push path.
//! A label value that is empty or contains `/` cannot travel as a
//! plain path segment: Pushgateway then expects the label name
//! suffixed with `@base64` and the value encoded in URL-safe base64
//! without padding. `push_time_seconds` is the gauge Pushgateway
//! itself sets to the last push timestamp, so the staleness of a
//! batch job's telemetry is `time() - push_time_seconds`, and the
//! alerting idiom is a threshold on exactly that expression.
//!
//! The helpers work on typed values rather than a live HTTP client
//! so teardown plans and alert rules can be tested in the crate's
//! normal test path.

/// Errors building a teardown path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TeardownError {
    /// The job name is empty; Pushgateway requires a `job` label.
    EmptyJob,
    /// A grouping label name is empty or contains characters that
    /// can never appear in a Prometheus label name.
    InvalidLabelName(String),
    /// The same grouping label appears twice.
    DuplicateLabel(String),
}

/// One grouping label of a pushed series set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroupingLabel {
    pub name: String,
    pub value: String,
}

/// A fully-built teardown request: issue `DELETE` against `url`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TeardownRequest {
    pub method: &'static str,
    pub url: String,
}

fn is_label_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Percent-encode one path segment: everything outside the RFC 3986
/// unreserved set (`A-Z a-z 0-9 - _ . ~`) is `%XX`-encoded, so a
/// value can never smuggle an extra path segment or query string.
fn encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// URL-safe base64 without padding, as Pushgateway expects after a
/// `@base64` label-name suffix.
fn base64url_nopad(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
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

/// Append one label (name + value) to a Pushgateway path, switching
/// to the `@base64` form when the value is empty or contains `/`.
fn push_label_path(path: &mut String, name: &str, value: &str) {
    if value.is_empty() || value.contains('/') {
        path.push('/');
        path.push_str(name);
        path.push_str("@base64");
        path.push('/');
        path.push_str(&base64url_nopad(value));
    } else {
        path.push('/');
        path.push_str(name);
        path.push('/');
        path.push_str(&encode_segment(value));
    }
}

/// Build the teardown request deleting every series pushed under
/// `job` + `grouping` from the Pushgateway at `base` (no trailing
/// slash handling needed: a trailing `/` on `base` is trimmed).
///
/// The job travels as the `job` label, first in the path, exactly as
/// Pushgateway requires; grouping labels follow in caller order.
pub fn teardown_request(
    base: &str,
    job: &str,
    grouping: &[GroupingLabel],
) -> Result<TeardownRequest, TeardownError> {
    if job.is_empty() {
        return Err(TeardownError::EmptyJob);
    }
    let mut seen: Vec<&str> = Vec::with_capacity(grouping.len());
    for label in grouping {
        if !is_label_name(&label.name) {
            return Err(TeardownError::InvalidLabelName(label.name.clone()));
        }
        if seen.contains(&label.name.as_str()) {
            return Err(TeardownError::DuplicateLabel(label.name.clone()));
        }
        seen.push(label.name.as_str());
    }
    let mut url = String::from(base.trim_end_matches('/'));
    url.push_str("/metrics");
    push_label_path(&mut url, "job", job);
    for label in grouping {
        push_label_path(&mut url, &label.name, &label.value);
    }
    Ok(TeardownRequest {
        method: "DELETE",
        url,
    })
}

/// Seconds since the last successful push, from the Pushgateway's
/// own `push_time_seconds` gauge. `None` when the gauge is absent or
/// not a finite, non-negative timestamp; a push timestamp in the
/// future (clock skew) clamps to 0 rather than going negative.
pub fn staleness_seconds(now_seconds: f64, push_time_seconds: Option<f64>) -> Option<f64> {
    let pushed = push_time_seconds?;
    if !pushed.is_finite() || pushed < 0.0 || !now_seconds.is_finite() {
        return None;
    }
    Some((now_seconds - pushed).max(0.0))
}

/// Whether a job's telemetry is stale: no recorded push at all is
/// stale; otherwise staleness must strictly exceed `threshold_secs`.
pub fn is_stale(now_seconds: f64, push_time_seconds: Option<f64>, threshold_secs: f64) -> bool {
    match staleness_seconds(now_seconds, push_time_seconds) {
        None => true,
        Some(age) => age > threshold_secs,
    }
}

/// The PromQL expression behind the staleness alert for one job:
/// `time() - push_time_seconds{job="<job>"}`.
pub fn staleness_expression(job: &str) -> String {
    let escaped = job.replace('\\', "\\\\").replace('"', "\\\"");
    format!("time() - push_time_seconds{{job=\"{escaped}\"}}")
}

/// Render a Prometheus alerting rule that fires when a batch job's
/// pushed telemetry has not been refreshed within `threshold_secs`
/// — the leftover-series symptom a missed teardown leaves behind.
pub fn staleness_alert_rule(job: &str, threshold_secs: u64) -> String {
    format!(
        "- alert: PushgatewayStalePush\n  expr: {expr} > {threshold}\n  for: 1m\n  labels:\n    severity: warning\n  annotations:\n    summary: \"batch job {job} telemetry is stale (no push for > {threshold}s); teardown may have been missed\"\n",
        expr = staleness_expression(job),
        threshold = threshold_secs,
        job = job,
    )
}
