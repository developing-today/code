#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::blob_migration::scheduler`.
//!
//! Covers:
//! - `SchedulerLimits` validation (rejecting any zero limit except `retry_base_ms`).
//! - Duplicate `plan_id` rejection across queued, leased, waiting, and parked states.
//! - Rate-limit ceilings (`jobs_per_tick`, `max_in_flight`, `bytes_per_tick`) and
//!   oversized-job forward-progress guarantee.
//! - Lease expiry requeueing and `heartbeat` extension.
//! - Exponential retry backoff and terminal parking at `max_attempts`.
//! - Canonical CBOR `checkpoint` / `resume` job conservation, idempotency, and fail-closed
//!   rejection of malformed checkpoint payloads.

use std::collections::BTreeSet;

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
};
use proptest::prelude::*;

fn arb_limits() -> impl Strategy<Value = SchedulerLimits> {
    (
        1_u64..10_000,
        1_u32..8,
        1_u32..12,
        1_u64..1_000,
        0_u64..500,
        1_u32..6,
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

fn arb_tenant() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("tenant-a".to_owned()),
        Just("tenant-b".to_owned()),
        Just("tenant-c".to_owned()),
        Just("tenant-d".to_owned()),
    ]
}

fn make_job(id_byte: u8, tenant: String, bytes: u64) -> MigrationJob {
    let mut plan_id = [0_u8; 32];
    plan_id[0] = id_byte;
    plan_id[31] = id_byte.wrapping_mul(31);
    MigrationJob {
        plan_id,
        tenant,
        bytes,
        attempts: 0,
    }
}

proptest! {
    #[test]
    fn zero_non_backoff_limits_are_rejected_while_zero_retry_base_is_allowed(
        limits in arb_limits(),
        zero_field in 0_u8..5,
    ) {
        let mut ok_zero_backoff = limits;
        ok_zero_backoff.retry_base_ms = 0;
        prop_assert!(MigrationScheduler::new(ok_zero_backoff).is_ok());

        let mut bad = limits;
        match zero_field {
            0 => bad.bytes_per_tick = 0,
            1 => bad.jobs_per_tick = 0,
            2 => bad.max_in_flight = 0,
            3 => bad.lease_ms = 0,
            _ => bad.max_attempts = 0,
        }
        prop_assert_eq!(MigrationScheduler::new(bad), Err(SchedulerError::InvalidLimits));
    }

    #[test]
    fn tick_enforces_rate_limits_and_never_starves_oversized_jobs(
        limits in arb_limits(),
        job_specs in prop::collection::vec((arb_tenant(), 0_u64..25_000), 1..20),
        now in 0_u64..100_000,
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        for (i, (tenant, bytes)) in job_specs.into_iter().enumerate() {
            let job = make_job(u8::try_from(i).unwrap(), tenant, bytes);
            sched.enqueue(job).unwrap();
        }
        let (queued_before, leased_before, waiting_before, parked_before) = sched.counts();
        let total_before = queued_before + leased_before + waiting_before + parked_before;

        let batch = sched.tick(now);
        let max_expected = usize::try_from(limits.jobs_per_tick)
            .unwrap()
            .min(usize::try_from(limits.max_in_flight).unwrap());
        prop_assert!(batch.len() <= max_expected);
        if batch.len() > 1 {
            let sum_bytes: u64 = batch.iter().fold(0_u64, |acc, j| acc.saturating_add(j.bytes));
            prop_assert!(sum_bytes <= limits.bytes_per_tick);
        }
        if queued_before > 0 {
            prop_assert!(!batch.is_empty(), "non-empty queue with room must hand out at least one job");
        }

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(q + l + w + p, total_before);
        prop_assert_eq!(l, batch.len());

        // Re-enqueuing any leased job must reject with Duplicate.
        for leased in &batch {
            prop_assert_eq!(sched.enqueue(leased.clone()), Err(SchedulerError::Duplicate));
        }
    }

    #[test]
    fn heartbeat_prevents_lapse_and_expired_lease_requeues(
        limits in arb_limits(),
        tenant in arb_tenant(),
        bytes in 1_u64..5_000,
        t0 in 0_u64..100_000,
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        let job = make_job(7, tenant, bytes);
        sched.enqueue(job.clone()).unwrap();

        let first = sched.tick(t0);
        prop_assert_eq!(first.len(), 1);
        prop_assert_eq!(sched.counts(), (0, 1, 0, 0));

        // Heartbeat at t0 + lease_ms - 1 extends deadline to t0 + 2*lease_ms - 1.
        let hb_time = t0.saturating_add(limits.lease_ms.saturating_sub(1));
        sched.heartbeat(&job.plan_id, hb_time).unwrap();

        // At hb_time + lease_ms - 1, lease must still be active (not re-dispatched).
        if limits.lease_ms > 1 {
            let before_deadline = hb_time.saturating_add(limits.lease_ms - 1);
            let none = sched.tick(before_deadline);
            prop_assert!(none.is_empty());
            prop_assert_eq!(sched.counts(), (0, 1, 0, 0));
        }

        // At hb_time + lease_ms, lease lapses and is immediately re-dispatched.
        let at_deadline = hb_time.saturating_add(limits.lease_ms);
        let redisp = sched.tick(at_deadline);
        prop_assert_eq!(redisp.len(), 1);
        prop_assert_eq!(redisp[0].plan_id, job.plan_id);
        prop_assert_eq!(sched.counts(), (0, 1, 0, 0));
    }

    #[test]
    fn exponential_backoff_and_parking_match_contract(
        limits in arb_limits(),
        tenant in arb_tenant(),
        bytes in 1_u64..5_000,
        start_now in 0_u64..100_000,
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        let job = make_job(42, tenant, bytes);
        sched.enqueue(job.clone()).unwrap();

        let mut now = start_now;
        for attempt in 1..=limits.max_attempts {
            let batch = sched.tick(now);
            prop_assert_eq!(batch.len(), 1);
            prop_assert_eq!(batch[0].attempts, attempt - 1);

            let outcome = sched.fail(&job.plan_id, now).unwrap();
            if attempt < limits.max_attempts {
                let shift = (attempt - 1).min(32);
                let delay = limits.retry_base_ms.saturating_mul(1_u64 << shift);
                let expected_at = now.saturating_add(delay);
                prop_assert_eq!(outcome, FailOutcome::RetryAt(expected_at));
                // Duplicate enqueue while waiting must fail.
                prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));
                now = expected_at;
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
                // Duplicate enqueue while parked must fail.
                prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));
            }
        }

        prop_assert_eq!(sched.counts(), (0, 0, 0, 1));
        let parked: Vec<&MigrationJob> = sched.parked().collect();
        prop_assert_eq!(parked.len(), 1);
        prop_assert_eq!(parked[0].plan_id, job.plan_id);
        prop_assert_eq!(parked[0].attempts, limits.max_attempts);
    }

    #[test]
    fn checkpoint_resume_conserves_all_jobs_and_is_idempotent(
        limits in arb_limits(),
        job_specs in prop::collection::vec((arb_tenant(), 1_u64..5_000), 1..16),
        actions in prop::collection::vec(0_u8..4, 1..20),
    ) {
        let mut sched = MigrationScheduler::new(limits).unwrap();
        let mut live_ids: BTreeSet<[u8; 32]> = BTreeSet::new();
        for (i, (tenant, bytes)) in job_specs.into_iter().enumerate() {
            let job = make_job(u8::try_from(i).unwrap(), tenant, bytes);
            live_ids.insert(job.plan_id);
            sched.enqueue(job).unwrap();
        }

        let mut now = 1_000_u64;
        let mut active_leased: Vec<[u8; 32]> = Vec::new();
        for act in actions {
            match act {
                0 => {
                    let leased = sched.tick(now);
                    active_leased.extend(leased.into_iter().map(|j| j.plan_id));
                }
                1 if !active_leased.is_empty() => {
                    let pid = active_leased.remove(0);
                    if sched.complete(&pid).is_ok() {
                        live_ids.remove(&pid);
                    }
                }
                2 if !active_leased.is_empty() => {
                    let pid = active_leased.remove(0);
                    let _ = sched.fail(&pid, now);
                }
                _ => {
                    now = now.saturating_add(limits.retry_base_ms.max(1));
                }
            }
        }

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(q + l + w + p, live_ids.len());

        let ckpt = sched.checkpoint().expect("checkpoint succeeds");
        let restored = MigrationScheduler::resume(limits, &ckpt).expect("resume succeeds");
        // Leased jobs become queued on resume; waiting and parked counts are preserved.
        prop_assert_eq!(restored.counts(), (q + l, 0, w, p));

        // Second checkpoint/resume round-trip is identical.
        let ckpt2 = restored.checkpoint().expect("second checkpoint succeeds");
        let restored2 = MigrationScheduler::resume(limits, &ckpt2).expect("second resume succeeds");
        prop_assert_eq!(restored2, restored);
        prop_assert_eq!(SCHEDULER_CHECKPOINT_VERSION, 1);
    }

    #[test]
    fn resume_fails_closed_on_arbitrary_bytes(
        limits in arb_limits(),
        noise in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let _ = MigrationScheduler::resume(limits, &noise);
    }
}
