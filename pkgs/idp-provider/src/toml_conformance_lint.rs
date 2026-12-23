//! Strict TOML v1.0.0 conformance lint for configuration parsers
//! (issue #25331).
//!
//! Oracles: TOML v1.0.0 forbids inline tables spanning multiple
//! lines and forbids a trailing comma inside an inline table;
//! a key may be defined at most once across its table scope;
//! comments may not contain control characters other than tab;
//! and RFC 3339 date-times carry at most nanosecond precision in
//! the spec's examples — a parser that silently *truncates*
//! excess fractional-second digits instead of rounding them
//! changes the instant it claims to have parsed, so fixtures
//! with excess precision are flagged for the rounding check.

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TomlRule {
    /// An inline table opens with `{` and does not close on the
    /// same line (multi-line inline tables are not valid TOML).
    MultilineInlineTable,
    /// A comma immediately precedes the closing `}` of an inline
    /// table (trailing commas are not valid in inline tables).
    TrailingCommaInlineTable,
    /// The same fully-qualified key is assigned twice.
    DuplicateKey,
    /// A comment contains a control character other than tab
    /// (U+0000–U+0008, U+000A–U+001F, U+007F are forbidden there;
    /// a bare carriage return is caught here too).
    ControlCharInComment,
    /// A date-time literal carries more than 6 fractional-second
    /// digits; parsers must round, never silently truncate.
    FractionalSecondPrecision,
}

/// One conformance violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TomlFinding {
    pub rule: TomlRule,
    /// 1-based line number of the violation.
    pub line: usize,
    pub detail: String,
}

fn finding(rule: TomlRule, line: usize, detail: String) -> TomlFinding {
    TomlFinding { rule, line, detail }
}

/// Split a line into (code, comment) at the first `#` that is not
/// inside a basic or literal string.
fn split_comment(line: &str) -> (&str, Option<&str>) {
    let bytes = line.as_bytes();
    let mut in_basic = false;
    let mut in_literal = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if in_basic => {
                i += 2;
                continue;
            }
            b'"' if !in_literal => in_basic = !in_basic,
            b'\'' if !in_basic => in_literal = !in_literal,
            b'#' if !in_basic && !in_literal => {
                return (&line[..i], Some(&line[i + 1..]));
            }
            _ => {}
        }
        i += 1;
    }
    (line, None)
}

/// Normalize a dotted key: trim whitespace around each segment.
fn normalize_key(raw: &str) -> String {
    raw.split('.')
        .map(|seg| seg.trim().trim_matches('"').trim_matches('\''))
        .collect::<Vec<_>>()
        .join(".")
}

/// Lint one TOML document's text.
#[must_use]
pub fn lint_toml(text: &str) -> Vec<TomlFinding> {
    let mut out = Vec::new();
    let mut scope = String::new();
    let mut seen: Vec<String> = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let lineno = idx + 1;
        let (code, comment) = split_comment(raw_line);
        if let Some(c) = comment {
            if c.chars()
                .any(|ch| (ch < '\u{20}' && ch != '\t') || ch == '\u{7f}')
            {
                out.push(finding(
                    TomlRule::ControlCharInComment,
                    lineno,
                    format!("line {lineno}: comment contains a forbidden control character"),
                ));
            }
        }
        let trimmed = code.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.starts_with("[[") {
            scope = normalize_key(trimmed.trim_matches(|c| c == '[' || c == ']'));
            continue;
        }
        if trimmed.starts_with("[[") && trimmed.ends_with("]]") {
            scope = normalize_key(trimmed.trim_matches(|c| c == '[' || c == ']'));
            continue;
        }
        // Inline-table shape checks (on the code part only).
        if trimmed.contains('{') {
            if !trimmed.contains('}') {
                out.push(finding(
                    TomlRule::MultilineInlineTable,
                    lineno,
                    format!("line {lineno}: inline table does not close on the same line"),
                ));
            } else if trimmed.replace(' ', "").contains(",}") {
                out.push(finding(
                    TomlRule::TrailingCommaInlineTable,
                    lineno,
                    format!("line {lineno}: trailing comma in inline table"),
                ));
            }
        }
        // Duplicate-key check for `key = value` assignments.
        if let Some(eq) = trimmed.find('=') {
            let key_part = trimmed[..eq].trim();
            if !key_part.is_empty()
                && key_part
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '"' | '\'' | ' '))
            {
                let fq = if scope.is_empty() {
                    normalize_key(key_part)
                } else {
                    format!("{}.{}", scope, normalize_key(key_part))
                };
                if seen.contains(&fq) {
                    out.push(finding(
                        TomlRule::DuplicateKey,
                        lineno,
                        format!("line {lineno}: duplicate key `{fq}`"),
                    ));
                } else {
                    seen.push(fq);
                }
            }
        }
        // Fractional-second precision in RFC 3339 date-times.
        for token in trimmed.split(|c: char| c == ' ' || c == ',' || c == ']' || c == '}') {
            if let Some(dot) = token.find('.') {
                let head = &token[..dot];
                if head.len() >= 10
                    && head.as_bytes().get(4) == Some(&b'-')
                    && head.as_bytes().get(7) == Some(&b'-')
                {
                    let frac: String = token[dot + 1..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if frac.len() > 6 {
                        out.push(finding(
                            TomlRule::FractionalSecondPrecision,
                            lineno,
                            format!(
                                "line {lineno}: date-time has {} fractional digits; parser must round, not truncate",
                                frac.len()
                            ),
                        ));
                    }
                }
            }
        }
    }
    out
}
