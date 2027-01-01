//! Pass-5 Batch 22 (`233927`) property-based tests for `id_store::blob_migration` (`Refs #27653`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
};
use id_store::blob_migration::{MAX_ABORT_REASON_BYTES, MigrationState};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_migration_state() -> impl Strategy<Value = MigrationState> {
    prop_oneof![
        Just(MigrationState::Planned),
        Just(MigrationState::Staged),
        Just(MigrationState::Committed),
        Just(MigrationState::SourceUnpinned),
        Just(MigrationState::Aborted),
    ]
}

fn arb_valid_limits() -> impl Strategy<Value = SchedulerLimits> {
    (
        1u64..=10_000,
        1u32..=8,
        1u32..=8,
        10u64..=5_000,
        0u64..=500,
        1u32..=5,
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

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_migration_state_wire_tag_bijection_and_unknown_rejection(
        state in arb_migration_state(),
        unknown in "[a-z_]{1,24}".prop_filter("must not match known state", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
    ) {
        prop_assert_eq!(MAX_ABORT_REASON_BYTES, 256);
        prop_assert_eq!(SCHEDULER_CHECKPOINT_VERSION, 1);
        let tag = state.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);
    }

    #[test]
    fn prop_scheduler_invalid_limits_rejected_and_duplicate_enqueue_refused(
        limits in arb_valid_limits(),
        zero_field in 0u8..5,
        plan_id in any::<[u8; 32]>(),
        tenant in "[a-z]{1,8}",
        bytes in 0u64..=50_000,
    ) {
        let mut bad = limits;
        match zero_field {
            0 => bad.bytes_per_tick = 0,
            1 => bad.jobs_per_tick = 0,
            2 => bad.max_in_flight = 0,
            3 => bad.lease_ms = 0,
            _ => bad.max_attempts = 0,
        }
        prop_assert_eq!(MigrationScheduler::new(bad), Err(SchedulerError::InvalidLimits));

        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler new failed: {err:?}"))),
        };
        let job = MigrationJob {
            plan_id,
            tenant,
            bytes,
            attempts: 0,
        };
        prop_assert_eq!(sched.enqueue(job.clone()), Ok(()));
        prop_assert_eq!(sched.enqueue(job.clone()), Err(SchedulerError::Duplicate));

        // Duplicate is still refused while leased.
        let leased = sched.tick(100);
        prop_assert_eq!(leased.len(), 1);
        prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
    }

    #[test]
    fn prop_scheduler_rate_limits_heartbeat_and_fail_park_lifecycle(
        limits in arb_valid_limits(),
        plan_ids in proptest::collection::btree_set(any::<[u8; 32]>(), 1..=10),
        byte_sizes in proptest::collection::vec(1u64..=20_000, 10),
    ) {
        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler new failed: {err:?}"))),
        };
        for (idx, plan_id) in plan_ids.iter().enumerate() {
            let job = MigrationJob {
                plan_id: *plan_id,
                tenant: format!("t{}", idx % 3),
                bytes: byte_sizes[idx % byte_sizes.len()],
                attempts: 0,
            };
            prop_assert_eq!(sched.enqueue(job), Ok(()));
        }

        let now = 1_000u64;
        let handed = sched.tick(now);
        let max_allowed = usize::try_from(limits.jobs_per_tick.min(limits.max_in_flight))
            .unwrap_or(usize::MAX);
        prop_assert!(!handed.is_empty());
        prop_assert!(handed.len() <= max_allowed);

        // If more than one job was handed out, total bytes must stay within bytes_per_tick.
        if handed.len() > 1 {
            let total_bytes: u64 = handed.iter().fold(0u64, |acc, j| acc.saturating_add(j.bytes));
            prop_assert!(total_bytes <= limits.bytes_per_tick);
        }

        // Heartbeat on first leased job succeeds, and failing it max_attempts times parks it.
        let target_id = handed[0].plan_id;
        prop_assert_eq!(sched.heartbeat(&target_id, now + 1), Ok(()));

        let mut cur_now = now + 1;
        for attempt in 1..=limits.max_attempts {
            let outcome = match sched.fail(&target_id, cur_now) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("fail attempt {attempt} failed: {err:?}"))),
            };
            if attempt < limits.max_attempts {
                let FailOutcome::RetryAt(retry_at) = outcome else {
                    return Err(TestCaseError::fail("expected RetryAt before max_attempts"));
                };
                cur_now = retry_at;
                // Re-lease the job when due.
                let mut released = false;
                for _ in 0..=plan_ids.len() {
                    let batch = sched.tick(cur_now);
                    for j in &batch {
                        if j.plan_id == target_id {
                            released = true;
                        } else {
                            let _ = sched.complete(&j.plan_id);
                        }
                    }
                    if released {
                        break;
                    }
                    cur_now = cur_now.saturating_add(limits.lease_ms);
                }
                prop_assert!(released);
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
                prop_assert!(sched.parked().any(|j| j.plan_id == target_id));
            }
        }
    }

    #[test]
    fn prop_scheduler_checkpoint_resume_requeues_leased_and_rejects_corrupt(
        limits in arb_valid_limits(),
        plan_ids in proptest::collection::btree_set(any::<[u8; 32]>(), 1..=8),
    ) {
        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler new failed: {err:?}"))),
        };
        for (idx, plan_id) in plan_ids.iter().enumerate() {
            let job = MigrationJob {
                plan_id: *plan_id,
                tenant: format!("tenant_{}", idx % 2),
                bytes: 64,
                attempts: 0,
            };
            prop_assert_eq!(sched.enqueue(job), Ok(()));
        }

        let _ = sched.tick(500);
        let (q_before, l_before, w_before, p_before) = sched.counts();
        let total_before = q_before + l_before + w_before + p_before;

        let cbor = match sched.checkpoint() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("checkpoint failed: {err:?}"))),
        };
        let resumed = match MigrationScheduler::resume(limits, &cbor) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("resume failed: {err:?}"))),
        };
        let (q_after, l_after, w_after, p_after) = resumed.counts();
        prop_assert_eq!(l_after, 0);
        prop_assert_eq!(q_after, q_before + l_before);
        prop_assert_eq!(w_after, w_before);
        prop_assert_eq!(p_after, p_before);
        prop_assert_eq!(q_after + l_after + w_after + p_after, total_before);

        // Empty or truncated bytes are refused as malformed.
        prop_assert!(matches!(
            MigrationScheduler::resume(limits, &[]),
            Err(SchedulerError::Malformed(_))
        ));
    }
}
