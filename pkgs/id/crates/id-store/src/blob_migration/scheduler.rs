//! A rate-limited, resumable scheduler for bulk blob migrations
//! (`IDEA-0685`, #27653).
//!
//! [`super::BlobMigrationStore`] runs one migration crash-safely. A key
//! epoch rotation or a residency move touches every blob of a tenant, so
//! something has to decide which migrations run when, without starving
//! one tenant behind another or saturating the disk. [`MigrationScheduler`]
//! is that state machine:
//!
//! - **Fair.** Each tenant has its own queue, and [`MigrationScheduler::tick`]
//!   takes from tenants in turn, so a tenant with a million blobs does not
//!   hold back one with ten.
//! - **Rate limited.** A tick hands out at most a byte budget and a job
//!   count, and the scheduler never has more than a fixed number of jobs
//!   leased at once. A job larger than the byte budget is still handed out
//!   alone, so every job eventually runs.
//! - **Leased.** A handed-out job is leased to a worker until a deadline.
//!   [`MigrationScheduler::heartbeat`] extends it. A lease that lapses
//!   (the worker crashed) puts the job back at the head of its tenant's
//!   queue, so no job is lost and none runs twice at once.
//! - **Retried with backoff.** [`MigrationScheduler::fail`] requeues a job
//!   after an exponential delay, up to a retry limit, after which the job
//!   is parked as failed for an operator to look at.
//! - **Resumable.** [`MigrationScheduler::checkpoint`] encodes every queued,
//!   leased, waiting and failed job as canonical CBOR, and
//!   [`MigrationScheduler::resume`] restores it. Jobs that were leased when
//!   the checkpoint was taken come back queued, because their workers are
//!   gone with the process.
//!
//! Pure and I/O-free: the caller runs each job through
//! `BlobMigrationStore` and reports the outcome. Times are caller-supplied
//! monotonic milliseconds.

use std::collections::{BTreeMap, VecDeque};

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};

/// Checkpoint encoding version.
pub const SCHEDULER_CHECKPOINT_VERSION: u64 = 1;

/// One migration to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationJob {
    /// The migration plan's id.
    pub plan_id: [u8; 32],
    /// The tenant whose queue it waits in.
    pub tenant: String,
    /// The source blob's size, charged against the byte budget.
    pub bytes: u64,
    /// Failed attempts so far.
    pub attempts: u32,
}

/// How much the scheduler may hand out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerLimits {
    /// Most source bytes one tick hands out.
    pub bytes_per_tick: u64,
    /// Most jobs one tick hands out.
    pub jobs_per_tick: u32,
    /// Most jobs leased at once.
    pub max_in_flight: u32,
    /// How long a lease lasts without a heartbeat, in milliseconds.
    pub lease_ms: u64,
    /// Delay before the first retry, doubled for each later one.
    pub retry_base_ms: u64,
    /// Failed attempts after which a job is parked.
    pub max_attempts: u32,
}

/// Why a scheduler step was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedulerError {
    /// The job is already queued, leased, waiting or parked.
    Duplicate,
    /// No lease is held for that plan.
    NotLeased,
    /// A limit is zero.
    InvalidLimits,
    /// The checkpoint is not one canonical v1 checkpoint.
    Malformed(&'static str),
}

/// What a failure did with the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailOutcome {
    /// Queued again once this instant passes.
    RetryAt(u64),
    /// Out of attempts; parked as failed.
    Parked,
}

/// What one [`MigrationScheduler::drive`] did, each job as it was handed
/// out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveReport<R, E> {
    /// Jobs that succeeded, with their results.
    pub committed: Vec<(MigrationJob, R)>,
    /// Jobs that failed and will run again at the given instant.
    pub retried: Vec<(MigrationJob, E, u64)>,
    /// Jobs that failed for the last time and are parked.
    pub parked: Vec<(MigrationJob, E)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lease {
    job: MigrationJob,
    deadline: u64,
}

/// The scheduler's queues, leases and parked jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationScheduler {
    limits: SchedulerLimits,
    queues: BTreeMap<String, VecDeque<MigrationJob>>,
    /// The tenant to start the next tick from.
    cursor: Option<String>,
    leased: BTreeMap<[u8; 32], Lease>,
    waiting: BTreeMap<(u64, [u8; 32]), MigrationJob>,
    parked: BTreeMap<[u8; 32], MigrationJob>,
}

impl MigrationScheduler {
    /// An empty scheduler.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::InvalidLimits`] when a limit other than
    /// `retry_base_ms` is zero.
    pub const fn new(limits: SchedulerLimits) -> Result<Self, SchedulerError> {
        if limits.bytes_per_tick == 0
            || limits.jobs_per_tick == 0
            || limits.max_in_flight == 0
            || limits.lease_ms == 0
            || limits.max_attempts == 0
        {
            return Err(SchedulerError::InvalidLimits);
        }
        Ok(Self {
            limits,
            queues: BTreeMap::new(),
            cursor: None,
            leased: BTreeMap::new(),
            waiting: BTreeMap::new(),
            parked: BTreeMap::new(),
        })
    }

    /// Jobs queued, leased, waiting to retry and parked.
    #[must_use]
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        (
            self.queues.values().map(VecDeque::len).sum(),
            self.leased.len(),
            self.waiting.len(),
            self.parked.len(),
        )
    }

    /// The parked jobs, by plan id.
    pub fn parked(&self) -> impl Iterator<Item = &MigrationJob> {
        self.parked.values()
    }

    fn knows(&self, plan_id: &[u8; 32]) -> bool {
        self.leased.contains_key(plan_id)
            || self.parked.contains_key(plan_id)
            || self.waiting.values().any(|job| job.plan_id == *plan_id)
            || self
                .queues
                .values()
                .any(|queue| queue.iter().any(|job| job.plan_id == *plan_id))
    }

    /// Queues `job` at the back of its tenant's queue.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::Duplicate`] when the plan is already known.
    pub fn enqueue(&mut self, job: MigrationJob) -> Result<(), SchedulerError> {
        if self.knows(&job.plan_id) {
            return Err(SchedulerError::Duplicate);
        }
        self.queues
            .entry(job.tenant.clone())
            .or_default()
            .push_back(job);
        Ok(())
    }

    /// Requeues lapsed leases and due retries, then hands out the jobs to
    /// run now, taking from tenants in turn within the limits.
    pub fn tick(&mut self, now: u64) -> Vec<MigrationJob> {
        let lapsed: Vec<[u8; 32]> = self
            .leased
            .iter()
            .filter(|(_, lease)| lease.deadline <= now)
            .map(|(plan_id, _)| *plan_id)
            .collect();
        // Back to the front in reverse, so each tenant's order is kept.
        for plan_id in lapsed.into_iter().rev() {
            if let Some(lease) = self.leased.remove(&plan_id) {
                self.queues
                    .entry(lease.job.tenant.clone())
                    .or_default()
                    .push_front(lease.job);
            }
        }
        let due: Vec<(u64, [u8; 32])> = self
            .waiting
            .range(..(now.saturating_add(1), [0; 32]))
            .map(|(key, _)| *key)
            .collect();
        for key in due {
            if let Some(job) = self.waiting.remove(&key) {
                self.queues
                    .entry(job.tenant.clone())
                    .or_default()
                    .push_back(job);
            }
        }

        let mut out = Vec::new();
        let mut bytes = 0_u64;
        let room = usize::try_from(self.limits.max_in_flight)
            .unwrap_or(usize::MAX)
            .saturating_sub(self.leased.len());
        let per_tick = usize::try_from(self.limits.jobs_per_tick).unwrap_or(usize::MAX);
        let cap = room.min(per_tick);
        while out.len() < cap {
            let tenants = self.tenants_from_cursor();
            let mut took = false;
            for tenant in tenants {
                if out.len() >= cap {
                    break;
                }
                let Some(queue) = self.queues.get_mut(&tenant) else {
                    continue;
                };
                let Some(front) = queue.front() else {
                    continue;
                };
                if !out.is_empty() && bytes.saturating_add(front.bytes) > self.limits.bytes_per_tick
                {
                    continue;
                }
                let Some(job) = queue.pop_front() else {
                    continue;
                };
                bytes = bytes.saturating_add(job.bytes);
                self.cursor = Some(tenant.clone());
                self.leased.insert(
                    job.plan_id,
                    Lease {
                        job: job.clone(),
                        deadline: now.saturating_add(self.limits.lease_ms),
                    },
                );
                out.push(job);
                took = true;
            }
            self.queues.retain(|_, queue| !queue.is_empty());
            if !took {
                break;
            }
        }
        out
    }

    /// Tenants with queued jobs, starting just after the cursor.
    fn tenants_from_cursor(&self) -> Vec<String> {
        let names: Vec<&String> = self.queues.keys().collect();
        let start = self.cursor.as_ref().map_or(0, |cursor| {
            names.iter().position(|name| *name > cursor).unwrap_or(0)
        });
        names[start..]
            .iter()
            .chain(names[..start].iter())
            .map(|name| (*name).clone())
            .collect()
    }

    /// Extends the lease on `plan_id` from `now`.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::NotLeased`] when no lease is held for it.
    pub fn heartbeat(&mut self, plan_id: &[u8; 32], now: u64) -> Result<(), SchedulerError> {
        let lease = self
            .leased
            .get_mut(plan_id)
            .ok_or(SchedulerError::NotLeased)?;
        lease.deadline = now.saturating_add(self.limits.lease_ms);
        Ok(())
    }

    /// Records that `plan_id` committed, and forgets it.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::NotLeased`] when no lease is held for it.
    pub fn complete(&mut self, plan_id: &[u8; 32]) -> Result<MigrationJob, SchedulerError> {
        self.leased
            .remove(plan_id)
            .map(|lease| lease.job)
            .ok_or(SchedulerError::NotLeased)
    }

    /// Records that `plan_id` failed at `now`, and retries or parks it.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::NotLeased`] when no lease is held for it.
    pub fn fail(&mut self, plan_id: &[u8; 32], now: u64) -> Result<FailOutcome, SchedulerError> {
        let mut job = self
            .leased
            .remove(plan_id)
            .map(|lease| lease.job)
            .ok_or(SchedulerError::NotLeased)?;
        job.attempts = job.attempts.saturating_add(1);
        if job.attempts >= self.limits.max_attempts {
            self.parked.insert(job.plan_id, job);
            return Ok(FailOutcome::Parked);
        }
        let shift = job.attempts.saturating_sub(1).min(32);
        let delay = self.limits.retry_base_ms.saturating_mul(1_u64 << shift);
        let at = now.saturating_add(delay);
        self.waiting.insert((at, job.plan_id), job);
        Ok(FailOutcome::RetryAt(at))
    }

    /// Runs one tick: hands out jobs at `now`, runs each with `run`, and
    /// records the outcome, completing a job that succeeds and failing one
    /// that does not.
    ///
    /// With a [`super::BlobMigrationStore`], `run` looks up the signed plan
    /// for `job.plan_id` and calls its idempotent `execute_migration`, so a
    /// job retried after a crash resumes from whatever state it reached.
    pub fn drive<R, E>(
        &mut self,
        now: u64,
        mut run: impl FnMut(&MigrationJob) -> Result<R, E>,
    ) -> DriveReport<R, E> {
        let mut report = DriveReport {
            committed: Vec::new(),
            retried: Vec::new(),
            parked: Vec::new(),
        };
        for job in self.tick(now) {
            match run(&job) {
                Ok(result) => {
                    if self.complete(&job.plan_id).is_ok() {
                        report.committed.push((job, result));
                    }
                }
                Err(error) => match self.fail(&job.plan_id, now) {
                    Ok(FailOutcome::RetryAt(at)) => report.retried.push((job, error, at)),
                    Ok(FailOutcome::Parked) => report.parked.push((job, error)),
                    Err(_) => {}
                },
            }
        }
        report
    }

    /// Every job the scheduler holds as canonical CBOR. Leased jobs are
    /// written as queued, since their workers end with the process.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::Malformed`] if encoding fails.
    pub fn checkpoint(&self) -> Result<Vec<u8>, SchedulerError> {
        let job = |job: &MigrationJob| {
            Value::Array(vec![
                Value::Bytes(job.plan_id.to_vec()),
                Value::Text(job.tenant.clone()),
                Value::UInt(job.bytes),
                Value::UInt(u64::from(job.attempts)),
            ])
        };
        let mut queued: Vec<Value> = Vec::new();
        for lease in self.leased.values() {
            queued.push(job(&lease.job));
        }
        for queue in self.queues.values() {
            queued.extend(queue.iter().map(job));
        }
        let waiting = self
            .waiting
            .iter()
            .map(|((at, _), held)| Value::Array(vec![Value::UInt(*at), job(held)]))
            .collect();
        let parked = self.parked.values().map(job).collect();
        encode_canonical(&Value::Array(vec![
            Value::UInt(SCHEDULER_CHECKPOINT_VERSION),
            Value::Array(queued),
            Value::Array(waiting),
            Value::Array(parked),
        ]))
        .map_err(|_error| SchedulerError::Malformed("encode"))
    }

    /// A scheduler under `limits` restored from `bytes`.
    ///
    /// # Errors
    ///
    /// [`SchedulerError::Malformed`] for any other shape or version,
    /// [`SchedulerError::Duplicate`] for a plan given twice, and
    /// [`SchedulerError::InvalidLimits`].
    pub fn resume(limits: SchedulerLimits, bytes: &[u8]) -> Result<Self, SchedulerError> {
        let mut scheduler = Self::new(limits)?;
        let value = decode_canonical(bytes).map_err(|_error| SchedulerError::Malformed("cbor"))?;
        let Value::Array(top) = value else {
            return Err(SchedulerError::Malformed("not an array"));
        };
        let [
            Value::UInt(version),
            Value::Array(queued),
            Value::Array(waiting),
            Value::Array(parked),
        ] = top.as_slice()
        else {
            return Err(SchedulerError::Malformed("shape"));
        };
        if *version != SCHEDULER_CHECKPOINT_VERSION {
            return Err(SchedulerError::Malformed("version"));
        }
        for item in queued {
            scheduler.enqueue(decode_job(item)?)?;
        }
        for item in waiting {
            let Value::Array(pair) = item else {
                return Err(SchedulerError::Malformed("waiting"));
            };
            let [Value::UInt(at), held] = pair.as_slice() else {
                return Err(SchedulerError::Malformed("waiting"));
            };
            let job = decode_job(held)?;
            if scheduler.knows(&job.plan_id) {
                return Err(SchedulerError::Duplicate);
            }
            scheduler.waiting.insert((*at, job.plan_id), job);
        }
        for item in parked {
            let job = decode_job(item)?;
            if scheduler.knows(&job.plan_id) {
                return Err(SchedulerError::Duplicate);
            }
            scheduler.parked.insert(job.plan_id, job);
        }
        Ok(scheduler)
    }
}

fn decode_job(value: &Value) -> Result<MigrationJob, SchedulerError> {
    let Value::Array(fields) = value else {
        return Err(SchedulerError::Malformed("job"));
    };
    let [
        Value::Bytes(plan_id),
        Value::Text(tenant),
        Value::UInt(bytes),
        Value::UInt(attempts),
    ] = fields.as_slice()
    else {
        return Err(SchedulerError::Malformed("job"));
    };
    Ok(MigrationJob {
        plan_id: <[u8; 32]>::try_from(plan_id.as_slice())
            .map_err(|_error| SchedulerError::Malformed("plan id"))?,
        tenant: tenant.clone(),
        bytes: *bytes,
        attempts: u32::try_from(*attempts)
            .map_err(|_error| SchedulerError::Malformed("attempts"))?,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const LIMITS: SchedulerLimits = SchedulerLimits {
        bytes_per_tick: 1_000,
        jobs_per_tick: 4,
        max_in_flight: 6,
        lease_ms: 10_000,
        retry_base_ms: 100,
        max_attempts: 3,
    };

    fn job(n: u8, tenant: &str, bytes: u64) -> MigrationJob {
        MigrationJob {
            plan_id: [n; 32],
            tenant: tenant.to_owned(),
            bytes,
            attempts: 0,
        }
    }

    #[test]
    fn tenants_take_turns_so_a_big_tenant_cannot_starve_a_small_one() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        for n in 0..50 {
            scheduler.enqueue(job(n, "big", 10)).unwrap();
        }
        scheduler.enqueue(job(200, "small", 10)).unwrap();
        let first = scheduler.tick(0);
        assert_eq!(first.len(), 4);
        assert!(first.iter().any(|job| job.tenant == "small"));
    }

    #[test]
    fn a_tick_keeps_to_its_byte_budget_but_never_stalls_on_a_large_job() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        scheduler.enqueue(job(1, "a", 5_000)).unwrap();
        scheduler.enqueue(job(2, "a", 10)).unwrap();
        let first = scheduler.tick(0);
        assert_eq!(first, vec![job(1, "a", 5_000)]);
        let second = scheduler.tick(1);
        assert_eq!(second, vec![job(2, "a", 10)]);
        let mut many = MigrationScheduler::new(LIMITS).unwrap();
        for n in 0..4 {
            many.enqueue(job(n, "a", 400)).unwrap();
        }
        assert_eq!(many.tick(0).len(), 2);
    }

    #[test]
    fn in_flight_jobs_are_capped_and_a_lapsed_lease_comes_back_first() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        for n in 0..10 {
            scheduler.enqueue(job(n, "a", 1)).unwrap();
        }
        assert_eq!(scheduler.tick(0).len(), 4);
        assert_eq!(scheduler.tick(1).len(), 2);
        assert_eq!(scheduler.tick(2), Vec::new());
        scheduler.heartbeat(&[0; 32], 5_000).unwrap();
        // Every lease but plan 0's lapses at 10 000; plan 1 is first again.
        let again = scheduler.tick(10_001);
        assert_eq!(again.len(), 4);
        assert_eq!(again[0].plan_id, [1; 32]);
        assert_eq!(scheduler.complete(&[0; 32]).unwrap().plan_id, [0; 32]);
        assert_eq!(scheduler.complete(&[0; 32]), Err(SchedulerError::NotLeased));
    }

    #[test]
    fn failures_back_off_then_park() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        scheduler.enqueue(job(9, "a", 1)).unwrap();
        scheduler.tick(0);
        assert_eq!(scheduler.fail(&[9; 32], 10), Ok(FailOutcome::RetryAt(110)));
        assert_eq!(scheduler.tick(109), Vec::new());
        assert_eq!(scheduler.tick(110).len(), 1);
        assert_eq!(scheduler.fail(&[9; 32], 200), Ok(FailOutcome::RetryAt(400)));
        scheduler.tick(400);
        assert_eq!(scheduler.fail(&[9; 32], 500), Ok(FailOutcome::Parked));
        assert_eq!(scheduler.parked().count(), 1);
        assert_eq!(
            scheduler.enqueue(job(9, "a", 1)),
            Err(SchedulerError::Duplicate)
        );
    }

    #[test]
    fn a_checkpoint_resumes_every_job_and_requeues_leased_ones() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        for n in 0..6 {
            scheduler
                .enqueue(job(n, if n % 2 == 0 { "a" } else { "b" }, 1))
                .unwrap();
        }
        let leased = scheduler.tick(0);
        scheduler.fail(&leased[0].plan_id, 0).unwrap();
        let bytes = scheduler.checkpoint().unwrap();
        let resumed = MigrationScheduler::resume(LIMITS, &bytes).unwrap();
        let (queued, in_flight, waiting, parked) = resumed.counts();
        assert_eq!((queued, in_flight, waiting, parked), (5, 0, 1, 0));
        let again = MigrationScheduler::resume(LIMITS, &resumed.checkpoint().unwrap()).unwrap();
        assert_eq!(again, resumed);
        assert_eq!(
            MigrationScheduler::resume(LIMITS, b"\x00"),
            Err(SchedulerError::Malformed("not an array"))
        );
    }

    #[test]
    fn drive_completes_successes_and_retries_then_parks_failures() {
        let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
        for n in 0..3 {
            scheduler.enqueue(job(n, "a", 1)).unwrap();
        }
        let run = |job: &MigrationJob| {
            if job.plan_id == [1; 32] {
                Err("source missing")
            } else {
                Ok(job.bytes)
            }
        };
        let first = scheduler.drive(0, run);
        assert_eq!(first.committed.len(), 2);
        assert_eq!(first.retried.len(), 1);
        assert_eq!(first.retried[0].2, 100);
        let second = scheduler.drive(100, run);
        assert_eq!(second.retried[0].2, 300);
        let third = scheduler.drive(300, run);
        assert_eq!(third.parked.len(), 1);
        assert_eq!(scheduler.counts(), (0, 0, 0, 1));
    }

    proptest! {
        #[test]
        fn no_job_is_lost_or_run_twice_at_once(
            ops in proptest::collection::vec((0_u8..4, 0_u8..20, 1_u64..500), 1..200),
        ) {
            let mut scheduler = MigrationScheduler::new(LIMITS).unwrap();
            let mut now = 0_u64;
            let mut known = std::collections::BTreeSet::new();
            let mut done = std::collections::BTreeSet::new();
            for (op, n, step) in ops {
                now += step;
                let plan = [n; 32];
                match op {
                    0 => {
                        if !known.contains(&plan) && scheduler.enqueue(job(n, if n % 3 == 0 { "x" } else { "y" }, u64::from(n) * 50)).is_ok() {
                            known.insert(plan);
                        }
                    }
                    1 => {
                        for handed in scheduler.tick(now) {
                            prop_assert!(!done.contains(&handed.plan_id));
                        }
                    }
                    2 => {
                        if scheduler.complete(&plan).is_ok() {
                            done.insert(plan);
                        }
                    }
                    _ => {
                        scheduler.fail(&plan, now).ok();
                    }
                }
                let (queued, in_flight, waiting, parked) = scheduler.counts();
                prop_assert_eq!(queued + in_flight + waiting + parked + done.len(), known.len());
                prop_assert!(in_flight <= usize::try_from(LIMITS.max_in_flight).unwrap());
            }
        }
    }
}
