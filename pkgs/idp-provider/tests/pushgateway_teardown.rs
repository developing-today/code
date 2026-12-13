//! Pushgateway telemetry teardown + staleness vectors (code#24981):
//! DELETE path construction with grouping keys, `@base64` escaping
//! for empty/slash values, and `time() - push_time_seconds`
//! staleness evaluation + alert rendering.

use idp_provider::pushgateway::{
    GroupingLabel, TeardownError, is_stale, staleness_alert_rule, staleness_expression,
    staleness_seconds, teardown_request,
};

fn label(name: &str, value: &str) -> GroupingLabel {
    GroupingLabel {
        name: name.to_string(),
        value: value.to_string(),
    }
}

#[test]
fn delete_url_carries_job_first_then_grouping_in_order() {
    let req = teardown_request(
        "http://pushgateway:9091",
        "nightly-etl",
        &[label("instance", "etl-3"), label("shard", "eu")],
    )
    .expect("teardown builds");
    assert_eq!(req.method, "DELETE");
    assert_eq!(
        req.url,
        "http://pushgateway:9091/metrics/job/nightly-etl/instance/etl-3/shard/eu"
    );
}

#[test]
fn trailing_slash_on_base_is_trimmed() {
    let req = teardown_request("http://pg:9091/", "job-a", &[]).expect("builds");
    assert_eq!(req.url, "http://pg:9091/metrics/job/job-a");
}

#[test]
fn slash_and_empty_values_use_base64_form() {
    // "a/b" in URL-safe base64 without padding is "YS9i"; "" is "".
    let req = teardown_request(
        "http://pg:9091",
        "job-a",
        &[label("path", "a/b"), label("stage", "")],
    )
    .expect("builds");
    assert_eq!(
        req.url,
        "http://pg:9091/metrics/job/job-a/path@base64/YS9i/stage@base64/"
    );
}

#[test]
fn plain_values_are_percent_encoded_not_segment_split() {
    let req = teardown_request("http://pg:9091", "job-a", &[label("q", "a b?c")])
        .expect("builds");
    assert_eq!(req.url, "http://pg:9091/metrics/job/job-a/q/a%20b%3Fc");
}

#[test]
fn invalid_inputs_are_rejected() {
    assert_eq!(
        teardown_request("http://pg:9091", "", &[]),
        Err(TeardownError::EmptyJob)
    );
    assert_eq!(
        teardown_request("http://pg:9091", "j", &[label("bad-name", "x")]),
        Err(TeardownError::InvalidLabelName("bad-name".to_string()))
    );
    assert_eq!(
        teardown_request(
            "http://pg:9091",
            "j",
            &[label("a", "1"), label("a", "2")]
        ),
        Err(TeardownError::DuplicateLabel("a".to_string()))
    );
}

#[test]
fn staleness_is_now_minus_push_time() {
    assert_eq!(staleness_seconds(1_000.0, Some(940.0)), Some(60.0));
    assert_eq!(staleness_seconds(1_000.0, None), None);
    assert_eq!(staleness_seconds(1_000.0, Some(f64::NAN)), None);
    // Clock skew: a future push timestamp clamps to zero age.
    assert_eq!(staleness_seconds(1_000.0, Some(1_050.0)), Some(0.0));
    assert!(is_stale(1_000.0, Some(900.0), 60.0));
    assert!(!is_stale(1_000.0, Some(940.0), 60.0));
    // No recorded push is stale by definition.
    assert!(is_stale(1_000.0, None, 60.0));
}

#[test]
fn alert_rule_uses_the_push_time_seconds_expression() {
    assert_eq!(
        staleness_expression("nightly-etl"),
        "time() - push_time_seconds{job=\"nightly-etl\"}"
    );
    let rule = staleness_alert_rule("nightly-etl", 900);
    assert!(rule.contains("alert: PushgatewayStalePush"));
    assert!(rule.contains("time() - push_time_seconds{job=\"nightly-etl\"} > 900"));
}
