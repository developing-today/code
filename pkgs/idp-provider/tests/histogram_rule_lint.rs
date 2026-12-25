//! Tests for the histogram_quantile recording-rule validator
//! (code#25081).
//!
//! Named oracle: the Prometheus `histogram_quantile` documentation
//! semantics — the canonical form
//! `histogram_quantile(φ, sum by (le, ...) (rate(<bucket>[w])))`
//! and the failure modes it warns about (rating after aggregation,
//! dropping `le`, losing the `+Inf` bucket that carries the total
//! count, out-of-range / NaN quantiles).

use idp_provider::histogram_rule_lint::{Violation, validate_histogram_quantile_rule};

const CANONICAL: &str =
    "histogram_quantile(0.9, sum by (le, job) (rate(http_request_duration_seconds_bucket[10m])))";

#[test]
fn canonical_rule_is_clean() {
    assert_eq!(validate_histogram_quantile_rule(CANONICAL), vec![]);
}

#[test]
fn canonical_variants_are_clean() {
    // irate instead of rate; trailing by-clause; extra grouping
    // labels; a non-literal quantile expression.
    assert_eq!(
        validate_histogram_quantile_rule(
            "histogram_quantile(0.99, sum by (le) (irate(http_request_duration_seconds_bucket[5m])))"
        ),
        vec![]
    );
    assert_eq!(
        validate_histogram_quantile_rule(
            "histogram_quantile(0.5, sum(rate(http_request_duration_seconds_bucket[10m])) by (le))"
        ),
        vec![]
    );
    assert_eq!(
        validate_histogram_quantile_rule(
            "histogram_quantile(0.9, sum without (instance) (rate(http_request_duration_seconds_bucket[10m])))"
        ),
        vec![]
    );
}

#[test]
fn non_quantile_expressions_are_out_of_scope() {
    assert_eq!(
        validate_histogram_quantile_rule("sum(rate(http_requests_total[5m]))"),
        vec![]
    );
    assert_eq!(validate_histogram_quantile_rule("up"), vec![]);
}

#[test]
fn missing_rate_is_flagged() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum by (le) (http_request_duration_seconds_bucket))",
    );
    assert_eq!(v, vec![Violation::MissingRate]);
}

#[test]
fn rate_after_aggregation_is_flagged() {
    // sum of raw counters first, rate second: exactly backwards.
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, rate(sum by (le) (http_request_duration_seconds_bucket[10m])))",
    );
    assert!(v.contains(&Violation::RateAfterAggregation), "{v:?}");
}

#[test]
fn bare_sum_collapses_le() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum(rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::LeNotPreserved]);
}

#[test]
fn by_without_le_is_flagged() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum by (job) (rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::LeNotPreserved]);
}

#[test]
fn without_le_is_flagged() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum without (le) (rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::LeNotPreserved]);
}

#[test]
fn plus_inf_filtered_out_is_flagged() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum by (le) (rate(http_request_duration_seconds_bucket{le!=\"+Inf\"}[10m])))",
    );
    assert_eq!(v, vec![Violation::PlusInfExcluded]);
}

#[test]
fn finite_only_le_matcher_is_flagged() {
    // Pinning le to one finite bound discards +Inf (and every
    // other bucket) just as surely.
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(0.9, sum by (le) (rate(http_request_duration_seconds_bucket{le=\"0.5\"}[10m])))",
    );
    assert_eq!(v, vec![Violation::PlusInfExcluded]);
}

#[test]
fn quantile_out_of_range_is_flagged() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(1.5, sum by (le) (rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::QuantileOutOfRange("1.5".to_string())]);
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(-0.1, sum by (le) (rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::QuantileOutOfRange("-0.1".to_string())]);
}

#[test]
fn nan_quantile_is_flagged_explicitly() {
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(NaN, sum by (le) (rate(http_request_duration_seconds_bucket[10m])))",
    );
    assert_eq!(v, vec![Violation::QuantileOutOfRange("NaN".to_string())]);
}

#[test]
fn multiple_violations_accumulate() {
    // No rate, bare sum, bad quantile: three findings, one pass.
    let v = validate_histogram_quantile_rule(
        "histogram_quantile(2, sum(http_request_duration_seconds_bucket))",
    );
    assert!(v.contains(&Violation::MissingRate), "{v:?}");
    assert!(v.contains(&Violation::LeNotPreserved), "{v:?}");
    assert!(
        v.contains(&Violation::QuantileOutOfRange("2".to_string())),
        "{v:?}"
    );
}
