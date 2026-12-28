#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::blob_migration::scheduler`
//! (`pkgs/id/crates/id-store/src/blob_migration/scheduler.rs`).
//!
//! Validates `SchedulerLimits` fail-closed zero checks, duplicate & non-leased
//! rejections, per-tick job/in-flight caps, exponential retry vs. parking after
//! `max_attempts`, and lossless canonical CBOR `checkpoint`/`resume` round-trips.

use std::collections::BTreeSet;

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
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
        bytes_per_tick,
        jobs_per_tick,
        max_in_flight,
        lease_ms,
        retry_base_ms,
        max_attempts,
    }
}

#[test]
fn scheduler_rejects_any_zero_required_limit_but_allows_zero_retry_base() {
    assert_eq!(SCHEDULER_CHECKPOINT_VERSION, 1);

    let ok_zero_retry = MigrationScheduler::new(valid_limits(1024, 2, 4, 1000, 0, 3));
    assert!(ok_zero_retry.is_ok());

    let bad_configs = [
        valid_limits(0, 2, 4, 1000, 100, 3),
        valid_limits(1024, 0, 4, 1000, 100, 3),
        valid_limits(1024, 2, 0, 1000, 100, 3),
        valid_limits(1024, 2, 4, 0, 100, 3),
        valid_limits(1024, 2, 4, 1000, 100, 0),
    ];
    for cfg in bad_configs {
        assert_eq!(
            MigrationScheduler::new(cfg),
            Err(SchedulerError::InvalidLimits)
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enqueue_tick_retry_park_and_checkpoint_roundtrip_preserve_invariants(
        plan_ids in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        tenants in prop::collection::vec("[a-z]{1,6}", 1..=3),
        sizes in prop::collection::vec(1_u64..512, 1..=8),
        jobs_per_tick in 1_u32..=4,
        max_in_flight in 1_u32..=4,
        max_attempts in 1_u32..=3,
        now in 100_u64..10_000,
    ) {
        let limits = valid_limits(
            4_096,
            jobs_per_tick,
            max_in_flight,
            500,
            50,
            max_attempts,
        );
        let mut sched = MigrationScheduler::new(limits).unwrap();

        let mut seen = BTreeSet::new();
        for (i, pid) in plan_ids.iter().copied().enumerate() {
            let job = MigrationJob {
                plan_id: pid,
                tenant: tenants[i % tenants.len()].clone(),
                bytes: sizes[i % sizes.len()],
                attempts: 0,
            };
            if seen.insert(pid) {
                prop_assert_eq!(sched.enqueue(job.clone()), Ok(()));
                // Re-enqueuing the same plan_id must fail closed with Duplicate.
                prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
            } else {
                prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
            }
        }

        let total_unique = seen.len();
        prop_assert_eq!(sched.counts(), (total_unique, 0, 0, 0));

        // Tick must respect both jobs_per_tick and max_in_flight caps.
        let dispatched = sched.tick(now);
        let cap = (jobs_per_tick.min(max_in_flight)) as usize;
        prop_assert!(dispatched.len() <= cap);
        prop_assert!(dispatched.len() <= total_unique);

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(q + l + w + p, total_unique);
        prop_assert_eq!(l, dispatched.len());

        // Checkpoint & resume preserves every job; leased jobs are requeued
        // (leases are ephemeral and are not checkpointed — current production
        // contract, see scheduler.rs `a_checkpoint_resumes_every_job_and_requeues_leased_ones`).
        let bytes = sched.checkpoint().unwrap();
        let resumed = MigrationScheduler::resume(limits, &bytes).unwrap();
        let (rq, rl, rw, rp) = resumed.counts();
        prop_assert_eq!(rl, 0);
        prop_assert_eq!(rq, q + l);
        prop_assert_eq!(rw, w);
        prop_assert_eq!(rp, p);
        prop_assert_eq!(rq + rl + rw + rp, total_unique);
        let resumed_again =
            MigrationScheduler::resume(limits, &resumed.checkpoint().unwrap()).unwrap();
        prop_assert_eq!(resumed_again, resumed);

        // Failing a leased job max_attempts times transitions RetryAt -> Parked.
        if let Some(first) = dispatched.first() {
            let pid = first.plan_id;
            let mut t = now;
            for attempt in 1..=max_attempts {
                let outcome = sched.fail(&pid, t).unwrap();
                if attempt < max_attempts {
                    match outcome {
                        FailOutcome::RetryAt(next_t) => {
                            prop_assert!(next_t >= t);
                            t = next_t;
                            // Advance tick to re-lease the waiting job (keep draining until leased).
                            let mut re_leased = false;
                            for _ in 0..=total_unique {
                                let batch = sched.tick(t);
                                for j in &batch {
                                    if j.plan_id == pid {
                                        re_leased = true;
                                    } else {
                                        let _ = sched.complete(&j.plan_id);
                                    }
                                }
                                if re_leased {
                                    break;
                                }
                            }
                            prop_assert!(re_leased);
                        }
                        FailOutcome::Parked => {
                            prop_assert!(false, "parked before max_attempts");
                        }
                    }
                } else {
                    prop_assert_eq!(outcome, FailOutcome::Parked);
                    prop_assert!(sched.parked().any(|j| j.plan_id == pid));
                    // Parked job cannot be completed or re-enqueued.
                    prop_assert_eq!(sched.complete(&pid), Err(SchedulerError::NotLeased));
                }
            }
        }
    }

    #[test]
    fn heartbeat_and_complete_reject_unknown_plan_ids(
        unknown_id in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let limits = valid_limits(1024, 2, 2, 1000, 100, 2);
        let mut sched = MigrationScheduler::new(limits).unwrap();
        prop_assert_eq!(sched.heartbeat(&unknown_id, now), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.complete(&unknown_id), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.fail(&unknown_id, now), Err(SchedulerError::NotLeased));
    }
}
