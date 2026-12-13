//! Prometheus `scrape_config` limits linter (issue #24881).
//!
//! Oracles: the Prometheus configuration reference —
//! `sample_limit`, `body_size_limit` and
//! `label_value_length_limit` all default to 0, which Prometheus
//! documents as "no limit", so a production job only has a cap
//! when it sets one explicitly; `honor_labels` defaults to false
//! and is only appropriate for federation and Pushgateway jobs,
//! where the scraped target's labels are authoritative by design;
//! and `scrape_timeout` must not exceed `scrape_interval`
//! (Prometheus itself rejects a configuration where it does).
//!
//! The linter works on the typed model below rather than raw YAML
//! so the rules can be tested in the crate's normal test path with
//! violating and compliant fixtures per rule.
//!
//! Federation rules (issue #25114): a job that scrapes a
//! `/federate` endpoint only receives the target's own label
//! set when it sets `honor_labels: true` — without it the
//! scraped labels are rewritten and federation silently loses
//! the upstream identity it exists to preserve. And a
//! federation job's `match[]` parameters decide what is pulled
//! across: a catch-all matcher (`{__name__=~".+"}`, `.*`, an
//! empty selector) re-exports every series on the target
//! instead of the narrow, recording-rule-shaped aggregates
//! federation is meant to carry, so catch-all matchers are
//! findings; a matcher narrowed by an exact label equality or
//! a specific metric name is compliant.

/// One `scrape_config` job, reduced to the fields the rules read.
/// `None` for a limit means the field is absent from the config,
/// which Prometheus treats exactly like an explicit 0: no limit.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScrapeConfig {
    pub job_name: String,
    /// Production jobs are the ones the caps are mandatory for.
    pub production: bool,
    pub honor_labels: bool,
    pub sample_limit: Option<u64>,
    /// Maximum response body size in bytes (`body_size_limit`).
    pub body_size_limit: Option<u64>,
    pub label_value_length_limit: Option<u64>,
    /// Raw duration strings as written in the config, e.g. `"15s"`,
    /// `"1m"`, `"1m30s"`; parsed by [`parse_duration`].
    pub scrape_interval: Option<String>,
    pub scrape_timeout: Option<String>,
    /// The job's `metrics_path`; `/federate` marks a federation
    /// job regardless of its name.
    pub metrics_path: Option<String>,
    /// The job's federation `params.match[]` values, as written.
    pub match_patterns: Vec<String>,
}

/// Prometheus's default `scrape_interval` when a job omits it.
pub const DEFAULT_SCRAPE_INTERVAL_SECS: u64 = 60;

/// The lint rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LintRule {
    MissingSampleLimit,
    MissingBodySizeLimit,
    MissingLabelValueLengthLimit,
    HonorLabelsOutsideFederation,
    FederationMissingHonorLabels,
    FederationCatchAllMatch,
    ScrapeTimeoutExceedsInterval,
    InvalidDuration,
}

/// One rule violation in one job.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LintFinding {
    pub rule: LintRule,
    pub job_name: String,
    pub detail: String,
}

/// Parse a Prometheus model duration (`"300ms"`, `"15s"`, `"1m"`,
/// `"1m30s"`, `"2h"`, `"1d"`, `"1w"`, `"1y"`) into whole
/// milliseconds. Returns `Err` on empty input, unknown units,
/// missing magnitudes or overflow.
pub fn parse_duration(text: &str) -> Result<u64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty duration".to_string());
    }
    let mut total_ms: u64 = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let digit_len = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        if digit_len == 0 {
            return Err(format!("duration {text:?} has a unit with no magnitude"));
        }
        let (magnitude, after) = rest.split_at(digit_len);
        let value: u64 = magnitude
            .parse()
            .map_err(|_| format!("duration {text:?} has an unparseable magnitude"))?;
        let (unit_ms, unit_len) = if after.starts_with("ms") {
            (1u64, 2usize)
        } else if after.starts_with('s') {
            (1_000, 1)
        } else if after.starts_with('m') {
            (60_000, 1)
        } else if after.starts_with('h') {
            (3_600_000, 1)
        } else if after.starts_with('d') {
            (86_400_000, 1)
        } else if after.starts_with('w') {
            (604_800_000, 1)
        } else if after.starts_with('y') {
            (31_536_000_000, 1)
        } else {
            return Err(format!("duration {text:?} has an unknown unit"));
        };
        total_ms = total_ms
            .checked_add(
                value
                    .checked_mul(unit_ms)
                    .ok_or_else(|| format!("duration {text:?} overflows"))?,
            )
            .ok_or_else(|| format!("duration {text:?} overflows"))?;
        rest = &after[unit_len..];
    }
    Ok(total_ms)
}

/// Whether a job is a federation or Pushgateway job, the two cases
/// where `honor_labels: true` is legitimate: federation scrapes
/// `/federate` endpoints and the Pushgateway is scraped for its
/// pushed metrics, so both are conventionally named for it.
pub fn is_honor_labels_exempt(job_name: &str) -> bool {
    let name = job_name.to_ascii_lowercase();
    name.contains("federation") || name.contains("federate") || name.contains("pushgateway")
}

/// A limit counts as set only when present and non-zero: in
/// Prometheus, 0 is documented as "no limit" for all three caps.
fn limit_is_set(limit: Option<u64>) -> bool {
    matches!(limit, Some(v) if v > 0)
}

/// Whether a job is a federation job: it scrapes a `/federate`
/// endpoint (by `metrics_path`) or is named for federation.
/// Pushgateway jobs are not federation jobs — they honour
/// labels for a different reason and take no `match[]`.
pub fn is_federation_job(cfg: &ScrapeConfig) -> bool {
    if let Some(path) = &cfg.metrics_path {
        if path.trim_end_matches('/') == "/federate" {
            return true;
        }
    }
    let name = cfg.job_name.to_ascii_lowercase();
    name.contains("federation") || name.contains("federate")
}

/// Whether one `match[]` value selects (nearly) everything on
/// the target instead of a narrowed series set. A value is a
/// catch-all when it is a bare wildcard regex (`.*`, `.+`), an
/// empty selector (`{}`, ``), or a selector whose matchers are
/// all full-match regexes on `__name__` with no exact label
/// equality narrowing the set.
pub fn is_catch_all_match(pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern == ".*" || pattern == ".+" || pattern == "{}" {
        return true;
    }
    let inner = pattern
        .strip_prefix('{')
        .and_then(|p| p.strip_suffix('}'))
        .unwrap_or(pattern);
    let mut saw_matcher = false;
    for matcher in inner.split(',') {
        let matcher = matcher.trim();
        if matcher.is_empty() {
            continue;
        }
        saw_matcher = true;
        // An exact equality on any label narrows the set.
        if matcher.contains("=\"") && !matcher.contains("=~") && !matcher.contains("!=") {
            return false;
        }
        let is_full_regex = (matcher.contains("=~\".*\"") || matcher.contains("=~\".+\""))
            && matcher.contains("__name__");
        if !is_full_regex {
            // A matcher naming a specific metric or a narrower
            // regex is a deliberate selection, not a catch-all.
            return false;
        }
    }
    saw_matcher
}

/// Lint one scrape_config; returns every finding, in rule order.
pub fn lint_scrape_config(cfg: &ScrapeConfig) -> Vec<LintFinding> {
    let mut findings = Vec::new();
    let mut push = |rule, detail: String| {
        findings.push(LintFinding {
            rule,
            job_name: cfg.job_name.clone(),
            detail,
        })
    };

    if cfg.production {
        if !limit_is_set(cfg.sample_limit) {
            push(
                LintRule::MissingSampleLimit,
                "production job sets no explicit sample_limit (absent or 0 = no limit)"
                    .to_string(),
            );
        }
        if !limit_is_set(cfg.body_size_limit) {
            push(
                LintRule::MissingBodySizeLimit,
                "production job sets no explicit body_size_limit (absent or 0 = no limit)"
                    .to_string(),
            );
        }
        if !limit_is_set(cfg.label_value_length_limit) {
            push(
                LintRule::MissingLabelValueLengthLimit,
                "production job sets no explicit label_value_length_limit (absent or 0 = no limit)"
                    .to_string(),
            );
        }
    }

    if cfg.honor_labels && !is_honor_labels_exempt(&cfg.job_name) {
        push(
            LintRule::HonorLabelsOutsideFederation,
            "honor_labels: true is only permitted for federation/Pushgateway jobs".to_string(),
        );
    }

    if is_federation_job(cfg) {
        if !cfg.honor_labels {
            push(
                LintRule::FederationMissingHonorLabels,
                "federation job does not set honor_labels: true, so scraped                  labels are rewritten instead of honoured"
                    .to_string(),
            );
        }
        for pattern in &cfg.match_patterns {
            if is_catch_all_match(pattern) {
                push(
                    LintRule::FederationCatchAllMatch,
                    format!(
                        "federation match[] {pattern:?} is a catch-all; narrow it                          to recording-rule aggregates or specific series"
                    ),
                );
            }
        }
    }

    // scrape_timeout defaults to scrape_interval in Prometheus, so
    // only an explicit timeout can violate the bound; the interval
    // it is compared against defaults to 60s.
    if let Some(timeout) = &cfg.scrape_timeout {
        let interval_text = cfg
            .scrape_interval
            .clone()
            .unwrap_or_else(|| format!("{}s", DEFAULT_SCRAPE_INTERVAL_SECS));
        match (parse_duration(timeout), parse_duration(&interval_text)) {
            (Ok(t), Ok(i)) => {
                if t > i {
                    push(
                        LintRule::ScrapeTimeoutExceedsInterval,
                        format!(
                            "scrape_timeout {timeout} exceeds scrape_interval {interval_text}"
                        ),
                    );
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                push(LintRule::InvalidDuration, e);
            }
        }
    } else if let Some(interval) = &cfg.scrape_interval {
        if let Err(e) = parse_duration(interval) {
            push(LintRule::InvalidDuration, e);
        }
    }

    findings
}

/// Lint a whole Prometheus configuration's scrape jobs.
pub fn lint_scrape_configs(configs: &[ScrapeConfig]) -> Vec<LintFinding> {
    configs.iter().flat_map(lint_scrape_config).collect()
}
