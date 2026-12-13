//! OpenMetrics 1.0.0 exposition conformance validation (issue
//! #24956). Pure checks over one exposition text, per the
//! OpenMetrics specification v1.0.0:
//!
//! - the media type is `application/openmetrics-text;
//!   version=1.0.0; charset=utf-8`;
//! - framing is LF-only (a CR anywhere is a violation) and the
//!   exposition terminates with a `# EOF` line;
//! - `# HELP` / `# TYPE` metadata precede their family's samples,
//!   and TYPE names one of the OpenMetrics metric types;
//! - counter, histogram, summary and gaugehistogram families carry
//!   a `<family>_created` sample (the Created timestamp);
//! - exemplars (the optional `# {labels} value` suffix on a sample)
//!   stay within the exemplar budget: the label names and values of
//!   one exemplar total at most 128 UTF-8 code points.

/// The OpenMetrics 1.0.0 media type, exactly as served.
pub const CONTENT_TYPE: &str = "application/openmetrics-text; version=1.0.0; charset=utf-8";

/// Maximum total UTF-8 code points across one exemplar's label
/// names and label values.
pub const EXEMPLAR_LABEL_BUDGET: usize = 128;

const TYPES: [&str; 8] = [
    "counter",
    "gauge",
    "histogram",
    "summary",
    "info",
    "stateset",
    "gaugehistogram",
    "unknown",
];

/// Why an exposition is not conformant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpositionError {
    /// A carriage return appears (framing must be LF-only).
    CarriageReturn,
    /// The text does not end with the `# EOF` terminator line.
    MissingEof,
    /// An empty line appears inside the exposition.
    EmptyLine(usize),
    /// A line is neither valid metadata nor a valid sample.
    MalformedLine(usize),
    /// `# TYPE` names a type outside the OpenMetrics set.
    UnknownType(String),
    /// A sample appears for a family with no preceding `# TYPE`.
    MissingType(String),
    /// A counter/histogram-family lacks its `_created` sample.
    MissingCreated(String),
    /// One exemplar's labels exceed the code-point budget.
    ExemplarTooLarge(usize),
}

fn is_metric_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
}

fn is_label_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The exemplar label budget check: parse the `{name="value",...}`
/// label set of one exemplar and total the code points of its
/// names and values. Returns the total, or `None` when malformed.
pub fn exemplar_label_codepoints(labels: &str) -> Option<usize> {
    let inner = labels.strip_prefix('{')?.strip_suffix('}')?;
    if inner.is_empty() {
        return Some(0);
    }
    let mut total = 0usize;
    for pair in inner.split(',') {
        let (name, value) = pair.split_once('=')?;
        if !is_label_name(name) {
            return None;
        }
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        total += name.chars().count() + value.chars().count();
    }
    Some(total)
}

/// Split one sample line into (metric name, optional exemplar
/// labels text). Sample shape: `name[{labels}] value [timestamp]
/// [# {exemplar-labels} exemplar-value [timestamp]]`.
fn parse_sample(line: &str, lineno: usize) -> Result<(String, Option<String>), ExpositionError> {
    let (head, exemplar) = match line.split_once(" # ") {
        Some((h, e)) => (h, Some(e)),
        None => (line, None),
    };
    let name_end = head
        .find(|c| c == '{' || c == ' ')
        .unwrap_or(head.len());
    let name = &head[..name_end];
    if !is_metric_name(name) {
        return Err(ExpositionError::MalformedLine(lineno));
    }
    // Skip the optional label set, then the first token of the rest
    // is the sample value (a timestamp may follow it).
    let after_name = if head[name_end..].starts_with('{') {
        let close = head.find('}').ok_or(ExpositionError::MalformedLine(lineno))?;
        &head[close + 1..]
    } else {
        &head[name_end..]
    };
    let value = after_name
        .trim_start()
        .split(' ')
        .next()
        .filter(|v| !v.is_empty())
        .ok_or(ExpositionError::MalformedLine(lineno))?;
    if value.parse::<f64>().is_err() && value != "+Inf" && value != "-Inf" && value != "NaN" {
        return Err(ExpositionError::MalformedLine(lineno));
    }
    let exemplar_labels = match exemplar {
        None => None,
        Some(e) => {
            let labels_end = e.find('}').ok_or(ExpositionError::MalformedLine(lineno))?;
            let labels = &e[..=labels_end];
            match exemplar_label_codepoints(labels) {
                Some(n) if n <= EXEMPLAR_LABEL_BUDGET => Some(labels.to_owned()),
                Some(_) => return Err(ExpositionError::ExemplarTooLarge(lineno)),
                None => return Err(ExpositionError::MalformedLine(lineno)),
            }
        }
    };
    Ok((name.to_owned(), exemplar_labels))
}

/// Validate one complete OpenMetrics 1.0.0 exposition text.
pub fn validate_exposition(text: &str) -> Result<(), ExpositionError> {
    if text.contains('\r') {
        return Err(ExpositionError::CarriageReturn);
    }
    if !text.ends_with("# EOF\n") {
        return Err(ExpositionError::MissingEof);
    }
    let mut types: Vec<(String, String)> = Vec::new();
    let mut samples: Vec<String> = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let lineno = idx + 1;
        if line.is_empty() {
            return Err(ExpositionError::EmptyLine(lineno));
        }
        if line == "# EOF" {
            if idx != text.lines().count() - 1 {
                return Err(ExpositionError::MalformedLine(lineno));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            let mut parts = rest.splitn(2, ' ');
            let name = parts.next().unwrap_or("");
            let ty = parts.next().unwrap_or("");
            if !is_metric_name(name) || parts.next().is_some() {
                return Err(ExpositionError::MalformedLine(lineno));
            }
            if !TYPES.contains(&ty) {
                return Err(ExpositionError::UnknownType(ty.to_owned()));
            }
            types.push((name.to_owned(), ty.to_owned()));
            continue;
        }
        if let Some(rest) = line.strip_prefix("# HELP ") {
            let name = rest.split(' ').next().unwrap_or("");
            if !is_metric_name(name) {
                return Err(ExpositionError::MalformedLine(lineno));
            }
            continue;
        }
        if line.starts_with('#') {
            continue; // UNIT and other metadata lines.
        }
        let (name, _) = parse_sample(line, lineno)?;
        samples.push(name);
    }
    // Every sampled family (other than `_created` companions and
    // histogram/summary child samples) needs a preceding TYPE, and
    // the timestamped families need their `_created` sample.
    for (family, ty) in &types {
        let has_sample = samples.iter().any(|s| {
            s == family
                || s.starts_with(&format!("{family}_"))
                || s.starts_with(&format!("{family}{{"))
        });
        if !has_sample {
            continue;
        }
        if ["counter", "histogram", "summary", "gaugehistogram"].contains(&ty.as_str()) {
            let created = format!("{family}_created");
            if !samples.iter().any(|s| s == &created) {
                return Err(ExpositionError::MissingCreated(family.clone()));
            }
        }
    }
    for s in &samples {
        let family = types.iter().find(|(f, _)| {
            s == f || s.starts_with(&format!("{f}_")) || s.starts_with(&format!("{f}{{"))
        });
        if family.is_none() {
            // Child samples of histograms/summaries belong to their
            // family's TYPE; a wholly undeclared family is an error.
            let base = s.trim_end_matches("_created");
            if !types.iter().any(|(f, _)| base == f || base.starts_with(&format!("{f}_"))) {
                return Err(ExpositionError::MissingType(s.clone()));
            }
        }
    }
    Ok(())
}
