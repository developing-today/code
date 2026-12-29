use idp_provider::k8s_job_lint::{JobRule, JobSpec, lint_job, lint_jobs};

fn job(
    name: &str,
    deadline: Option<i64>,
    ttl: Option<i64>,
    non_retry: Vec<i32>,
    covered: Vec<i32>,
) -> JobSpec {
    JobSpec {
        name: name.into(),
        active_deadline_seconds: deadline,
        ttl_seconds_after_finished: ttl,
        non_retryable_exit_codes: non_retry,
        fail_job_exit_codes: covered,
    }
}

#[test]
fn compliant_job_passes() {
    assert!(lint_job(&job("etl", Some(3600), Some(600), vec![2], vec![2])).is_empty());
}

#[test]
fn missing_deadline_is_flagged() {
    let f = lint_job(&job("etl", None, Some(600), vec![], vec![]));
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule, JobRule::MissingOrInvalidDeadline);
}

#[test]
fn non_positive_deadline_is_flagged() {
    let f = lint_job(&job("etl", Some(0), Some(600), vec![], vec![]));
    assert!(
        f.iter()
            .any(|x| x.rule == JobRule::MissingOrInvalidDeadline)
    );
}

#[test]
fn missing_ttl_is_flagged() {
    let f = lint_job(&job("etl", Some(60), None, vec![], vec![]));
    assert!(f.iter().any(|x| x.rule == JobRule::MissingOrInvalidTtl));
}

#[test]
fn uncovered_non_retryable_exit_code_is_flagged() {
    let f = lint_job(&job("etl", Some(60), Some(60), vec![2, 42], vec![2]));
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule, JobRule::NonRetryableExitCodeNotCovered);
    assert!(f[0].detail.contains("42"));
}

#[test]
fn set_audit_aggregates_findings() {
    let jobs = vec![
        job("ok", Some(1), Some(0), vec![], vec![]),
        job("bad", None, None, vec![], vec![]),
    ];
    assert_eq!(lint_jobs(&jobs).len(), 2);
}
