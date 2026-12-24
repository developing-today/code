//! OpenTelemetry Collector filterprocessor policy lint (issue #25451).
//!
//! Oracles: the filterprocessor's `error_mode` defaults to
//! `ignore`, so a pipeline that never sets it silently swallows
//! every OTTL condition error — a typo in a filter statement then
//! drops (or keeps) telemetry with no signal. The drop signal the
//! collector does expose is the pair
//! `otelcol_processor_incoming_items` /
//! `otelcol_processor_outgoing_items`: the drop ratio
//! `(incoming - outgoing) / incoming` is only actionable if an
//! alert compares the two with an explicit threshold; without
//! one, a filter that starts dropping everything is invisible.

/// One filterprocessor instance, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilterProcessor {
    pub name: String,
    /// Configured `error_mode` (`ignore` / `propagate`); `None`
    /// means the config never sets it and the `ignore` default
    /// applies.
    pub error_mode: Option<String>,
    /// Items received in the measurement window.
    pub incoming_items: u64,
    /// Items forwarded in the same window.
    pub outgoing_items: u64,
    /// Drop-ratio alert threshold, in whole percent; `None`
    /// means no drop-ratio alert compares incoming vs outgoing.
    pub drop_alert_threshold_percent: Option<u32>,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtelFilterRule {
    /// `error_mode` is unset; the silent `ignore` default applies.
    ErrorModeNotExplicit,
    /// `error_mode: ignore` is set explicitly; OTTL errors are
    /// swallowed by configuration, not just by default.
    ErrorModeIgnore,
    /// No drop-ratio alert compares incoming vs outgoing items.
    MissingDropRatioAlert,
    /// The observed drop ratio exceeds the alert threshold.
    DropRatioExceedsThreshold,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtelFilterFinding {
    pub rule: OtelFilterRule,
    pub detail: String,
}

/// Drop ratio in whole percent; 0 when nothing was received
/// (no division by zero, and nothing received is nothing dropped).
#[must_use]
pub fn drop_ratio_percent(incoming_items: u64, outgoing_items: u64) -> u64 {
    if incoming_items == 0 {
        return 0;
    }
    let dropped = incoming_items.saturating_sub(outgoing_items);
    dropped * 100 / incoming_items
}

/// Lint one filterprocessor instance.
#[must_use]
pub fn lint_filter_processor(p: &FilterProcessor) -> Vec<OtelFilterFinding> {
    let mut out = Vec::new();
    match p.error_mode.as_deref() {
        None => out.push(OtelFilterFinding {
            rule: OtelFilterRule::ErrorModeNotExplicit,
            detail: format!(
                "{}: error_mode is unset; the ignore default silently swallows OTTL errors",
                p.name
            ),
        }),
        Some("ignore") => out.push(OtelFilterFinding {
            rule: OtelFilterRule::ErrorModeIgnore,
            detail: format!(
                "{}: error_mode: ignore swallows OTTL errors; use propagate or record an exception",
                p.name
            ),
        }),
        _ => {}
    }
    match p.drop_alert_threshold_percent {
        None => out.push(OtelFilterFinding {
            rule: OtelFilterRule::MissingDropRatioAlert,
            detail: format!(
                "{}: no drop-ratio alert compares otelcol_processor_incoming_items vs otelcol_processor_outgoing_items",
                p.name
            ),
        }),
        Some(threshold) => {
            let ratio = drop_ratio_percent(p.incoming_items, p.outgoing_items);
            if ratio > u64::from(threshold) {
                out.push(OtelFilterFinding {
                    rule: OtelFilterRule::DropRatioExceedsThreshold,
                    detail: format!(
                        "{}: drop ratio {ratio}% exceeds alert threshold {threshold}%",
                        p.name
                    ),
                });
            }
        }
    }
    out
}

/// Lint a whole pipeline set.
#[must_use]
pub fn lint_filter_processors(ps: &[FilterProcessor]) -> Vec<OtelFilterFinding> {
    ps.iter().flat_map(lint_filter_processor).collect()
}
