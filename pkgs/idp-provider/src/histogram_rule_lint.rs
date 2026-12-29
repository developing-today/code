//! histogram_quantile recording-rule validator (code#25081).
//!
//! `histogram_quantile` is the easiest PromQL function to write
//! wrong in a way that still *evaluates* — it returns numbers,
//! they are just meaningless. The canonical correct shape is:
//!
//! ```promql
//! histogram_quantile(0.9,
//!   sum by (le, job) (rate(http_request_duration_seconds_bucket[10m])))
//! ```
//!
//! This validator checks the structural rules that shape encodes,
//! over the expression text of a recording rule (or alert). It is
//! a lint, not a PromQL parser: it tokenizes just enough —
//! balanced parentheses, top-level argument splitting, label
//! matchers — to judge the four rules below, and it only judges
//! expressions that actually call `histogram_quantile`.
//!
//! 1. **rate before sum.** The bucket counts must pass through
//!    `rate()` (or `irate()`) *before* any aggregation:
//!    aggregating raw counters first and rating the sum weights
//!    series that started at different times and breaks the
//!    per-bucket increases the quantile math assumes. A missing
//!    `rate()` entirely is the same class of error.
//! 2. **`le` survives aggregation.** Buckets are distinguished
//!    only by the `le` label. A bare `sum(...)` — or
//!    `sum by (...)` / `sum without (...)` whose grouping drops
//!    `le` — collapses every bucket into one series, and the
//!    quantile degenerates. Grouping must be `by (le, ...)`.
//! 3. **`+Inf` bucket preserved.** The `+Inf` bucket carries the
//!    total observation count; `histogram_quantile` relies on it
//!    (and clamps results above the highest finite bound to that
//!    bound — behaviour that is only sound while the total is
//!    present). A selector matcher that filters it away
//!    (`le!="+Inf"`, or a positive `le=` / `le=~` matcher naming
//!    only finite bounds) silently under-counts every quantile.
//! 4. **Quantile literal is sane.** The first argument, when it is
//!    a literal, must be a number in `[0, 1]`. A `NaN` literal —
//!    like the `NaN` `histogram_quantile` itself returns for
//!    empty or NaN bucket input — is rejected explicitly rather
//!    than recorded into a rule that can only ever produce NaN.

/// One rule violation found in an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// No `rate()` / `irate()` wraps the bucket selector inside
    /// the `histogram_quantile` call.
    MissingRate,
    /// A `rate()` exists, but an aggregation is applied to the raw
    /// selector before it (rate-after-sum).
    RateAfterAggregation,
    /// The aggregation over the buckets is not `by (le, ...)`:
    /// a bare aggregation, a `by` list without `le`, or a
    /// `without` list naming `le`.
    LeNotPreserved,
    /// A label matcher on the bucket selector excludes the `+Inf`
    /// bucket.
    PlusInfExcluded,
    /// The quantile argument is a literal outside `[0, 1]`, or
    /// the literal `NaN`.
    QuantileOutOfRange(String),
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Violation::MissingRate => {
                write!(
                    f,
                    "histogram_quantile input is not wrapped in rate()/irate()"
                )
            }
            Violation::RateAfterAggregation => {
                write!(
                    f,
                    "aggregation is applied before rate(); rate must come first"
                )
            }
            Violation::LeNotPreserved => {
                write!(
                    f,
                    "aggregation does not group by (le, ...); buckets would collapse"
                )
            }
            Violation::PlusInfExcluded => {
                write!(f, "bucket selector excludes the +Inf bucket")
            }
            Violation::QuantileOutOfRange(v) => {
                write!(f, "quantile literal {v} is not a number in [0, 1]")
            }
        }
    }
}

/// Split a call's argument list at top-level commas, honouring
/// nested parentheses/brackets/braces and string literals.
fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut depth_paren = 0i32;
    let mut depth_brack = 0i32;
    let mut depth_brace = 0i32;
    let mut in_str = false;
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if in_str {
            cur.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                cur.push(c);
            }
            '(' => {
                depth_paren += 1;
                cur.push(c);
            }
            ')' => {
                depth_paren -= 1;
                cur.push(c);
            }
            '[' => {
                depth_brack += 1;
                cur.push(c);
            }
            ']' => {
                depth_brack -= 1;
                cur.push(c);
            }
            '{' => {
                depth_brace += 1;
                cur.push(c);
            }
            '}' => {
                depth_brace -= 1;
                cur.push(c);
            }
            ',' if depth_paren == 0 && depth_brack == 0 && depth_brace == 0 => {
                args.push(cur.trim().to_string());
                cur = String::new();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }
    args
}

/// The substring inside the parentheses that start at byte `open`
/// (which must index a `(`), and the byte just past the match.
fn paren_body(s: &str, open: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut i = open;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if c == '\\' {
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else {
            match c {
                '"' => in_str = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((&s[open + 1..i], i + 1));
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Find the byte index of the `(` opening the call to `name`
/// starting the search at `from`, requiring a word boundary
/// before `name` so `my_histogram_quantile` does not match.
fn find_call(s: &str, name: &str, from: usize) -> Option<usize> {
    let hay = &s[from..];
    let mut offset = 0usize;
    while let Some(idx) = hay[offset..].find(name) {
        let start = offset + idx;
        let before_ok = start == 0
            || !matches!(hay.as_bytes()[start - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b':');
        let after = start + name.len();
        // Skip whitespace between the function name and `(`.
        let mut j = after;
        while j < hay.len() && hay.as_bytes()[j].is_ascii_whitespace() {
            j += 1;
        }
        if before_ok && hay.as_bytes().get(j) == Some(&b'(') {
            return Some(from + j);
        }
        offset = start + name.len();
    }
    None
}

/// One aggregation call found in an expression: `sum`, `avg`, ...
/// with its optional `by` / `without` grouping clause (which in
/// PromQL sits between the keyword and the argument parentheses,
/// or directly after them).
struct Aggregation {
    /// Byte index of the aggregation keyword.
    kw_pos: usize,
    /// Byte index just past the argument list's closing `)`.
    after: usize,
    /// `(is_by, labels)` when a grouping clause is present.
    grouping: Option<(bool, Vec<String>)>,
}

fn find_aggregation(s: &str, name: &str, from: usize) -> Option<Aggregation> {
    let hay = &s[from..];
    let mut offset = 0usize;
    while let Some(idx) = hay[offset..].find(name) {
        let start = offset + idx;
        let before_ok = start == 0
            || !matches!(hay.as_bytes()[start - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b':');
        if !before_ok {
            offset = start + name.len();
            continue;
        }
        let mut j = start + name.len();
        // Reject longer identifiers (`sum` inside `summary`).
        if j < hay.len()
            && matches!(hay.as_bytes()[j], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
        {
            offset = start + name.len();
            continue;
        }
        while j < hay.len() && hay.as_bytes()[j].is_ascii_whitespace() {
            j += 1;
        }
        // Optional grouping clause before the argument list.
        let mut grouping = None;
        for (kw, is_by) in [("by", true), ("without", false)] {
            if hay[j..].starts_with(kw) {
                let after_kw = j + kw.len();
                let mut k = after_kw;
                while k < hay.len() && hay.as_bytes()[k].is_ascii_whitespace() {
                    k += 1;
                }
                if hay.as_bytes().get(k) == Some(&b'(') {
                    if let Some(labels) = grouping_labels(hay, j, kw.len()) {
                        grouping = Some((is_by, labels));
                        if let Some((_, past)) = paren_body(hay, k) {
                            j = past;
                        }
                    }
                }
                break;
            }
        }
        while j < hay.len() && hay.as_bytes()[j].is_ascii_whitespace() {
            j += 1;
        }
        if hay.as_bytes().get(j) == Some(&b'(') {
            let (_, after) = paren_body(hay, j)?;
            return Some(Aggregation {
                kw_pos: from + start,
                after: from + after,
                grouping,
            });
        }
        offset = start + name.len();
    }
    None
}

/// The label list of a `by (...)` / `without (...)` clause whose
/// keyword starts at byte `kw` in `s`.
fn grouping_labels(s: &str, kw: usize, kw_len: usize) -> Option<Vec<String>> {
    let mut j = kw + kw_len;
    while j < s.len() && s.as_bytes()[j].is_ascii_whitespace() {
        j += 1;
    }
    if s.as_bytes().get(j) != Some(&b'(') {
        return None;
    }
    let (body, _) = paren_body(s, j)?;
    Some(
        body.split(',')
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
    )
}

/// Whether any `le` matcher in the bucket selector excludes the
/// `+Inf` bucket: `le!="+Inf"` / `le!~...` outright, or a positive
/// `le="..."` / `le=~"..."` whose value is not (or cannot match)
/// `+Inf`.
fn plus_inf_excluded(selector: &str) -> bool {
    let bytes = selector.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        let is_le = &selector[i..i + 2] == "le"
            && (i == 0 || !matches!(bytes[i - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_'));
        if is_le {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let rest = &selector[j..];
            let op = ["!~", "!=", "=~", "="]
                .iter()
                .find(|op| rest.starts_with(**op));
            if let Some(op) = op {
                let mut k = j + op.len();
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if bytes.get(k) == Some(&b'"') {
                    if let Some(end) = selector[k + 1..].find('"') {
                        let value = &selector[k + 1..k + 1 + end];
                        match *op {
                            "!=" | "!~" => {
                                if value.contains("+Inf") {
                                    return true;
                                }
                            }
                            "=" => {
                                if value != "+Inf" {
                                    return true;
                                }
                            }
                            "=~" => {
                                if !value.contains("+Inf")
                                    && !value.contains(".*")
                                    && !value.contains(".+")
                                {
                                    return true;
                                }
                            }
                            _ => {}
                        }
                        i = k + 1 + end + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// Validate one PromQL expression that is expected to compute a
/// histogram quantile (typically a recording rule's `expr`).
/// Expressions that never call `histogram_quantile` have no
/// violations by definition — this lint judges quantile rules
/// only.
pub fn validate_histogram_quantile_rule(expr: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let Some(open) = find_call(expr, "histogram_quantile", 0) else {
        return violations;
    };
    let Some((call_body, _)) = paren_body(expr, open) else {
        return violations;
    };
    let args = split_args(call_body);
    if args.len() < 2 {
        return violations;
    }
    // Rule 4: quantile literal.
    let phi = args[0].trim();
    if let Ok(v) = phi.parse::<f64>() {
        if v.is_nan() || !(0.0..=1.0).contains(&v) {
            violations.push(Violation::QuantileOutOfRange(phi.to_string()));
        }
    } else if phi.eq_ignore_ascii_case("nan") || phi.eq_ignore_ascii_case("+inf") {
        violations.push(Violation::QuantileOutOfRange(phi.to_string()));
    }
    let inner = &args[1];

    // Rule 1: rate present, and no aggregation inside rate()'s
    // own argument list. (Textual order does not decide this: in
    // the canonical form `sum` precedes `rate` on the page
    // precisely because rate is innermost. Rate-after-aggregation
    // is the nesting where rate wraps an already-aggregated sum.)
    let rate_pos = find_call(inner, "rate", 0).or_else(|| find_call(inner, "irate", 0));
    let aggregations: Vec<Aggregation> = ["sum", "avg", "min", "max", "count"]
        .iter()
        .filter_map(|a| find_aggregation(inner, a, 0))
        .collect();
    match rate_pos {
        None => violations.push(Violation::MissingRate),
        Some(rate_open) => {
            if let Some((_, rate_after)) = paren_body(inner, rate_open) {
                if aggregations
                    .iter()
                    .any(|a| a.kw_pos > rate_open && a.kw_pos < rate_after)
                {
                    violations.push(Violation::RateAfterAggregation);
                }
            }
        }
    }

    // Rule 2: aggregation grouping must preserve `le`. The
    // canonical form aggregates once, outside rate(); judge every
    // aggregation present — its grouping (before the argument
    // list, or in the trailing-clause form after it) decides.
    for agg in &aggregations {
        let grouping = agg.grouping.clone().or_else(|| {
            let tail = inner[agg.after..].trim_start();
            for (kw, is_by) in [("by", true), ("without", false)] {
                if tail.starts_with(kw) {
                    let kw_abs = inner.len() - tail.len();
                    if let Some(labels) = grouping_labels(inner, kw_abs, kw.len()) {
                        return Some((is_by, labels));
                    }
                }
            }
            None
        });
        match grouping {
            // by (...): le must be listed. without (...): le must
            // not be listed. Bare aggregation: le collapses.
            Some((true, labels)) if labels.iter().any(|l| l == "le") => {}
            Some((false, labels)) if !labels.iter().any(|l| l == "le") => {}
            _ => violations.push(Violation::LeNotPreserved),
        }
    }

    // Rule 3: +Inf preservation — judge the selector inside rate()
    // (or the whole inner expression when rate is missing).
    let selector_region = match rate_pos.and_then(|rp| paren_body(inner, rp)) {
        Some((body, _)) => body.to_string(),
        None => inner.clone(),
    };
    if plus_inf_excluded(&selector_region) {
        violations.push(Violation::PlusInfExcluded);
    }

    violations
}
