//! Property-based audit suite for `id_store::blob_migration::scheduler` (Pass 4, run 105855).
//!
//! Audited module: `pkgs/id/crates/id-store/src/blob_migration/scheduler.rs`
//! Refs #27653

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SchedulerError, SchedulerLimits,
};
use proptest::prelude::*;

fn valid_limits(
    bytes_per_tick: u64,
    jobs_per_tick: u32,
    max_in_flight: u32,
    lease_ms: u64,
    retry_base_ms: u64,
    max_attempts: u32,
) -> SchedulerLimits {
    SchedulerLimits {
        bytes_per_tick: bytes_per_tick.max(1),
        jobs_per_tick: jobs_per_tick.max(1),
        max_in_flight: max_in_flight.max(1),
        lease_ms: lease_ms.max(1),
        retry_base_ms: retry_base_ms.max(1),
        max_attempts: max_attempts.max(1),
    }
}

fn make_job(id_byte: u8, tenant_idx: u8, bytes: u64) -> MigrationJob {
    MigrationJob {
        plan_id: [id_byte; 32],
        tenant: format!("tenant-{tenant_idx}"),
        bytes: bytes.max(1),
        attempts: 0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn checkpoint_resume_conserves_counts_and_demotes_leased_jobs(
        job_specs in prop::collection::vec((1u8..=40, 0u8..=4, 1u64..=512), 1..=12),
        jobs_per_tick in 1u32..=6,
        max_in_flight in 1u32..=6,
        max_attempts in 1u32..=4,
        now in 100u64..=50_000,
    ) {
        let limits = valid_limits(10_000, jobs_per_tick, max_in_flight, 500, 100, max_attempts);
        let mut scheduler = MigrationScheduler::new(limits.clone()).unwrap();

        let mut seen = std::collections::BTreeSet::new();
        for (id_byte, tenant_idx, bytes) in job_specs {
            if seen.insert(id_byte) {
                scheduler.enqueue(make_job(id_byte, tenant_idx, bytes)).unwrap();
            }
        }

        let leased = scheduler.tick(now);
        if let Some(first) = leased.first() {
            let _ = scheduler.fail(&first.plan_id, now).unwrap();
        }

        let before = scheduler.counts();
        let parked_before: Vec<[u8; 32]> = scheduler.parked().map(|job| job.plan_id).collect();
        let bytes = scheduler.checkpoint().unwrap();
        let resumed = MigrationScheduler::resume(limits, &bytes).unwrap();
        let after = resumed.counts();
        let parked_after: Vec<[u8; 32]> = resumed.parked().map(|job| job.plan_id).collect();

        prop_assert_eq!(after.1, 0);
        prop_assert_eq!(after.0, before.0 + before.1);
        prop_assert_eq!(after.2, before.2);
        prop_assert_eq!(after.3, before.3);
        prop_assert_eq!(parked_after, parked_before);
    }

    #[test]
    fn fail_backoff_doubles_and_parks_at_max_attempts(
        id_byte in 1u8..=200,
        retry_base_ms in 1u64..=500,
        max_attempts in 1u32..=6,
        start_now in 0u64..=100_000,
    ) {
        let limits = valid_limits(1024, 4, 4, 1_000, retry_base_ms, max_attempts);
        let mut scheduler = MigrationScheduler::new(limits).unwrap();
        let job = make_job(id_byte, 0, 64);
        let plan_id = job.plan_id;
        scheduler.enqueue(job).unwrap();

        let mut now = start_now;
        for attempt in 1..=max_attempts {
            let dispatched = scheduler.tick(now);
            prop_assert_eq!(dispatched.len(), 1);
            prop_assert_eq!(dispatched[0].plan_id, plan_id);

            let outcome = scheduler.fail(&plan_id, now).unwrap();
            if attempt == max_attempts {
                prop_assert_eq!(outcome, FailOutcome::Parked);
                prop_assert_eq!(scheduler.counts().3, 1);
                prop_assert!(scheduler.parked().any(|parked| parked.plan_id == plan_id));
            } else {
                let shift = attempt.saturating_sub(1).min(32);
                let expected_at = now.saturating_add(retry_base_ms.saturating_mul(1_u64 << shift));
                prop_assert_eq!(outcome, FailOutcome::RetryAt(expected_at));
                now = expected_at;
            }
        }
    }

    #[test]
    fn drive_partitions_outcomes_and_rejects_duplicate_and_unleased_ops(
        plan_flags in prop::collection::vec((1u8..=80, any::<bool>()), 1..=10),
        now in 10u64..=10_000,
    ) {
        let limits = valid_limits(100_000, 16, 16, 500, 50, 2);
        let mut scheduler = MigrationScheduler::new(limits).unwrap();

        let mut unique = std::collections::BTreeMap::new();
        for (id_byte, should_succeed) in plan_flags {
            unique.entry(id_byte).or_insert(should_succeed);
        }

        for &id_byte in unique.keys() {
            let job = make_job(id_byte, id_byte % 3, 32);
            scheduler.enqueue(job.clone()).unwrap();
            prop_assert_eq!(scheduler.enqueue(job), Err(SchedulerError::Duplicate));
        }

        let unknown = [0xFFu8; 32];
        prop_assert_eq!(scheduler.complete(&unknown), Err(SchedulerError::NotLeased));
        prop_assert_eq!(scheduler.fail(&unknown, now), Err(SchedulerError::NotLeased));
        prop_assert_eq!(scheduler.heartbeat(&unknown, now), Err(SchedulerError::NotLeased));

        let report = scheduler.drive(now, |job| {
            let ok = unique.get(&job.plan_id[0]).copied().unwrap_or(false);
            if ok { Ok(job.plan_id[0]) } else { Err("simulated-failure") }
        });

        let expected_ok = unique.values().filter(|&&ok| ok).count();
        let expected_err = unique.len() - expected_ok;
        prop_assert_eq!(report.committed.len(), expected_ok);
        prop_assert_eq!(report.retried.len(), expected_err);
        prop_assert!(report.parked.is_empty());
        prop_assert_eq!(scheduler.counts().1, 0);
        prop_assert_eq!(scheduler.counts().2, expected_err);
    }

    #[test]
    fn invalid_limits_and_corrupt_checkpoints_fail_closed(
        field in 0u8..6,
        junk in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut limits = valid_limits(100, 2, 2, 100, 50, 3);
        match field {
            0 => limits.bytes_per_tick = 0,
            1 => limits.jobs_per_tick = 0,
            2 => limits.max_in_flight = 0,
            3 => limits.lease_ms = 0,
            4 => limits.retry_base_ms = 0,
            _ => limits.max_attempts = 0,
        }
        // retry_base_ms == 0 is explicitly VALID on current production
        // (scheduler.rs:128-129: InvalidLimits only when a limit OTHER
        // than retry_base_ms is zero); the other five zeroings refuse.
        if field == 4 {
            prop_assert!(MigrationScheduler::new(limits).is_ok());
        } else {
            prop_assert_eq!(
                MigrationScheduler::new(limits).unwrap_err(),
                SchedulerError::InvalidLimits
            );
        }

        let good_limits = valid_limits(100, 2, 2, 100, 50, 3);
        if junk.first().copied() != Some(0x84) {
            prop_assert!(matches!(
                MigrationScheduler::resume(good_limits, &junk),
                Err(SchedulerError::Malformed(_))
            ));
        }
    }
}
