//! OpenMetrics 1.0 exposition conformance (code#24956).
//!
//! Models the wire rules an OpenMetrics 1.0 exposition must satisfy
//! and a validator a scrape target (or a test) can check them with:
//!
//! * **Content type.** An OpenMetrics exposition is served as
//!   `application/openmetrics-text; version=1.0.0; charset=utf-8`.
//!   Anything else — a missing version parameter, the legacy
//!   Prometheus `text/plain` type — is not an OpenMetrics 1.0
//!   exposition.
//! * **Framing.** Lines are terminated by a single LF. CR or CRLF
//!   framing is a conformance failure, and the exposition ends with
//!   a line containing exactly `# EOF` followed by LF; nothing may
//!   follow it.
//! * **`_created` series.** Every counter and histogram family
//!   carries a `<name>_created` sample holding the family's creation
//!   timestamp (seconds since the epoch, fractional allowed). A
//!   family of those kinds without `_created` is incomplete.
//! * **Exemplar budgets.** An exemplar's label values are budgeted
//!   at 128 UTF-8 code points in total. The budget counts code
//!   points, not bytes: a 128-code-point value written in a
//!   multi-byte encoding is within budget even though its byte
//!   length is larger.

/// The only content type an OpenMetrics 1.0 exposition may carry.
pub const CONTENT_TYPE: &str = "application/openmetrics-text; version=1.0.0; charset=utf-8";

/// Maximum total size of one exemplar's label values, in UTF-8
/// code points.
pub const MAX_EXEMPLAR_CODE_POINTS: usize = 128;

/// Whether a response content type is the OpenMetrics 1.0 type.
/// Parameters must match exactly; whitespace around `;` is ignored.
pub fn is_openmetrics_content_type(content_type: &str) -> bool {
    let parts: Vec<&str> = content_type.split(';').map(|p| p.trim()).collect();
    parts.len() == 3
        && parts[0] == "application/openmetrics-text"
        && parts[1] == "version=1.0.0"
        && parts[2] == "charset=utf-8"
}

/// The kind of a metric family, per the OpenMetrics type names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricKind {
    Counter,
    Gauge,
    Histogram,
    Summary,
    StateSet,
    Info,
    GaugeHistogram,
    Unknown,
}

impl MetricKind {
    /// The `# TYPE` name of the kind.
    pub fn type_name(self) -> &'static str {
        match self {
            MetricKind::Counter => "counter",
            MetricKind::Gauge => "gauge",
            MetricKind::Histogram => "histogram",
            MetricKind::Summary => "summary",
            MetricKind::StateSet => "stateset",
            MetricKind::Info => "info",
            MetricKind::GaugeHistogram => "gaugehistogram",
            MetricKind::Unknown => "unknown",
        }
    }

    /// Whether families of this kind must carry a `_created` sample.
    pub fn requires_created(self) -> bool {
        matches!(
            self,
            MetricKind::Counter
                | MetricKind::Histogram
                | MetricKind::Summary
                | MetricKind::GaugeHistogram
        )
    }
}

/// One exemplar attached to a sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Exemplar {
    pub labels: Vec<(String, String)>,
    pub value: f64,
    pub timestamp: Option<f64>,
}

impl Exemplar {
    /// Total size of the exemplar's label values in UTF-8 code
    /// points — the quantity the 128-code-point budget applies to.
    pub fn label_value_code_points(&self) -> usize {
        self.labels.iter().map(|(_, v)| v.chars().count()).sum()
    }

    /// Whether the exemplar is within its code-point budget.
    pub fn within_budget(&self) -> bool {
        self.label_value_code_points() <= MAX_EXEMPLAR_CODE_POINTS
    }
}

/// One sample of a metric family.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub name: String,
    pub labels: Vec<(String, String)>,
    pub value: f64,
    pub timestamp: Option<f64>,
    pub exemplar: Option<Exemplar>,
}

/// One metric family: its `# TYPE` kind plus its samples. Counter
/// samples are rendered under the `<name>_total` series; the
/// creation timestamp, when set, is rendered as `<name>_created`.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricFamily {
    pub name: String,
    pub kind: MetricKind,
    pub help: String,
    pub created: Option<f64>,
    pub samples: Vec<Sample>,
}

fn escape_label_value(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
}

fn render_labels(labels: &[(String, String)], out: &mut String) {
    if labels.is_empty() {
        return;
    }
    out.push('{');
    for (i, (name, value)) in labels.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(name);
        out.push_str("=\"");
        escape_label_value(value, out);
        out.push('"');
    }
    out.push('}');
}

fn render_sample(sample: &Sample, out: &mut String) {
    out.push_str(&sample.name);
    render_labels(&sample.labels, out);
    out.push(' ');
    out.push_str(&format!("{}", sample.value));
    if let Some(ts) = sample.timestamp {
        out.push(' ');
        out.push_str(&format!("{}", ts));
    }
    if let Some(ex) = &sample.exemplar {
        out.push_str(" #");
        render_labels(&ex.labels, out);
        out.push(' ');
        out.push_str(&format!("{}", ex.value));
        if let Some(ts) = ex.timestamp {
            out.push(' ');
            out.push_str(&format!("{}", ts));
        }
    }
    out.push('\n');
}

/// Render families as an OpenMetrics 1.0 exposition: LF framing
/// throughout, `# HELP` / `# TYPE` headers, counter samples under
/// `_total` with a `_created` sample when a creation timestamp is
/// known, and the terminating `# EOF` line.
pub fn render(families: &[MetricFamily]) -> String {
    let mut out = String::new();
    for family in families {
        out.push_str("# HELP ");
        out.push_str(&family.name);
        out.push(' ');
        out.push_str(&family.help.replace('\\', "\\\\").replace('\n', "\\n"));
        out.push('\n');
        out.push_str("# TYPE ");
        out.push_str(&family.name);
        out.push(' ');
        out.push_str(family.kind.type_name());
        out.push('\n');
        for sample in &family.samples {
            render_sample(sample, &mut out);
        }
        if family.kind.requires_created() {
            if let Some(created) = family.created {
                out.push_str(&family.name);
                out.push_str("_created ");
                out.push_str(&format!("{}", created));
                out.push('\n');
            }
        }
    }
    out.push_str("# EOF\n");
    out
}

/// A single conformance failure found in an exposition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// The text contains a CR: framing is not LF-only.
    CrFraming,
    /// The exposition does not end with the `# EOF` line.
    MissingEof,
    /// Content follows the `# EOF` line.
    TrailingAfterEof,
    /// A counter/histogram/summary family has no `_created` sample.
    MissingCreated { family: String },
    /// An exemplar exceeds the 128-code-point label-value budget.
    ExemplarOverBudget { sample: String, code_points: usize },
}

/// Parse the exemplar (if any) trailing a sample line and return
/// its label values' total code points. Lines without a well-formed
/// exemplar yield `None`.
fn exemplar_code_points(line: &str) -> Option<usize> {
    let marker = line.rfind(" #")?;
    let rest = &line[marker + 2..];
    let open = rest.find('{')?;
    let close = rest.find('}')?;
    if close < open {
        return None;
    }
    let inner = &rest[open + 1..close];
    let mut total = 0usize;
    for pair in inner.split(',') {
        let mut kv = pair.splitn(2, '=');
        let _name = kv.next()?;
        let raw = kv.next()?.trim().trim_matches('"');
        // Count code points of the unescaped value: an escape
        // sequence stands for one code point.
        let mut count = 0usize;
        let mut chars = raw.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                let _ = chars.next();
            }
            count += 1;
        }
        total += count;
    }
    Some(total)
}

/// Validate an exposition body against the OpenMetrics 1.0 rules
/// modelled here. Returns every violation found, in line order.
pub fn validate(text: &str) -> Result<(), Vec<Violation>> {
    let mut violations = Vec::new();
    if text.contains('\r') {
        violations.push(Violation::CrFraming);
    }
    let mut types: Vec<(String, MetricKind)> = Vec::new();
    let mut created_seen: Vec<String> = Vec::new();
    let mut eof_seen = false;
    for line in text.split('\n') {
        if eof_seen {
            if !line.is_empty() {
                violations.push(Violation::TrailingAfterEof);
            }
            continue;
        }
        if line == "# EOF" {
            eof_seen = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            let mut parts = rest.split_whitespace();
            if let (Some(name), Some(kind)) = (parts.next(), parts.next()) {
                let kind = match kind {
                    "counter" => MetricKind::Counter,
                    "gauge" => MetricKind::Gauge,
                    "histogram" => MetricKind::Histogram,
                    "summary" => MetricKind::Summary,
                    "stateset" => MetricKind::StateSet,
                    "info" => MetricKind::Info,
                    "gaugehistogram" => MetricKind::GaugeHistogram,
                    _ => MetricKind::Unknown,
                };
                types.push((name.to_string(), kind));
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        // A sample line.
        let sample_name = line
            .split(|c: char| c == '{' || c == ' ')
            .next()
            .unwrap_or("")
            .to_string();
        if let Some(base) = sample_name.strip_suffix("_created") {
            created_seen.push(base.to_string());
        }
        if let Some(cp) = exemplar_code_points(line) {
            if cp > MAX_EXEMPLAR_CODE_POINTS {
                violations.push(Violation::ExemplarOverBudget {
                    sample: sample_name,
                    code_points: cp,
                });
            }
        }
    }
    if !eof_seen {
        violations.push(Violation::MissingEof);
    }
    for (name, kind) in &types {
        if kind.requires_created() && !created_seen.iter().any(|c| c == name) {
            violations.push(Violation::MissingCreated {
                family: name.clone(),
            });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}
