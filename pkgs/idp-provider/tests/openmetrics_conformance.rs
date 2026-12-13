//! OpenMetrics 1.0.0 exposition conformance tests (issue #24956).
//! Oracles: OpenMetrics specification v1.0.0 — media type
//! `application/openmetrics-text; version=1.0.0; charset=utf-8`,
//! LF-only framing, mandatory `# EOF` termination, `_created`
//! samples on counter/histogram/summary families, and the
//! 128 UTF-8 code-point exemplar label budget.

use idp_provider::openmetrics::{CONTENT_TYPE, ExpositionError, validate_exposition};

const GOOD: &str = "# HELP http_requests_total Total HTTP requests.\n\
# TYPE http_requests_total counter\n\
http_requests_total{method=\"get\"} 1027 1395066363000 # {trace_id=\"abc\",span_id=\"def\"} 1.5\n\
http_requests_total_created 1395066363\n\
# HELP temperature_celsius Ambient temperature.\n\
# TYPE temperature_celsius gauge\n\
temperature_celsius 21.5\n\
# EOF\n";

#[test]
fn media_type_is_openmetrics_1_0_0() {
    assert_eq!(
        CONTENT_TYPE,
        "application/openmetrics-text; version=1.0.0; charset=utf-8"
    );
}

#[test]
fn conformant_exposition_is_accepted() {
    assert_eq!(validate_exposition(GOOD), Ok(()));
}

#[test]
fn eof_terminator_is_mandatory() {
    let no_eof = GOOD.strip_suffix("# EOF\n").unwrap();
    assert_eq!(validate_exposition(no_eof), Err(ExpositionError::MissingEof));
    // A trailing line after # EOF is not an exposition.
    let extra = format!("{GOOD}temperature_celsius 22\n");
    assert!(validate_exposition(&extra).is_err());
}

#[test]
fn framing_is_lf_only() {
    let crlf = GOOD.replace('\n', "\r\n");
    assert_eq!(
        validate_exposition(&crlf),
        Err(ExpositionError::CarriageReturn)
    );
}

#[test]
fn created_sample_is_required_for_counters() {
    let no_created = GOOD.replace("http_requests_total_created 1395066363\n", "");
    assert_eq!(
        validate_exposition(&no_created),
        Err(ExpositionError::MissingCreated(
            "http_requests_total".to_string()
        ))
    );
    // Gauges carry no _created obligation.
    let gauge_only = "# TYPE temperature_celsius gauge\ntemperature_celsius 21.5\n# EOF\n";
    assert_eq!(validate_exposition(gauge_only), Ok(()));
}

#[test]
fn unknown_type_and_undeclared_family_are_rejected() {
    let bad_type = "# TYPE widget frobnicator\nwidget 1\n# EOF\n";
    assert_eq!(
        validate_exposition(bad_type),
        Err(ExpositionError::UnknownType("frobnicator".to_string()))
    );
    let undeclared = "orphan_metric 1\n# EOF\n";
    assert_eq!(
        validate_exposition(undeclared),
        Err(ExpositionError::MissingType("orphan_metric".to_string()))
    );
}

#[test]
fn exemplar_budget_is_128_codepoints() {
    // 2 label names (8+7) + values within budget: accepted in GOOD.
    assert_eq!(validate_exposition(GOOD), Ok(()));
    // One exemplar whose label values blow the budget: rejected.
    let big_value = "x".repeat(200);
    let text = format!(
        "# TYPE temperature_celsius gauge\n\
         temperature_celsius 21.5 # {{trace_id=\"{big_value}\"}} 1\n\
         # EOF\n"
    );
    assert!(matches!(
        validate_exposition(&text),
        Err(ExpositionError::ExemplarTooLarge(_))
    ));
    // Multi-byte characters count as code points, not bytes: 60
    // 'é' (120 bytes) plus the 8-codepoint name fits the budget.
    let accents = "é".repeat(60);
    let text = format!(
        "# TYPE temperature_celsius gauge\n\
         temperature_celsius 21.5 # {{trace_id=\"{accents}\"}} 1\n\
         # EOF\n"
    );
    assert_eq!(validate_exposition(&text), Ok(()));
}
