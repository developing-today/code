//! Loki LogQL audit tests (issue #25205). Oracle: a
//! literal line filter (`|=` / `!=`) precedes any
//! `| json` / `| logfmt` parser stage, and no
//! high-cardinality label is used as a stream selector.

use idp_provider::logql_lint::{Problem, evaluate, evaluate_all};

#[test]
fn filter_before_parser_passes() {
    assert_eq!(
        evaluate(r#"{job="api"} |= "timeout" | json | level="error""#),
        Vec::<Problem>::new()
    );
    assert_eq!(
        evaluate(r#"{job="api"} != "healthcheck" | logfmt | status >= 500"#),
        Vec::<Problem>::new()
    );
    // No parser stage at all: nothing to order against.
    assert_eq!(
        evaluate(r#"{job="api"} |= "timeout""#),
        Vec::<Problem>::new()
    );
}

#[test]
fn parser_before_any_filter_is_flagged() {
    assert_eq!(
        evaluate(r#"{job="api"} | json | level="error""#),
        vec![Problem::ParserBeforeLineFilter("json".to_string())]
    );
    // A filter that arrives only after the parser does
    // not cure the ordering.
    assert_eq!(
        evaluate(r#"{job="api"} | logfmt |= "timeout""#),
        vec![Problem::ParserBeforeLineFilter("logfmt".to_string())]
    );
}

#[test]
fn high_cardinality_selector_labels_are_flagged() {
    assert_eq!(
        evaluate(r#"{job="api", request_id="abc-123"} |= "timeout""#),
        vec![Problem::HighCardinalitySelectorLabel(
            "request_id".to_string()
        )]
    );
    assert_eq!(
        evaluate(r#"{job="api", url=~"https://.+""} |= "timeout""#),
        vec![Problem::HighCardinalitySelectorLabel("url".to_string())]
    );
    // The same label used as a post-parser label filter
    // is fine — it is not a stream selector.
    assert_eq!(
        evaluate(r#"{job="api"} |= "timeout" | json | request_id="abc-123""#),
        Vec::<Problem>::new()
    );
}

#[test]
fn missing_selector_is_flagged() {
    assert_eq!(
        evaluate(r#"|= "timeout" | json"#),
        vec![Problem::MissingStreamSelector]
    );
}

#[test]
fn quoted_pipes_and_parser_words_are_not_stages() {
    // The filter literal contains a pipe and the word
    // json; neither is a pipeline stage.
    assert_eq!(
        evaluate(r#"{job="api"} |= "a | json b" | logfmt"#),
        Vec::<Problem>::new()
    );
}

#[test]
fn evaluate_all_reports_only_violations_in_order() {
    let findings = evaluate_all(&[
        r#"{job="api"} |= "timeout" | json"#,
        r#"{job="api"} | json"#,
        r#"{job="api", trace_id="t-1"} |= "timeout""#,
    ]);
    assert_eq!(findings.len(), 2);
    assert_eq!(
        findings[0].problems,
        vec![Problem::ParserBeforeLineFilter("json".to_string())]
    );
    assert_eq!(
        findings[1].problems,
        vec![Problem::HighCardinalitySelectorLabel(
            "trace_id".to_string()
        )]
    );
}
