//! Loki LogQL audit lint contract (issue #25205).
//! Oracles: the Grafana Loki query contract — a literal
//! line filter (`|=` / `!=`) applied BEFORE a parser
//! stage (`| json`, `| logfmt`, `| pattern`, `| regexp`)
//! narrows the chunk scan before Loki pays to parse
//! every line; the same filter after the parser still
//! works, but the expensive parse has already run over
//! the unfiltered stream. And stream selectors are
//! index lookups: a label whose value is an id, a URL,
//! or user input has unbounded cardinality, and using it
//! as a stream selector explodes the index and the
//! stream cache — such labels belong in line filters or
//! label filters after a parser, never in `{...}`.
//!
//! The lint evaluates one LogQL query string at a time.
//! It is a deliberately small scanner: it finds the
//! stream selector, then walks the pipeline stages in
//! order. Quoted strings are honoured so a `|` or a
//! parser-looking word inside a filter literal is not a
//! stage. Transport-free, like the other lints.

/// Label names whose values are unbounded by
/// construction (ids, URLs, raw user input). A selector
/// on any of these is a cardinality finding.
pub const HIGH_CARDINALITY_LABELS: &[&str] = &[
    "request_id",
    "trace_id",
    "span_id",
    "session_id",
    "user_id",
    "url",
    "path",
    "query",
    "user_agent",
    "remote_addr",
    "message",
    "error",
];

/// One way a LogQL query fails the audit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// A parser stage appears with no literal line
    /// filter before it; carries the parser name
    /// (`json`, `logfmt`, `pattern`, `regexp`).
    ParserBeforeLineFilter(String),
    /// A stream selector matches on a high-cardinality
    /// label; carries the label name.
    HighCardinalitySelectorLabel(String),
    /// The query has no `{...}` stream selector at all,
    /// so it cannot be an indexed Loki query.
    MissingStreamSelector,
}

/// One query's audit findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The query as given.
    pub query: String,
    /// Every problem found, in scan order (selector
    /// problems first, then pipeline problems).
    pub problems: Vec<Problem>,
}

/// Split a pipeline tail into stage texts at top-level
/// `|` characters, honouring double-quoted strings and
/// backtick strings.
fn split_stages(tail: &str) -> Vec<String> {
    let mut stages = Vec::new();
    let mut current = String::new();
    let mut chars = tail.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                current.push(c);
                if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '`' => {
                    quote = Some(c);
                    current.push(c);
                }
                '|' => {
                    // `|=` is a line filter: its pipe is the
                    // stage separator and the stage text begins
                    // with `=` — the shape `is_line_filter`
                    // matches. Keeping the pipe in the stage
                    // text (`|= "..."`) made the filter
                    // unrecognisable, so a filter placed before
                    // a parser stage was still flagged as
                    // parser-before-filter (#25968).
                    if chars.peek() == Some(&'=') {
                        stages.push(current.trim().to_string());
                        chars.next();
                        current = "=".to_string();
                    } else {
                        stages.push(current.trim().to_string());
                        current = String::new();
                    }
                }
                _ => current.push(c),
            },
        }
    }
    if !current.trim().is_empty() {
        stages.push(current.trim().to_string());
    }
    stages.into_iter().filter(|s| !s.is_empty()).collect()
}

/// The first word of a pipeline stage, lower-cased.
fn stage_head(stage: &str) -> String {
    stage
        .split(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Whether a stage is a literal line filter stage:
/// `|= "..."`, `!= "..."`, or the `|=` form attached
/// directly to the selector (handled by the caller).
fn is_line_filter(stage: &str) -> bool {
    stage.starts_with("= ") || stage.starts_with("!= ")
}

/// Evaluate the audit over one LogQL query. An empty
/// result means the query filters before it parses and
/// selects only on bounded-cardinality labels.
pub fn evaluate(query: &str) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    let open = query.find('{');
    let close = query.find('}');
    let (selector, tail) = match (open, close) {
        (Some(o), Some(c)) if c > o => (&query[o + 1..c], &query[c + 1..]),
        _ => {
            return vec![Problem::MissingStreamSelector];
        }
    };
    // Stream-selector label names: the identifier before
    // each `=`, `!=`, `=~`, `!~` matcher.
    for matcher in selector.split(',') {
        let name = matcher
            .split(|ch| ch == '=' || ch == '!' || ch == '~')
            .next()
            .unwrap_or("")
            .trim();
        if HIGH_CARDINALITY_LABELS.contains(&name) {
            problems.push(Problem::HighCardinalitySelectorLabel(name.to_string()));
        }
    }
    // A line filter attached to the selector tail
    // (`{...} |= "x"`) arrives as the first stage text
    // beginning with `=` once stages are split.
    let mut filtered = false;
    for stage in split_stages(tail) {
        let head = stage_head(&stage);
        if is_line_filter(&stage) {
            filtered = true;
            continue;
        }
        if matches!(head.as_str(), "json" | "logfmt" | "pattern" | "regexp") && !filtered {
            problems.push(Problem::ParserBeforeLineFilter(head));
        }
    }
    problems
}

/// Evaluate the audit over a set of queries (an
/// inventory), returning one [`Finding`] per
/// non-compliant query, in input order.
pub fn evaluate_all(queries: &[&str]) -> Vec<Finding> {
    queries
        .iter()
        .filter_map(|q| {
            let problems = evaluate(q);
            if problems.is_empty() {
                None
            } else {
                Some(Finding {
                    query: q.to_string(),
                    problems,
                })
            }
        })
        .collect()
}
