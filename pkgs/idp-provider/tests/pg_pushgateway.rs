//! Conformance tests for #24981 (Pushgateway teardown + staleness).
//! Oracles: the Pushgateway HTTP API grouping-key delete semantics
//! and the alert expression `time() - push_time_seconds > threshold`.
use idp_provider::pushgateway::{
    GroupingKey, PushgatewayError, Staleness, alerts, escape_segment, evaluate_staleness,
    staleness_alert_expression,
};

#[test]
fn teardown_path_is_delete_on_grouping_key() {
    let key = GroupingKey::new("batch_import", &[("instance", "host1")]).unwrap();
    let req = key.teardown_request();
    assert_eq!(req.method, "DELETE");
    assert_eq!(req.path, "/metrics/job/batch_import/instance/host1");
}

#[test]
fn teardown_path_without_labels_is_job_only() {
    let key = GroupingKey::new("nightly", &[]).unwrap();
    assert_eq!(key.metrics_path(), "/metrics/job/nightly");
}

#[test]
fn label_order_is_preserved() {
    let key = GroupingKey::new("j", &[("b", "2"), ("a", "1")]).unwrap();
    assert_eq!(key.metrics_path(), "/metrics/job/j/b/2/a/1");
}

#[test]
fn slash_in_value_uses_base64_escaping() {
    // "a/b" base64url-nopad is "YS9i"; the segment must not contain
    // a literal slash (that would change the grouping-key arity).
    assert_eq!(escape_segment("a/b"), "@base64YS9i");
    assert_eq!(escape_segment("plain"), "plain");
    let key = GroupingKey::new("j", &[("path", "a/b")]).unwrap();
    assert_eq!(key.metrics_path(), "/metrics/job/j/path/@base64YS9i");
}

#[test]
fn invalid_grouping_keys_are_rejected() {
    assert_eq!(GroupingKey::new("", &[]), Err(PushgatewayError::EmptyJob));
    assert!(matches!(
        GroupingKey::new("j", &[("9bad", "v")]),
        Err(PushgatewayError::InvalidLabelName(_))
    ));
    assert!(matches!(
        GroupingKey::new("j", &[("ok", "")]),
        Err(PushgatewayError::EmptyLabelValue(_))
    ));
    assert!(matches!(
        GroupingKey::new("j", &[("a", "1"), ("a", "2")]),
        Err(PushgatewayError::DuplicateLabel(_))
    ));
}

#[test]
fn staleness_threshold_boundary() {
    // age == threshold does not fire (the expression is strict >);
    // age just past it does.
    assert_eq!(
        evaluate_staleness(1_000.0, Some(700.0), 300.0),
        Staleness::Fresh { age_seconds: 300.0 }
    );
    assert!(alerts(&evaluate_staleness(1_000.0, Some(699.0), 300.0)));
    assert!(!alerts(&evaluate_staleness(1_000.0, Some(900.0), 300.0)));
}

#[test]
fn never_pushed_and_clock_skew_do_not_alert_as_fresh() {
    assert_eq!(
        evaluate_staleness(1_000.0, None, 300.0),
        Staleness::NeverPushed
    );
    assert!(!alerts(&Staleness::NeverPushed));
    match evaluate_staleness(1_000.0, Some(1_050.0), 300.0) {
        Staleness::ClockSkew { ahead_seconds } => assert_eq!(ahead_seconds, 50.0),
        other => panic!("expected ClockSkew, got {other:?}"),
    }
}

#[test]
fn alert_expression_shape() {
    assert_eq!(
        staleness_alert_expression(300),
        "time() - push_time_seconds > 300"
    );
    assert_eq!(
        staleness_alert_expression(3600),
        "time() - push_time_seconds > 3600"
    );
}
