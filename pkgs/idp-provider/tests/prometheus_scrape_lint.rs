//! Prometheus scrape_config limits linter tests (issue #24881).
//! Oracles: the Prometheus configuration reference — the three
//! limit fields default to 0 = "no limit", `honor_labels` is only
//! appropriate for federation/Pushgateway jobs, and
//! `scrape_timeout` must be <= `scrape_interval`. Each rule gets a
//! violating and a compliant fixture.

use idp_provider::prom_lint::{
    LintRule, ScrapeConfig, is_catch_all_match, is_federation_job, is_honor_labels_exempt,
    lint_scrape_config, lint_scrape_configs, parse_duration,
};

fn production_job() -> ScrapeConfig {
    ScrapeConfig {
        job_name: "node-exporter".to_string(),
        production: true,
        honor_labels: false,
        sample_limit: Some(10_000),
        body_size_limit: Some(10 * 1024 * 1024),
        label_value_length_limit: Some(512),
        scrape_interval: Some("15s".to_string()),
        scrape_timeout: Some("10s".to_string()),
        metrics_path: None,
        match_patterns: vec![],
    }
}

fn federation_job() -> ScrapeConfig {
    let mut job = production_job();
    job.job_name = "prod-federate".to_string();
    job.honor_labels = true;
    job.metrics_path = Some("/federate".to_string());
    job.match_patterns = vec!["{__name__=\"job:http_requests:rate5m\"}".to_string()];
    job
}

fn rules(findings: &[idp_provider::prom_lint::LintFinding]) -> Vec<LintRule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn compliant_production_job_has_no_findings() {
    assert_eq!(lint_scrape_config(&production_job()), vec![]);
}

#[test]
fn missing_limits_flag_each_cap() {
    let mut job = production_job();
    job.sample_limit = None;
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::MissingSampleLimit]
    );

    let mut job = production_job();
    job.body_size_limit = None;
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::MissingBodySizeLimit]
    );

    let mut job = production_job();
    job.label_value_length_limit = None;
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::MissingLabelValueLengthLimit]
    );
}

#[test]
fn zero_limits_count_as_missing() {
    // Prometheus documents 0 as "no limit" for all three fields,
    // so an explicit 0 is not an explicit cap.
    let mut job = production_job();
    job.sample_limit = Some(0);
    job.body_size_limit = Some(0);
    job.label_value_length_limit = Some(0);
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![
            LintRule::MissingSampleLimit,
            LintRule::MissingBodySizeLimit,
            LintRule::MissingLabelValueLengthLimit
        ]
    );
}

#[test]
fn non_production_jobs_are_not_required_to_set_caps() {
    let mut job = production_job();
    job.production = false;
    job.sample_limit = None;
    job.body_size_limit = None;
    job.label_value_length_limit = None;
    assert_eq!(lint_scrape_config(&job), vec![]);
}

#[test]
fn honor_labels_flagged_outside_federation_and_pushgateway() {
    let mut job = production_job();
    job.honor_labels = true;
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::HonorLabelsOutsideFederation]
    );

    // Federation and Pushgateway jobs are the legitimate cases.
    for name in [
        "federation",
        "prod-federate",
        "pushgateway",
        "Pushgateway-main",
    ] {
        assert!(is_honor_labels_exempt(name), "{name}");
        let mut job = production_job();
        job.job_name = name.to_string();
        job.honor_labels = true;
        assert_eq!(lint_scrape_config(&job), vec![], "{name}");
    }
    assert!(!is_honor_labels_exempt("node-exporter"));
}

#[test]
fn scrape_timeout_must_not_exceed_interval() {
    let mut job = production_job();
    job.scrape_interval = Some("15s".to_string());
    job.scrape_timeout = Some("15s".to_string());
    assert_eq!(lint_scrape_config(&job), vec![]);

    job.scrape_timeout = Some("16s".to_string());
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::ScrapeTimeoutExceedsInterval]
    );

    // Compound durations compare by total length: 1m30s > 1m.
    job.scrape_interval = Some("1m".to_string());
    job.scrape_timeout = Some("1m30s".to_string());
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::ScrapeTimeoutExceedsInterval]
    );

    // An omitted interval defaults to 60s.
    job.scrape_interval = None;
    job.scrape_timeout = Some("61s".to_string());
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::ScrapeTimeoutExceedsInterval]
    );
    job.scrape_timeout = Some("60s".to_string());
    assert_eq!(lint_scrape_config(&job), vec![]);
}

#[test]
fn invalid_durations_are_findings_not_panics() {
    let mut job = production_job();
    job.scrape_timeout = Some("soon".to_string());
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::InvalidDuration]
    );
}

#[test]
fn duration_parser_units_and_compounds() {
    assert_eq!(parse_duration("300ms"), Ok(300));
    assert_eq!(parse_duration("15s"), Ok(15_000));
    assert_eq!(parse_duration("1m"), Ok(60_000));
    assert_eq!(parse_duration("1m30s"), Ok(90_000));
    assert_eq!(parse_duration("2h"), Ok(7_200_000));
    assert_eq!(parse_duration("1d"), Ok(86_400_000));
    assert_eq!(parse_duration("1w"), Ok(604_800_000));
    assert!(parse_duration("").is_err());
    assert!(parse_duration("10x").is_err());
    assert!(parse_duration("s").is_err());
}

#[test]
fn lint_all_aggregates_across_jobs() {
    let good = production_job();
    let mut bad = production_job();
    bad.job_name = "legacy-app".to_string();
    bad.sample_limit = None;
    bad.honor_labels = true;
    let findings = lint_scrape_configs(&[good, bad]);
    assert_eq!(findings.len(), 2);
    assert!(findings.iter().all(|f| f.job_name == "legacy-app"));
}

#[test]
fn compliant_federation_job_has_no_findings() {
    assert!(is_federation_job(&federation_job()));
    assert_eq!(lint_scrape_config(&federation_job()), vec![]);
}

#[test]
fn federation_job_missing_honor_labels_is_flagged() {
    // Issue #25114: federation without honor_labels: true loses
    // the upstream label set it exists to preserve.
    let mut job = federation_job();
    job.honor_labels = false;
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::FederationMissingHonorLabels]
    );

    // A /federate metrics_path marks a job as federation even
    // under an unrevealing name.
    let mut job = federation_job();
    job.job_name = "upstream-a".to_string();
    job.honor_labels = false;
    assert!(is_federation_job(&job));
    assert_eq!(
        rules(&lint_scrape_config(&job)),
        vec![LintRule::FederationMissingHonorLabels]
    );
    assert!(!is_federation_job(&production_job()));
}

#[test]
fn federation_catch_all_match_is_flagged() {
    for pattern in [
        "{__name__=~\".+\"}",
        "{__name__=~\".*\"}",
        ".*",
        ".+",
        "{}",
        "",
    ] {
        assert!(is_catch_all_match(pattern), "{pattern}");
        let mut job = federation_job();
        job.match_patterns = vec![pattern.to_string()];
        assert_eq!(
            rules(&lint_scrape_config(&job)),
            vec![LintRule::FederationCatchAllMatch],
            "{pattern}"
        );
    }
}

#[test]
fn federation_narrow_match_is_compliant() {
    for pattern in [
        "{__name__=\"job:http_requests:rate5m\"}",
        "{__name__=~\"http_.*\", job=\"api\"}",
        "{job=\"api\", __name__=~\".+\"}",
    ] {
        assert!(!is_catch_all_match(pattern), "{pattern}");
        let mut job = federation_job();
        job.match_patterns = vec![pattern.to_string()];
        assert_eq!(lint_scrape_config(&job), vec![], "{pattern}");
    }

    // Catch-all matchers on a non-federation job are not this
    // rule's concern.
    let mut job = production_job();
    job.match_patterns = vec!["{__name__=~\".+\"}".to_string()];
    assert_eq!(lint_scrape_config(&job), vec![]);
}
