//! Race-safe record-commit retry loop matching `.github/scripts/record-worker-deploy.sh`.
//!
//! Pure over the [`MainRecorder`] and [`Clock`] traits so it is directly
//! property- and model-testable without spawning git or sleeping in tests.

use std::time::Duration;

use crate::store::{BackendError, Clock, PushResult};

/// Default retry policy numbers matching `.github/scripts/record-worker-deploy.sh`.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 8;
pub const DEFAULT_RETRY_BASE_SECONDS: u64 = 2;
pub const DEFAULT_JITTER_MAX_SECONDS: u64 = 5;

/// Policy for bounded jittered retries on non-fast-forward rejections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordRetryPolicy {
    pub max_attempts: u32,
    pub retry_base_seconds: u64,
    pub jitter_max_seconds: u64,
}

impl Default for RecordRetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            retry_base_seconds: DEFAULT_RETRY_BASE_SECONDS,
            jitter_max_seconds: DEFAULT_JITTER_MAX_SECONDS,
        }
    }
}

impl RecordRetryPolicy {
    pub fn backoff_delay(&self, attempt: u32, jitter_s: u64) -> Duration {
        let base = (attempt as u64).saturating_mul(self.retry_base_seconds);
        let jitter = jitter_s.min(self.jitter_max_seconds);
        Duration::from_secs(base.saturating_add(jitter))
    }
}

/// Snapshot of a tracked record file on `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainFileSnapshot {
    pub head_oid: String,
    pub content: String,
}

/// Abstract remote `main` file updater (no force pushes).
pub trait MainRecorder {
    fn read_main_file(&self, path: &str) -> Result<MainFileSnapshot, BackendError>;
    fn push_record_commit(
        &self,
        expected_head: &str,
        path: &str,
        new_content: &str,
        commit_message: &str,
    ) -> Result<PushResult, BackendError>;
}

/// Outcome of [`record_with_retry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordOutcome {
    /// File already matched desired state (idempotent no-op).
    AlreadyRecorded { attempts: u32, head_oid: String },
    /// Record commit landed cleanly.
    Recorded {
        attempts: u32,
        new_head: Option<String>,
    },
    /// All retry attempts exhausted on non-FF rejections.
    Exhausted { attempts: u32, last_reason: String },
}

/// Pure helper: apply `update_fn` to `current`. Returns `None` if no byte change.
pub fn plan_record_commit<F>(current: &str, update_fn: F) -> Result<Option<String>, String>
where
    F: Fn(&str) -> Result<String, String>,
{
    let next = update_fn(current)?;
    if next == current {
        Ok(None)
    } else {
        Ok(Some(next))
    }
}

/// Run the race-safe record-commit loop:
/// fetch -> plan idempotent edit -> diff check -> commit -> push (no force);
/// on reject/unknown, backoff (`attempt * base + jitter`) and retry up to `max_attempts`.
pub fn record_with_retry<R: MainRecorder, C: Clock, F>(
    recorder: &R,
    clock: &C,
    policy: RecordRetryPolicy,
    path: &str,
    commit_message: &str,
    update_fn: F,
) -> Result<RecordOutcome, BackendError>
where
    F: Fn(&str) -> Result<String, String>,
{
    let mut last_reason = String::new();
    for attempt in 1..=policy.max_attempts {
        let snap = recorder.read_main_file(path)?;
        let planned =
            plan_record_commit(&snap.content, &update_fn).map_err(BackendError::InvalidData)?;
        let Some(new_content) = planned else {
            return Ok(RecordOutcome::AlreadyRecorded {
                attempts: attempt,
                head_oid: snap.head_oid,
            });
        };
        match recorder.push_record_commit(&snap.head_oid, path, &new_content, commit_message)? {
            PushResult::Landed { ledger_tip } => {
                return Ok(RecordOutcome::Recorded {
                    attempts: attempt,
                    new_head: ledger_tip,
                });
            }
            PushResult::Rejected(info) => {
                last_reason = info.reason;
            }
            PushResult::Unknown(detail) => {
                last_reason = detail;
            }
        }
        if attempt < policy.max_attempts {
            let jitter = clock.jitter(policy.jitter_max_seconds);
            clock.sleep(policy.backoff_delay(attempt, jitter));
        }
    }
    Ok(RecordOutcome::Exhausted {
        attempts: policy.max_attempts,
        last_reason,
    })
}
