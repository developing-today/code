//! Additive property-based audit tests for `id_store::blob_migration`.
//!
//! Validates `MigrationState` wire-tag bijections and ordering, as well as
//! `MigrationScheduler` limits validation, duplicate rejection across all four
//! states, exponential retry backoff and parking, heartbeat lease extension,
//! `drive()` job conservation, canonical CBOR `checkpoint()`/`resume()`
//! round-trips, and malformed/duplicate checkpoint rejection.

use std::collections::BTreeSet;

use id_core::canonical_cbor::{Value, encode_canonical};
use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
};
use id_store::blob_migration::{MAX_ABORT_REASON_BYTES, MigrationState, UnpinSourceOutcome};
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

fn arb_tenant() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("alpha")),
        Just(String::from("beta")),
        Just(String::from("gamma")),
        Just(String::from("delta")),
    ]
}

fn make_job(id_byte: u8, tenant: String, bytes: u64) -> MigrationJob {
    let mut plan_id = [0_u8; 32];
    if let Some(first) = plan_id.first_mut() {
        *first = id_byte;
    }
    MigrationJob {
        plan_id,
        tenant,
        bytes,
        attempts: 0,
    }
}

#[test]
fn migration_state_and_constants_smoke() -> Result<(), String> {
    if MAX_ABORT_REASON_BYTES != 256 {
        return Err(format!(
            "unexpected MAX_ABORT_REASON_BYTES: {MAX_ABORT_REASON_BYTES}"
        ));
    }
    if SCHEDULER_CHECKPOINT_VERSION != 1 {
        return Err(format!(
            "unexpected SCHEDULER_CHECKPOINT_VERSION: {SCHEDULER_CHECKPOINT_VERSION}"
        ));
    }
    if UnpinSourceOutcome::Unpinned == UnpinSourceOutcome::AlreadyUnpinned {
        return Err(String::from("UnpinSourceOutcome variants must be distinct"));
    }

    let ordered = [
        MigrationState::Planned,
        MigrationState::Staged,
        MigrationState::Committed,
        MigrationState::SourceUnpinned,
        MigrationState::Aborted,
    ];
    for pair in ordered.windows(2) {
        let Some(left) = pair.first() else {
            return Err(String::from("window missing left"));
        };
        let Some(right) = pair.get(1) else {
            return Err(String::from("window missing right"));
        };
        if left >= right {
            return Err(format!("expected {left:?} < {right:?}"));
        }
    }
    for state in ordered {
        let tag = state.as_str();
        if MigrationState::from_str_tag(tag) != Some(state) {
            return Err(format!("tag round-trip failed for {state:?} ({tag})"));
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_migration_state_rejects_unknown_wire_tags(
        tag in "[a-zA-Z0-9_-]{0,32}".prop_filter("exclude valid tags", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
    ) {
        prop_assert_eq!(MigrationState::from_str_tag(&tag), None);
    }

    #[test]
    fn prop_scheduler_new_rejects_any_zero_required_limit(
        bytes_per_tick in 1_u64..=10_000_u64,
        jobs_per_tick in 1_u32..=16_u32,
        max_in_flight in 1_u32..=16_u32,
        lease_ms in 1_u64..=60_000_u64,
        retry_base_ms in 0_u64..=10_000_u64,
        max_attempts in 1_u32..=8_u32,
        zero_field in 0_u8..5_u8,
    ) {
        let mut limits = valid_limits(
            bytes_per_tick,
            jobs_per_tick,
            max_in_flight,
            lease_ms,
            retry_base_ms,
            max_attempts,
        );
        // Valid limits (including retry_base_ms == 0) must succeed.
        let ok_sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("valid limits rejected: {err:?}")))?;
        prop_assert_eq!(ok_sched.counts(), (0, 0, 0, 0));

        match zero_field {
            0 => limits.bytes_per_tick = 0,
            1 => limits.jobs_per_tick = 0,
            2 => limits.max_in_flight = 0,
            3 => limits.lease_ms = 0,
            _ => limits.max_attempts = 0,
        }
        prop_assert_eq!(
            MigrationScheduler::new(limits),
            Err(SchedulerError::InvalidLimits)
        );
    }

    #[test]
    fn prop_scheduler_duplicate_rejection_across_all_states(
        plan_id in any::<[u8; 32]>(),
        tenant in arb_tenant(),
        bytes in 0_u64..=5_000_u64,
    ) {
        let limits = valid_limits(1_000, 4, 4, 1_000, 50, 2);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;

        let job = MigrationJob {
            plan_id,
            tenant,
            bytes,
            attempts: 0,
        };

        // 1. Queued
        sched
            .enqueue(job.clone())
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;
        prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));

        // 2. Leased
        let leased = sched.tick(100);
        prop_assert_eq!(leased.len(), 1);
        prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));

        // 3. Waiting (attempt 1 of 2)
        let outcome1 = sched
            .fail(&plan_id, 100)
            .map_err(|err| TestCaseError::fail(format!("fail 1 failed: {err:?}")))?;
        prop_assert_eq!(outcome1, FailOutcome::RetryAt(150));
        prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));

        // Re-lease at retry time and exhaust attempts -> 4. Parked
        let re_leased = sched.tick(150);
        prop_assert_eq!(re_leased.len(), 1);
        let outcome2 = sched
            .fail(&plan_id, 150)
            .map_err(|err| TestCaseError::fail(format!("fail 2 failed: {err:?}")))?;
        prop_assert_eq!(outcome2, FailOutcome::Parked);
        prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
    }

    #[test]
    fn prop_scheduler_complete_forgets_plan_id_and_rejects_unknown(
        plan_id in any::<[u8; 32]>(),
        other_id in any::<[u8; 32]>(),
        tenant in arb_tenant(),
        bytes in 1_u64..=2_000_u64,
    ) {
        prop_assume!(plan_id != other_id);
        let limits = valid_limits(1_000, 4, 4, 1_000, 50, 3);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;

        prop_assert_eq!(sched.heartbeat(&other_id, 10), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.complete(&other_id), Err(SchedulerError::NotLeased));
        prop_assert_eq!(sched.fail(&other_id, 10), Err(SchedulerError::NotLeased));

        let job = MigrationJob {
            plan_id,
            tenant,
            bytes,
            attempts: 0,
        };
        sched
            .enqueue(job.clone())
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;
        let leased = sched.tick(0);
        prop_assert_eq!(leased.len(), 1);

        let completed = sched
            .complete(&plan_id)
            .map_err(|err| TestCaseError::fail(format!("complete failed: {err:?}")))?;
        prop_assert_eq!(completed.plan_id, plan_id);
        prop_assert_eq!(sched.counts(), (0, 0, 0, 0));

        // After completion, the plan_id is forgotten and can be re-enqueued.
        sched
            .enqueue(job)
            .map_err(|err| TestCaseError::fail(format!("re-enqueue failed: {err:?}")))?;
        prop_assert_eq!(sched.counts(), (1, 0, 0, 0));
    }

    #[test]
    fn prop_scheduler_exponential_backoff_and_parking(
        retry_base_ms in 0_u64..=5_000_u64,
        max_attempts in 1_u32..=5_u32,
        start_now in 0_u64..=100_000_u64,
        plan_id in any::<[u8; 32]>(),
    ) {
        let limits = valid_limits(1_000, 2, 2, 500, retry_base_ms, max_attempts);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;
        sched
            .enqueue(MigrationJob {
                plan_id,
                tenant: String::from("t1"),
                bytes: 64,
                attempts: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;

        let mut now = start_now;
        for attempt in 1..=max_attempts {
            let leased = sched.tick(now);
            prop_assert_eq!(leased.len(), 1);
            let outcome = sched
                .fail(&plan_id, now)
                .map_err(|err| TestCaseError::fail(format!("fail failed: {err:?}")))?;
            if attempt < max_attempts {
                let shift = attempt.saturating_sub(1).min(32);
                let expected_at = now.saturating_add(retry_base_ms.saturating_mul(1_u64 << shift));
                prop_assert_eq!(outcome, FailOutcome::RetryAt(expected_at));
                now = expected_at;
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
            }
        }
        prop_assert_eq!(sched.counts(), (0, 0, 0, 1));
        prop_assert_eq!(sched.parked().count(), 1);
    }

    #[test]
    fn prop_scheduler_heartbeat_extends_lease_deadline(
        lease_ms in 10_u64..=5_000_u64,
        t0 in 0_u64..=100_000_u64,
        hb_frac in 1_u64..=9_u64,
        plan_id in any::<[u8; 32]>(),
    ) {
        let hb_offset = (lease_ms / 10).max(1).saturating_mul(hb_frac).min(lease_ms - 1);
        let limits = valid_limits(1_000, 2, 2, lease_ms, 100, 3);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;
        sched
            .enqueue(MigrationJob {
                plan_id,
                tenant: String::from("t1"),
                bytes: 128,
                attempts: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;

        let leased = sched.tick(t0);
        prop_assert_eq!(leased.len(), 1);

        let hb_time = t0.saturating_add(hb_offset);
        sched
            .heartbeat(&plan_id, hb_time)
            .map_err(|err| TestCaseError::fail(format!("heartbeat failed: {err:?}")))?;

        // At original deadline t0 + lease_ms, lease must still be held.
        let mid = sched.tick(t0.saturating_add(lease_ms));
        prop_assert!(mid.is_empty());
        prop_assert_eq!(sched.counts(), (0, 1, 0, 0));

        // At extended deadline hb_time + lease_ms, lease lapses and is re-leased.
        let after = sched.tick(hb_time.saturating_add(lease_ms));
        prop_assert_eq!(after.len(), 1);
        prop_assert_eq!(sched.counts(), (0, 1, 0, 0));
    }

    #[test]
    fn prop_scheduler_drive_conserves_all_jobs(
        specs in prop::collection::vec((arb_tenant(), 1_u64..=2_000_u64, any::<bool>()), 1..=12),
        jobs_per_tick in 1_u32..=6_u32,
        max_in_flight in 1_u32..=6_u32,
        max_attempts in 1_u32..=3_u32,
    ) {
        let limits = valid_limits(1_500, jobs_per_tick, max_in_flight, 1_000, 100, max_attempts);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;

        let mut outcomes = BTreeSet::new();
        for (idx, (tenant, bytes, should_ok)) in specs.iter().enumerate() {
            let id_byte = u8::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("idx conversion: {err}")))?;
            if *should_ok {
                outcomes.insert(id_byte);
            }
            sched
                .enqueue(make_job(id_byte, tenant.clone(), *bytes))
                .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;
        }

        let report = sched.drive(1_000, |job| {
            let first = job.plan_id.first().copied().unwrap_or(u8::MAX);
            if outcomes.contains(&first) {
                Ok(first)
            } else {
                Err("transient")
            }
        });

        let handled = report.committed.len() + report.retried.len() + report.parked.len();
        let cap = usize::try_from(jobs_per_tick.min(max_in_flight)).unwrap_or(usize::MAX);
        prop_assert!(handled <= cap);

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(l, 0);
        prop_assert_eq!(q + l + w + p + report.committed.len(), specs.len());
    }

    #[test]
    fn prop_scheduler_checkpoint_resume_roundtrip_requeues_leased(
        job_count in 3_usize..=10_usize,
        fail_first in any::<bool>(),
    ) {
        let limits = valid_limits(500, 2, 4, 1_000, 200, 2);
        let mut sched = MigrationScheduler::new(limits)
            .map_err(|err| TestCaseError::fail(format!("new failed: {err:?}")))?;

        for idx in 0..job_count {
            let id_byte = u8::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("idx conversion: {err}")))?;
            let tenant = if idx % 2 == 0 {
                String::from("even")
            } else {
                String::from("odd")
            };
            sched
                .enqueue(make_job(id_byte, tenant, 100))
                .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err:?}")))?;
        }

        let leased = sched.tick(10);
        if let Some(first) = leased.first().filter(|_| fail_first) {
            sched
                .fail(&first.plan_id, 10)
                .map_err(|err| TestCaseError::fail(format!("fail failed: {err:?}")))?;
        }

        let (orig_q, orig_l, orig_w, orig_p) = sched.counts();
        let bytes = sched
            .checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint failed: {err:?}")))?;
        let resumed = MigrationScheduler::resume(limits, &bytes)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err:?}")))?;

        prop_assert_eq!(resumed.counts(), (orig_q + orig_l, 0, orig_w, orig_p));

        let bytes2 = resumed
            .checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint 2 failed: {err:?}")))?;
        let resumed2 = MigrationScheduler::resume(limits, &bytes2)
            .map_err(|err| TestCaseError::fail(format!("resume 2 failed: {err:?}")))?;
        prop_assert_eq!(resumed, resumed2);
    }

    #[test]
    fn prop_scheduler_resume_rejects_bad_version_shape_and_duplicates(
        bad_version in any::<u64>().prop_filter("exclude valid version", |v| {
            *v != SCHEDULER_CHECKPOINT_VERSION
        }),
        dup_plan_id in any::<[u8; 32]>(),
    ) {
        let limits = valid_limits(1_000, 2, 2, 1_000, 100, 3);

        // Wrong version
        let wrong_ver = encode_canonical(&Value::Array(vec![
            Value::UInt(bad_version),
            Value::Array(Vec::new()),
            Value::Array(Vec::new()),
            Value::Array(Vec::new()),
        ]))
        .map_err(|err| TestCaseError::fail(format!("cbor encode: {err}")))?;
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &wrong_ver),
            Err(SchedulerError::Malformed("version"))
        );

        // Duplicate plan_id across queued and parked
        let job_val = Value::Array(vec![
            Value::Bytes(dup_plan_id.to_vec()),
            Value::Text(String::from("tenant")),
            Value::UInt(100),
            Value::UInt(0),
        ]);
        let dup_cbor = encode_canonical(&Value::Array(vec![
            Value::UInt(SCHEDULER_CHECKPOINT_VERSION),
            Value::Array(vec![job_val.clone()]),
            Value::Array(Vec::new()),
            Value::Array(vec![job_val]),
        ]))
        .map_err(|err| TestCaseError::fail(format!("cbor encode dup: {err}")))?;
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &dup_cbor),
            Err(SchedulerError::Duplicate)
        );

        // Empty and non-array top-level payloads
        prop_assert!(matches!(
            MigrationScheduler::resume(limits, &[]),
            Err(SchedulerError::Malformed(_))
        ));
        let non_array = encode_canonical(&Value::UInt(1))
            .map_err(|err| TestCaseError::fail(format!("cbor encode uint: {err}")))?;
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &non_array),
            Err(SchedulerError::Malformed("not an array"))
        );
    }
}
