//! Property-based audit tests for `id_store::blob_migration::scheduler`
//! (`MigrationScheduler`, `SchedulerLimits`, `MigrationJob`, `SchedulerError`,
//! `FailOutcome`, checkpoint/resume round-trip, and fair scheduling limits).

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SchedulerError, SchedulerLimits,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn valid_limits(
    bytes_per_tick: u64,
    jobs_per_tick: u32,
    max_in_flight: u32,
    lease_ms: u64,
    retry_base_ms: u64,
    max_attempts: u32,
) -> SchedulerLimits {
    SchedulerLimits {
        bytes_per_tick,
        jobs_per_tick,
        max_in_flight,
        lease_ms,
        retry_base_ms,
        max_attempts,
    }
}

fn make_job(id_byte: u8, salt: u8, tenant_idx: u8, bytes: u64) -> MigrationJob {
    let mut plan_id = [salt; 32];
    plan_id[0] = id_byte;
    MigrationJob {
        plan_id,
        tenant: format!("tenant-{}", tenant_idx % 4),
        bytes,
        attempts: 0,
    }
}

proptest! {
    #![proptest_config(proptest_cfg(32))]

    #[test]
    fn prop_new_rejects_any_zero_required_limit(
        zero_field in 0_u8..5,
        retry_base_ms in 0_u64..10_000,
    ) {
        let mut limits = valid_limits(1024, 4, 4, 1_000, retry_base_ms, 3);
        prop_assert!(MigrationScheduler::new(limits).is_ok());

        match zero_field {
            0 => limits.bytes_per_tick = 0,
            1 => limits.jobs_per_tick = 0,
            2 => limits.max_in_flight = 0,
            3 => limits.lease_ms = 0,
            _ => limits.max_attempts = 0,
        }
        prop_assert_eq!(MigrationScheduler::new(limits), Err(SchedulerError::InvalidLimits));
    }

    #[test]
    fn prop_enqueue_duplicate_rejected_and_counts_conserved(
        count in 1_usize..=12,
        salt in any::<u8>(),
        bytes_each in 1_u64..=512,
    ) {
        let limits = valid_limits(4096, 4, 6, 500, 100, 2);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new: {err:?}")))?;

        for idx in 0..count {
            let id_byte = u8::try_from(idx).unwrap_or(0);
            let job = make_job(id_byte, salt, id_byte, bytes_each);
            prop_assert_eq!(sched.enqueue(job.clone()), Ok(()));
            prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
        }
        prop_assert_eq!(sched.counts(), (count, 0, 0, 0));

        let leased = sched.tick(1_000);
        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(l, leased.len());
        prop_assert_eq!(q + l + w + p, count);

        for job in &leased {
            prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));
        }
    }

    #[test]
    fn prop_tick_respects_limits_heartbeat_and_lease_expiry(
        jobs_per_tick in 1_u32..=4,
        max_in_flight in 1_u32..=6,
        lease_ms in 100_u64..=2_000,
        total_jobs in 1_usize..=10,
        salt in any::<u8>(),
    ) {
        let limits = valid_limits(1_000_000, jobs_per_tick, max_in_flight, lease_ms, 50, 3);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new: {err:?}")))?;

        for idx in 0..total_jobs {
            let id_byte = u8::try_from(idx).unwrap_or(0);
            sched
                .enqueue(make_job(id_byte, salt, id_byte, 64))
                .map_err(|err| TestCaseError::fail(format!("enqueue: {err:?}")))?;
        }

        let t0 = 10_000_u64;
        let first_batch = sched.tick(t0);
        let expected_cap = usize::try_from(jobs_per_tick.min(max_in_flight)).unwrap_or(1);
        prop_assert!(first_batch.len() <= expected_cap);
        prop_assert!(first_batch.len() <= total_jobs);

        if let Some(first_job) = first_batch.first() {
            // Heartbeat extends deadline past t0 + lease_ms.
            let mid = t0.saturating_add(lease_ms / 2);
            prop_assert_eq!(sched.heartbeat(&first_job.plan_id, mid), Ok(()));
            let completed = sched.complete(&first_job.plan_id);
            prop_assert!(completed.is_ok());
            prop_assert_eq!(sched.complete(&first_job.plan_id), Err(SchedulerError::NotLeased));
            prop_assert_eq!(sched.heartbeat(&first_job.plan_id, mid), Err(SchedulerError::NotLeased));
        }

        // Advance well past lease expiry; all remaining active leases lapse and become eligible again.
        let t_expired = t0.saturating_add(lease_ms.saturating_mul(3));
        let next_batch = sched.tick(t_expired);
        prop_assert!(next_batch.len() <= expected_cap);
    }

    #[test]
    fn prop_fail_retries_then_parks_at_max_attempts(
        max_attempts in 1_u32..=5,
        retry_base_ms in 10_u64..=500,
        salt in any::<u8>(),
    ) {
        let limits = valid_limits(4096, 2, 2, 1_000, retry_base_ms, max_attempts);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new: {err:?}")))?;
        let job = make_job(1, salt, 0, 128);
        let plan_id = job.plan_id;
        sched
            .enqueue(job)
            .map_err(|err| TestCaseError::fail(format!("enqueue: {err:?}")))?;

        let mut now = 1_000_u64;
        for attempt in 1..=max_attempts {
            let leased = sched.tick(now);
            prop_assert_eq!(leased.len(), 1);
            prop_assert_eq!(leased[0].plan_id, plan_id);

            let outcome = sched
                .fail(&plan_id, now)
                .map_err(|err| TestCaseError::fail(format!("fail: {err:?}")))?;
            if attempt < max_attempts {
                match outcome {
                    FailOutcome::RetryAt(retry_at) => {
                        prop_assert!(retry_at >= now);
                        now = retry_at;
                    }
                    FailOutcome::Parked => {
                        return Err(TestCaseError::fail("parked before max_attempts".to_owned()));
                    }
                }
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
                prop_assert_eq!(sched.counts().3, 1);
                let parked_ids: Vec<[u8; 32]> = sched.parked().map(|j| j.plan_id).collect();
                prop_assert_eq!(parked_ids, vec![plan_id]);
            }
        }
    }

    #[test]
    fn prop_checkpoint_resume_roundtrip_and_malformed_bytes_fail_closed(
        count in 1_usize..=8,
        salt in any::<u8>(),
        garbage in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let limits = valid_limits(4096, 2, 4, 1_000, 100, 2);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new: {err:?}")))?;
        for idx in 0..count {
            let id_byte = u8::try_from(idx).unwrap_or(0);
            sched
                .enqueue(make_job(id_byte, salt, id_byte, 256))
                .map_err(|err| TestCaseError::fail(format!("enqueue: {err:?}")))?;
        }
        let _ = sched.tick(5_000);
        let bytes = sched
            .checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint: {err:?}")))?;
        let restored = MigrationScheduler::resume(limits, &bytes)
            .map_err(|err| TestCaseError::fail(format!("resume: {err:?}")))?;
        // Checkpointing writes leased jobs as queued (scheduler.rs
        // checkpoint doc), so the restored scheduler is not equal to the
        // pre-checkpoint one when tick leased a job: it holds every job
        // with nothing in flight, and its own checkpoint round-trips
        // exactly (production test
        // a_checkpoint_resumes_every_job_and_requeues_leased_ones).
        let (rq, rl, rw, rp) = restored.counts();
        prop_assert_eq!(rl, 0);
        prop_assert_eq!(rq + rw + rp, count);
        let restored_again = MigrationScheduler::resume(limits, &restored.checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint 2: {err:?}")))?)
            .map_err(|err| TestCaseError::fail(format!("resume 2: {err:?}")))?;
        prop_assert_eq!(restored_again, restored);

        if garbage != bytes {
            let bad = MigrationScheduler::resume(limits, &garbage);
            prop_assert!(matches!(bad, Err(SchedulerError::Malformed(_))));
        }
    }
}
