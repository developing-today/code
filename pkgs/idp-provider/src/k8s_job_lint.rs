//! Kubernetes batch/v1 Job baseline lint (issue #25426).
//!
//! Oracles: the batch/v1 Job contract — a Job without
//! `activeDeadlineSeconds` can run forever; without
//! `ttlSecondsAfterFinished` its finished pods and record linger
//! until manual cleanup; and `podFailurePolicy` is the only
//! mechanism that fails a Job immediately on a non-retryable
//! container exit code instead of burning the whole
//! `backoffLimit` on a failure that can never succeed.

/// One Job manifest, reduced to what the baseline inspects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobSpec {
    pub name: String,
    pub active_deadline_seconds: Option<i64>,
    pub ttl_seconds_after_finished: Option<i64>,
    /// Exit codes the workload declares non-retryable.
    pub non_retryable_exit_codes: Vec<i32>,
    /// Exit codes covered by a `FailJob` podFailurePolicy rule.
    pub fail_job_exit_codes: Vec<i32>,
}

/// The baseline rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobRule {
    /// No `activeDeadlineSeconds`, or a non-positive one.
    MissingOrInvalidDeadline,
    /// No `ttlSecondsAfterFinished`, or a negative one.
    MissingOrInvalidTtl,
    /// A declared non-retryable exit code has no `FailJob` rule.
    NonRetryableExitCodeNotCovered,
}

/// One baseline violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobFinding {
    pub rule: JobRule,
    pub detail: String,
}

/// Lint one Job manifest.
#[must_use]
pub fn lint_job(job: &JobSpec) -> Vec<JobFinding> {
    let mut out = Vec::new();
    match job.active_deadline_seconds {
        Some(d) if d > 0 => {}
        other => out.push(JobFinding {
            rule: JobRule::MissingOrInvalidDeadline,
            detail: format!(
                "{}: activeDeadlineSeconds is {other:?}; a Job needs a positive deadline",
                job.name
            ),
        }),
    }
    match job.ttl_seconds_after_finished {
        Some(t) if t >= 0 => {}
        other => out.push(JobFinding {
            rule: JobRule::MissingOrInvalidTtl,
            detail: format!(
                "{}: ttlSecondsAfterFinished is {other:?}; finished Jobs need a TTL",
                job.name
            ),
        }),
    }
    for code in &job.non_retryable_exit_codes {
        if !job.fail_job_exit_codes.contains(code) {
            out.push(JobFinding {
                rule: JobRule::NonRetryableExitCodeNotCovered,
                detail: format!(
                    "{}: exit code {code} is non-retryable but no podFailurePolicy FailJob rule covers it",
                    job.name
                ),
            });
        }
    }
    out
}

/// Lint every Job; an empty result is a compliant set.
#[must_use]
pub fn lint_jobs(jobs: &[JobSpec]) -> Vec<JobFinding> {
    jobs.iter().flat_map(lint_job).collect()
}
