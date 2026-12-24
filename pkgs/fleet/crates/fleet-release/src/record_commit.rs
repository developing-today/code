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
    if policy.max_attempts == 0 {
        return Err(BackendError::InvalidData(
            "record retry policy max_attempts must be >= 1".to_string(),
        ));
    }
    if path.trim().is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(BackendError::InvalidData(
            "record path must be a safe relative repository path".to_string(),
        ));
    }
    if commit_message.trim().is_empty() {
        return Err(BackendError::InvalidData(
            "record commit_message must not be empty".to_string(),
        ));
    }
    let mut last_reason = String::new();
    for attempt in 1..=policy.max_attempts {
        let snap = recorder.read_main_file(path)?;
        if snap.head_oid.trim().is_empty()
            || snap
                .head_oid
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
            || (snap.head_oid.len() >= 40 && snap.head_oid.bytes().all(|b| b == b'0'))
        {
            return Err(BackendError::InvalidData(
                "main snapshot head_oid must be a valid non-zero commit OID".to_string(),
            ));
        }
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
                if let Some(tip) = ledger_tip.as_deref() {
                    if tip.trim().is_empty()
                        || tip.chars().any(|c| c.is_whitespace() || c.is_control())
                        || tip == snap.head_oid
                    {
                        return Err(BackendError::InvalidData(
                            "push reported Landed without advancing head_oid".to_string(),
                        ));
                    }
                }
                return Ok(RecordOutcome::Recorded {
                    attempts: attempt,
                    new_head: ledger_tip,
                });
            }
            PushResult::Rejected(info) => {
                last_reason = if info.reason.trim().is_empty() {
                    "rejected (no reason provided)".to_string()
                } else {
                    info.reason
                };
            }
            PushResult::Unknown(detail) => {
                last_reason = if detail.trim().is_empty() {
                    "unknown push outcome (no detail provided)".to_string()
                } else {
                    detail
                };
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;
    use crate::store::RejectInfo;

    struct DummyClock {
        sleeps: Cell<u32>,
    }

    impl DummyClock {
        fn new() -> Self {
            Self {
                sleeps: Cell::new(0),
            }
        }
    }

    impl Clock for DummyClock {
        fn now(&self) -> crate::grammar::UtcStamp {
            unreachable!("clock.now is not invoked by record_with_retry")
        }

        fn sleep(&self, _duration: Duration) {
            self.sleeps.set(self.sleeps.get() + 1);
        }

        fn jitter(&self, _max_seconds: u64) -> u64 {
            0
        }
    }

    struct StubRecorder {
        head_oid: String,
        content: String,
        reads: Cell<u32>,
        pushes: Cell<u32>,
        reject_reason: Option<String>,
    }

    impl StubRecorder {
        fn new(head_oid: &str, content: &str, reject_reason: Option<&str>) -> Self {
            Self {
                head_oid: head_oid.to_string(),
                content: content.to_string(),
                reads: Cell::new(0),
                pushes: Cell::new(0),
                reject_reason: reject_reason.map(str::to_string),
            }
        }
    }

    impl MainRecorder for StubRecorder {
        fn read_main_file(&self, _path: &str) -> Result<MainFileSnapshot, BackendError> {
            self.reads.set(self.reads.get() + 1);
            Ok(MainFileSnapshot {
                head_oid: self.head_oid.clone(),
                content: self.content.clone(),
            })
        }

        fn push_record_commit(
            &self,
            _expected_head: &str,
            _path: &str,
            _new_content: &str,
            _commit_message: &str,
        ) -> Result<PushResult, BackendError> {
            self.pushes.set(self.pushes.get() + 1);
            match &self.reject_reason {
                Some(reason) => Ok(PushResult::Rejected(RejectInfo {
                    ref_name: None,
                    reason: reason.clone(),
                })),
                None => Ok(PushResult::Landed {
                    ledger_tip: Some("h1".to_string()),
                }),
            }
        }
    }

    #[test]
    fn rejects_zero_max_attempts_without_reading_main() {
        let rec = StubRecorder::new("h0", "v1", None);
        let clock = DummyClock::new();
        let policy = RecordRetryPolicy {
            max_attempts: 0,
            ..RecordRetryPolicy::default()
        };
        let err = record_with_retry(&rec, &clock, policy, "VERSION", "record deploy", |_| {
            Ok("v2".to_string())
        })
        .expect_err("max_attempts == 0 must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));
        assert_eq!(rec.reads.get(), 0);
        assert_eq!(rec.pushes.get(), 0);
    }

    #[test]
    fn rejects_blank_path_and_commit_message() {
        let rec = StubRecorder::new("h0", "v1", None);
        let clock = DummyClock::new();
        let err = record_with_retry(
            &rec,
            &clock,
            RecordRetryPolicy::default(),
            "   ",
            "record deploy",
            |_| Ok("v2".to_string()),
        )
        .expect_err("blank path must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));

        let err = record_with_retry(
            &rec,
            &clock,
            RecordRetryPolicy::default(),
            "VERSION",
            "\t\n",
            |_| Ok("v2".to_string()),
        )
        .expect_err("blank commit_message must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));
        assert_eq!(rec.reads.get(), 0);
    }

    #[test]
    fn rejects_blank_snapshot_head_oid_before_push() {
        let rec = StubRecorder::new("  ", "v1", None);
        let clock = DummyClock::new();
        let err = record_with_retry(
            &rec,
            &clock,
            RecordRetryPolicy::default(),
            "VERSION",
            "record deploy",
            |_| Ok("v2".to_string()),
        )
        .expect_err("blank snapshot head_oid must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));
        assert_eq!(rec.reads.get(), 1);
        assert_eq!(rec.pushes.get(), 0);
    }

    #[test]
    fn single_rejected_attempt_exhausts_without_sleeping() {
        let rec = StubRecorder::new("h0", "v1", Some("non-fast-forward"));
        let clock = DummyClock::new();
        let policy = RecordRetryPolicy {
            max_attempts: 1,
            ..RecordRetryPolicy::default()
        };
        let outcome = record_with_retry(&rec, &clock, policy, "VERSION", "record deploy", |_| {
            Ok("v2".to_string())
        })
        .expect("single rejected attempt returns Exhausted");
        assert_eq!(
            outcome,
            RecordOutcome::Exhausted {
                attempts: 1,
                last_reason: "non-fast-forward".to_string(),
            }
        );
        assert_eq!(clock.sleeps.get(), 0);
    }

    #[test]
    fn rejects_traversal_or_absolute_record_paths() {
        let rec = StubRecorder::new("h0", "v1", None);
        let clock = DummyClock::new();
        for bad in ["/etc/passwd", "../VERSION", "a/../b", "a\\b", "a\nb"] {
            let err = record_with_retry(
                &rec,
                &clock,
                RecordRetryPolicy::default(),
                bad,
                "record deploy",
                |_| Ok("v2".to_string()),
            )
            .expect_err("unsafe path must fail closed");
            assert!(matches!(err, BackendError::InvalidData(_)), "path={bad:?}");
        }
        assert_eq!(rec.reads.get(), 0);
    }

    #[test]
    fn rejects_all_zero_or_whitespace_head_oid_and_unchanged_landed_tip() {
        let clock = DummyClock::new();
        let zero_oid = "0".repeat(40);
        let rec_zero = StubRecorder::new(&zero_oid, "v1", None);
        let err = record_with_retry(
            &rec_zero,
            &clock,
            RecordRetryPolicy::default(),
            "VERSION",
            "record deploy",
            |_| Ok("v2".to_string()),
        )
        .expect_err("all-zero head_oid must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));
        assert_eq!(rec_zero.pushes.get(), 0);

        // StubRecorder returns ledger_tip = Some("h1"); if snapshot head_oid is already "h1",
        // reporting Landed without advancing head_oid must fail closed.
        let rec_same = StubRecorder::new("h1", "v1", None);
        let err = record_with_retry(
            &rec_same,
            &clock,
            RecordRetryPolicy::default(),
            "VERSION",
            "record deploy",
            |_| Ok("v2".to_string()),
        )
        .expect_err("unchanged landed tip must fail closed");
        assert!(matches!(err, BackendError::InvalidData(_)));
    }
}
