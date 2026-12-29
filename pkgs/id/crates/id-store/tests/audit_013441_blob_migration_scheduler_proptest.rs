#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::blob_migration::scheduler`] (audit run `013441`, Refs #4405, #20785).

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
};
use proptest::prelude::*;

fn valid_limits_strategy() -> impl Strategy<Value = SchedulerLimits> {
    (
        10u64..1000u64,
        1u32..8u32,
        1u32..10u32,
        10u64..500u64,
        0u64..100u64,
        1u32..5u32,
    )
        .prop_map(
            |(
                bytes_per_tick,
                jobs_per_tick,
                max_in_flight,
                lease_ms,
                retry_base_ms,
                max_attempts,
            )| {
                SchedulerLimits {
                    bytes_per_tick,
                    jobs_per_tick,
                    max_in_flight,
                    lease_ms,
                    retry_base_ms,
                    max_attempts,
                }
            },
        )
}

fn plan_id_of(n: u32) -> [u8; 32] {
    let mut id = [0u8; 32];
    id[..4].copy_from_slice(&n.to_be_bytes());
    id
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_limits_validation_and_duplicate_rejection(
        limits in valid_limits_strategy(),
        zero_which in 0u8..5u8,
    ) {
        let mut bad = limits;
        match zero_which {
            0 => bad.bytes_per_tick = 0,
            1 => bad.jobs_per_tick = 0,
            2 => bad.max_in_flight = 0,
            3 => bad.lease_ms = 0,
            _ => bad.max_attempts = 0,
        }
        prop_assert_eq!(MigrationScheduler::new(bad), Err(SchedulerError::InvalidLimits));

        let mut sched = MigrationScheduler::new(limits).unwrap();
        let job = MigrationJob {
            plan_id: plan_id_of(1),
            tenant: "t1".to_owned(),
            bytes: 100,
            attempts: 0,
        };
        prop_assert_eq!(sched.enqueue(job.clone()), Ok(()));
        prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
    }

    #[test]
    fn prop_tick_respects_caps_conservation_and_oversized_progress(
        limits in valid_limits_strategy(),
        job_specs in prop::collection::vec((0u8..4u8, 1u64..2000u64), 1..15),
        now in 0u64..10_000u64,
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        let total = job_specs.len();
        for (idx, (tenant_idx, bytes)) in job_specs.into_iter().enumerate() {
            sched
                .enqueue(MigrationJob {
                    plan_id: plan_id_of(idx as u32 + 1),
                    tenant: format!("tenant-{tenant_idx}"),
                    bytes,
                    attempts: 0,
                })
                .unwrap();
        }

        let handed = sched.tick(now);
        let max_allowed = (limits.jobs_per_tick as usize).min(limits.max_in_flight as usize);
        prop_assert!(handed.len() <= max_allowed);
        // At least one job is always handed out (even if oversized).
        prop_assert!(!handed.is_empty());
        if handed.len() > 1 {
            let sum_bytes: u64 = handed.iter().map(|j| j.bytes).fold(0u64, u64::saturating_add);
            prop_assert!(sum_bytes <= limits.bytes_per_tick);
        }

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(l, handed.len());
        prop_assert_eq!(q + l + w + p, total);
    }

    #[test]
    fn prop_lease_heartbeat_lapse_backoff_and_parking(
        limits in valid_limits_strategy(),
        start_now in 0u64..10_000u64,
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        let pid = plan_id_of(42);
        sched
            .enqueue(MigrationJob {
                plan_id: pid,
                tenant: "alpha".to_owned(),
                bytes: 50,
                attempts: 0,
            })
            .unwrap();

        // Unleased operations fail with NotLeased.
        prop_assert_eq!(sched.heartbeat(&pid, start_now), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.complete(&pid), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.fail(&pid, start_now), Err(SchedulerError::NotLeased));

        // Lease the job, heartbeat before deadline, verify it does not lapse at start_now + lease_ms.
        let leased = sched.tick(start_now);
        prop_assert_eq!(leased.len(), 1);
        let hb_time = start_now.saturating_add(1);
        prop_assert_eq!(sched.heartbeat(&pid, hb_time), Ok(()));
        let mid_tick = sched.tick(start_now.saturating_add(limits.lease_ms));
        prop_assert!(mid_tick.is_empty());

        // Let the lease lapse at hb_time + lease_ms: job is re-handed out.
        let mut cur_now = hb_time.saturating_add(limits.lease_ms);
        let relapsed = sched.tick(cur_now);
        prop_assert_eq!(relapsed.len(), 1);
        prop_assert_eq!(relapsed[0].plan_id, pid);

        // Fail up to max_attempts times, verifying RetryAt then Parked.
        let mut prev_delay = 0u64;
        for attempt in 1..=limits.max_attempts {
            let outcome = sched.fail(&pid, cur_now).unwrap();
            if attempt < limits.max_attempts {
                match outcome {
                    FailOutcome::RetryAt(at) => {
                        let delay = at.saturating_sub(cur_now);
                        prop_assert!(delay >= prev_delay);
                        prev_delay = delay;
                        cur_now = at;
                        let retried = sched.tick(cur_now);
                        prop_assert_eq!(retried.len(), 1);
                        prop_assert_eq!(retried[0].attempts, attempt);
                    }
                    FailOutcome::Parked => prop_assert!(false, "parked before max_attempts"),
                }
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
            }
        }
        prop_assert_eq!(sched.counts(), (0, 0, 0, 1));
        prop_assert_eq!(sched.parked().count(), 1);
    }

    #[test]
    fn prop_checkpoint_resume_roundtrips_and_rejects_bad_version(
        limits in valid_limits_strategy(),
        bad_version in 0u64..100u64,
    ) {
        prop_assume!(bad_version != SCHEDULER_CHECKPOINT_VERSION);
        let mut sched = MigrationScheduler::new(limits).unwrap();
        for i in 1u32..=4u32 {
            sched
                .enqueue(MigrationJob {
                    plan_id: plan_id_of(i),
                    tenant: format!("t{}", i % 2),
                    bytes: 10,
                    attempts: 0,
                })
                .unwrap();
        }
        let handed = sched.tick(100);
        // Fail the first leased job (if max_attempts == 1 it parks, else it waits).
        if let Some(first) = handed.first() {
            let _ = sched.fail(&first.plan_id, 100).unwrap();
        }

        let (q0, l0, w0, p0) = sched.counts();
        let bytes = sched.checkpoint().unwrap();
        let restored = MigrationScheduler::resume(limits, &bytes).unwrap();
        let (q1, l1, w1, p1) = restored.counts();

        // Leased jobs return as queued on resume.
        prop_assert_eq!(l1, 0);
        prop_assert_eq!(q1, q0 + l0);
        prop_assert_eq!(w1, w0);
        prop_assert_eq!(p1, p0);

        // Mutating checkpoint version is rejected.
        let Value::Array(mut top) = decode_canonical(&bytes).unwrap() else {
            panic!("checkpoint must be a CBOR array");
        };
        top[0] = Value::UInt(bad_version);
        let bad_bytes = encode_canonical(&Value::Array(top)).unwrap();
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &bad_bytes),
            Err(SchedulerError::Malformed("version"))
        );
    }
}
