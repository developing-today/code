//! OpenMetrics 1.0 exposition conformance tests (code#24956).
//!
//! Oracle: the OpenMetrics 1.0 exposition rules as modelled in
//! `idp_provider::openmetrics` — the exact 1.0.0 content type,
//! LF-only framing, the terminating `# EOF` line, `_created`
//! samples on counter-family kinds, and the 128 UTF-8 code-point
//! exemplar budget counted in code points, not bytes.

use idp_provider::openmetrics::{
    CONTENT_TYPE, Exemplar, MAX_EXEMPLAR_CODE_POINTS, MetricFamily, MetricKind, Sample, Violation,
    is_openmetrics_content_type, render, validate,
};

fn counter_family() -> MetricFamily {
    MetricFamily {
        name: "http_requests".into(),
        kind: MetricKind::Counter,
        help: "Total HTTP requests.".into(),
        created: Some(1_700_000_000.5),
        samples: vec![Sample {
            name: "http_requests_total".into(),
            labels: vec![("method".into(), "get".into())],
            value: 42.0,
            timestamp: None,
            exemplar: None,
        }],
    }
}

#[test]
fn content_type_is_exactly_openmetrics_1_0_0() {
    assert_eq!(
        CONTENT_TYPE,
        "application/openmetrics-text; version=1.0.0; charset=utf-8"
    );
    assert!(is_openmetrics_content_type(CONTENT_TYPE));
    // Legacy Prometheus text type and a versionless type are not
    // OpenMetrics 1.0.
    assert!(!is_openmetrics_content_type(
        "text/plain; version=0.0.4; charset=utf-8"
    ));
    assert!(!is_openmetrics_content_type("application/openmetrics-text"));
    assert!(!is_openmetrics_content_type(
        "application/openmetrics-text; version=0.0.4; charset=utf-8"
    ));
}

#[test]
fn rendered_exposition_is_lf_only_and_eof_terminated() {
    let text = render(&[counter_family()]);
    assert!(!text.contains('\r'), "exposition must be LF-only: {text:?}");
    assert!(
        text.ends_with("# EOF\n"),
        "exposition must end with the # EOF line: {text:?}"
    );
    assert_eq!(validate(&text), Ok(()));
}

#[test]
fn crlf_framing_is_a_violation() {
    let text = render(&[counter_family()]).replace('\n', "\r\n");
    let violations = validate(&text).unwrap_err();
    assert!(violations.contains(&Violation::CrFraming), "{violations:?}");
}

#[test]
fn missing_eof_and_trailing_content_are_violations() {
    let text = render(&[counter_family()]);
    let no_eof = text.replace("# EOF\n", "");
    assert!(
        validate(&no_eof)
            .unwrap_err()
            .contains(&Violation::MissingEof)
    );

    let trailing = format!("{text}extra_sample 1\n");
    assert!(
        validate(&trailing)
            .unwrap_err()
            .contains(&Violation::TrailingAfterEof)
    );
}

#[test]
fn counter_family_renders_created_and_its_absence_is_a_violation() {
    let text = render(&[counter_family()]);
    assert!(
        text.contains("http_requests_created 1700000000.5\n"),
        "{text}"
    );

    let mut no_created = counter_family();
    no_created.created = None;
    let text = render(&[no_created]);
    let violations = validate(&text).unwrap_err();
    assert!(
        violations.contains(&Violation::MissingCreated {
            family: "http_requests".into()
        }),
        "{violations:?}"
    );

    // Gauges carry no _created obligation.
    let gauge = MetricFamily {
        name: "temperature".into(),
        kind: MetricKind::Gauge,
        help: "Degrees.".into(),
        created: None,
        samples: vec![Sample {
            name: "temperature".into(),
            labels: vec![],
            value: 21.5,
            timestamp: None,
            exemplar: None,
        }],
    };
    assert_eq!(validate(&render(&[gauge])), Ok(()));
}

#[test]
fn exemplar_budget_is_128_code_points() {
    let at_budget = "x".repeat(MAX_EXEMPLAR_CODE_POINTS);
    let over_budget = "x".repeat(MAX_EXEMPLAR_CODE_POINTS + 1);
    let mk = |v: String| Exemplar {
        labels: vec![("trace_id".into(), v)],
        value: 1.0,
        timestamp: None,
    };
    assert!(mk(at_budget).within_budget());
    assert!(!mk(over_budget).within_budget());
}

#[test]
fn exemplar_budget_counts_code_points_not_bytes() {
    // 'é' is one code point but two UTF-8 bytes: 128 of them are
    // within budget although the byte length is 256.
    let value = "é".repeat(MAX_EXEMPLAR_CODE_POINTS);
    assert_eq!(value.len(), 2 * MAX_EXEMPLAR_CODE_POINTS);
    let mut family = counter_family();
    family.samples[0].exemplar = Some(Exemplar {
        labels: vec![("trace_id".into(), value)],
        value: 1.0,
        timestamp: None,
    });
    assert_eq!(validate(&render(&[family])), Ok(()));

    let mut family = counter_family();
    family.samples[0].exemplar = Some(Exemplar {
        labels: vec![("trace_id".into(), "é".repeat(MAX_EXEMPLAR_CODE_POINTS + 1))],
        value: 1.0,
        timestamp: None,
    });
    let violations = validate(&render(&[family])).unwrap_err();
    assert!(
        violations.iter().any(|v| matches!(
            v,
            Violation::ExemplarOverBudget { code_points, .. }
            if *code_points == MAX_EXEMPLAR_CODE_POINTS + 1
        )),
        "{violations:?}"
    );
}
