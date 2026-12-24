use idp_provider::otel_filter_lint::{
    FilterProcessor, OtelFilterRule, drop_ratio_percent, lint_filter_processor,
};

fn p(name: &str, mode: Option<&str>, inc: u64, out: u64, thr: Option<u32>) -> FilterProcessor {
    FilterProcessor {
        name: name.into(),
        error_mode: mode.map(Into::into),
        incoming_items: inc,
        outgoing_items: out,
        drop_alert_threshold_percent: thr,
    }
}

#[test]
fn compliant_processor_passes() {
    assert!(lint_filter_processor(&p("f", Some("propagate"), 1000, 990, Some(10))).is_empty());
}

#[test]
fn unset_error_mode_is_flagged() {
    let f = lint_filter_processor(&p("f", None, 100, 100, Some(10)));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelFilterRule::ErrorModeNotExplicit)
    );
}

#[test]
fn explicit_ignore_is_flagged() {
    let f = lint_filter_processor(&p("f", Some("ignore"), 100, 100, Some(10)));
    assert!(f.iter().any(|x| x.rule == OtelFilterRule::ErrorModeIgnore));
}

#[test]
fn missing_drop_alert_is_flagged() {
    let f = lint_filter_processor(&p("f", Some("propagate"), 100, 50, None));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelFilterRule::MissingDropRatioAlert)
    );
}

#[test]
fn drop_ratio_math_and_threshold() {
    assert_eq!(drop_ratio_percent(200, 150), 25);
    assert_eq!(drop_ratio_percent(0, 0), 0);
    let f = lint_filter_processor(&p("f", Some("propagate"), 200, 150, Some(10)));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelFilterRule::DropRatioExceedsThreshold)
    );
    assert!(lint_filter_processor(&p("f", Some("propagate"), 200, 150, Some(50))).is_empty());
}
