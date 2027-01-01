//! Property-based tests for `id_store::blob_migration::scheduler`
//! (`MigrationScheduler`, `MigrationJob`, `SchedulerLimits`, `SchedulerError`,
//! `FailOutcome`, `DriveReport`, canonical CBOR checkpoint/resume).
//!
//! Producer audit slice: `pkgs/id/crates/id-store/src/blob_migration/scheduler.rs`
//! (Refs #27653, Refs #4405).
//!
//! ABI boundary: pure Rust property-based integration test; defines no `extern`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).

use std::collections::{BTreeMap, BTreeSet};

use id_core::canonical_cbor::{Value, encode_canonical};
use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SCHEDULER_CHECKPOINT_VERSION, SchedulerError,
    SchedulerLimits,
};
use proptest::prelude::*;

fn plan_id_from(seed: u16) -> [u8; 32] {
    let mut id = [0_u8; 32];
    let bytes = seed.to_be_bytes();
    id[0] = bytes[0];
    id[1] = bytes[1];
    id[31] = bytes[1].wrapping_mul(31).wrapping_add(bytes[0]);
    id
}

fn valid_limits_strategy() -> impl Strategy<Value = SchedulerLimits> {
    (
        1_u64..100_000,
        1_u32..16,
        1_u32..32,
        1_u64..60_000,
        0_u64..5_000,
        1_u32..8,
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

fn job_from(seed: u16, tenant: String, bytes: u64) -> MigrationJob {
    MigrationJob {
        plan_id: plan_id_from(seed),
        tenant,
        bytes,
        attempts: 0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn invalid_limits_rejected_when_any_required_limit_is_zero(
        zero_field in 0_u8..5,
        base in valid_limits_strategy(),
    ) {
        let mut bad = base;
        match zero_field {
            0 => bad.bytes_per_tick = 0,
            1 => bad.jobs_per_tick = 0,
            2 => bad.max_in_flight = 0,
            3 => bad.lease_ms = 0,
            _ => bad.max_attempts = 0,
        }
        prop_assert_eq!(MigrationScheduler::new(bad), Err(SchedulerError::InvalidLimits));
        prop_assert_eq!(
            MigrationScheduler::resume(bad, b""),
            Err(SchedulerError::InvalidLimits)
        );

        // retry_base_ms == 0 is explicitly permitted when all other limits are non-zero.
        let mut zero_retry = base;
        zero_retry.retry_base_ms = 0;
        prop_assert!(MigrationScheduler::new(zero_retry).is_ok());
    }

    #[test]
    fn duplicate_plan_id_rejected_across_all_states_and_allowed_after_complete(
        seed in any::<u16>(),
        bytes in any::<u64>(),
        other_bytes in any::<u64>(),
        max_attempts in 2_u32..6,
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 1_000,
            jobs_per_tick: 4,
            max_in_flight: 4,
            lease_ms: 1_000,
            retry_base_ms: 50,
            max_attempts,
        };
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };
        let pid = plan_id_from(seed);
        let original = job_from(seed, "tenant-a".to_owned(), bytes);
        let duplicate = job_from(seed, "tenant-b".to_owned(), other_bytes);

        // Queued state rejects duplicates.
        prop_assert_eq!(scheduler.enqueue(original.clone()), Ok(()));
        prop_assert_eq!(scheduler.enqueue(duplicate.clone()), Err(SchedulerError::Duplicate));

        // Leased state rejects duplicates.
        let handed = scheduler.tick(10);
        prop_assert_eq!(handed.len(), 1);
        prop_assert_eq!(scheduler.enqueue(duplicate.clone()), Err(SchedulerError::Duplicate));

        // Waiting-for-retry state rejects duplicates.
        let outcome = scheduler.fail(&pid, 20);
        prop_assert!(matches!(outcome, Ok(FailOutcome::RetryAt(_))));
        prop_assert_eq!(scheduler.enqueue(duplicate.clone()), Err(SchedulerError::Duplicate));

        // Complete removes knowledge, allowing a fresh enqueue of the same plan id.
        let Ok(FailOutcome::RetryAt(retry_at)) = outcome else {
            return Err(TestCaseError::fail("expected RetryAt"));
        };
        let handed_again = scheduler.tick(retry_at);
        prop_assert_eq!(handed_again.len(), 1);
        prop_assert!(scheduler.complete(&pid).is_ok());
        prop_assert_eq!(scheduler.enqueue(original), Ok(()));

        // Parked state permanently rejects duplicates.
        let mut now = retry_at.saturating_add(10);
        for _ in 0..max_attempts {
            let batch = scheduler.tick(now);
            prop_assert_eq!(batch.len(), 1);
            match scheduler.fail(&pid, now) {
                Ok(FailOutcome::RetryAt(next_at)) => now = next_at,
                Ok(FailOutcome::Parked) => break,
                Err(err) => {
                    return Err(TestCaseError::fail(format!("unexpected fail error: {err:?}")));
                }
            }
        }
        prop_assert_eq!(scheduler.parked().count(), 1);
        prop_assert_eq!(scheduler.enqueue(duplicate), Err(SchedulerError::Duplicate));
    }

    #[test]
    fn tick_respects_count_in_flight_and_byte_budget_with_oversized_progress(
        limits in valid_limits_strategy(),
        sizes in prop::collection::vec(
            prop_oneof![
                Just(0_u64),
                1_u64..200_000,
                Just(u64::MAX),
            ],
            1..24,
        ),
    ) {
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };
        for (idx, bytes) in sizes.iter().copied().enumerate() {
            let seed = u16::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let tenant = format!("t{}", idx % 4);
            prop_assert_eq!(scheduler.enqueue(job_from(seed, tenant, bytes)), Ok(()));
        }

        let max_in_flight = usize::try_from(limits.max_in_flight)
            .map_err(|err| TestCaseError::fail(format!("usize overflow: {err}")))?;
        let jobs_per_tick = usize::try_from(limits.jobs_per_tick)
            .map_err(|err| TestCaseError::fail(format!("usize overflow: {err}")))?;

        let mut now = 0_u64;
        for _ in 0..4 {
            let (queued_before, in_flight_before, _, _) = scheduler.counts();
            let room = max_in_flight.saturating_sub(in_flight_before);
            let handed = scheduler.tick(now);

            prop_assert!(handed.len() <= jobs_per_tick);
            prop_assert!(handed.len() <= room);

            let (_, in_flight_after, _, _) = scheduler.counts();
            prop_assert!(in_flight_after <= max_in_flight);

            if handed.len() > 1 {
                let total_bytes: u128 = handed.iter().map(|j| u128::from(j.bytes)).sum();
                prop_assert!(total_bytes <= u128::from(limits.bytes_per_tick));
            }
            if queued_before > 0 && room > 0 {
                // Even an oversized front job must make forward progress alone.
                prop_assert!(!handed.is_empty());
            }
            now = now.saturating_add(1);
        }
    }

    #[test]
    fn round_robin_fairness_serves_every_tenant_within_one_cycle(
        tenant_count in 2_usize..8,
        heavy_jobs in 8_usize..24,
    ) {
        let per_tick = u32::try_from(tenant_count)
            .map_err(|err| TestCaseError::fail(format!("u32 overflow: {err}")))?;
        let limits = SchedulerLimits {
            bytes_per_tick: 10_000,
            jobs_per_tick: per_tick,
            max_in_flight: per_tick,
            lease_ms: 5_000,
            retry_base_ms: 100,
            max_attempts: 3,
        };
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };

        let mut seed = 0_u16;
        for _ in 0..heavy_jobs {
            prop_assert_eq!(scheduler.enqueue(job_from(seed, "t00".to_owned(), 10)), Ok(()));
            seed = seed.wrapping_add(1);
        }
        for t in 1..tenant_count {
            let name = format!("t{t:02}");
            prop_assert_eq!(scheduler.enqueue(job_from(seed, name, 10)), Ok(()));
            seed = seed.wrapping_add(1);
        }

        let handed = scheduler.tick(0);
        prop_assert_eq!(handed.len(), tenant_count);
        let served: BTreeSet<String> = handed.into_iter().map(|j| j.tenant).collect();
        prop_assert_eq!(served.len(), tenant_count);
    }

    #[test]
    fn heartbeat_extends_lease_and_unleased_operations_return_not_leased(
        lease_ms in 10_u64..10_000,
        t0 in 0_u64..100_000,
        hb_offset_frac in 1_u64..10,
        seed in any::<u16>(),
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 1_000,
            jobs_per_tick: 4,
            max_in_flight: 4,
            lease_ms,
            retry_base_ms: 100,
            max_attempts: 3,
        };
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };
        let pid = plan_id_from(seed);
        let unknown = plan_id_from(seed.wrapping_add(1));

        // Before leasing, heartbeat/complete/fail all return NotLeased.
        prop_assert_eq!(scheduler.heartbeat(&pid, t0), Err(SchedulerError::NotLeased));
        prop_assert_eq!(scheduler.complete(&pid), Err(SchedulerError::NotLeased));
        prop_assert_eq!(scheduler.fail(&pid, t0), Err(SchedulerError::NotLeased));

        prop_assert_eq!(scheduler.enqueue(job_from(seed, "a".to_owned(), 10)), Ok(()));
        let leased = scheduler.tick(t0);
        prop_assert_eq!(leased.len(), 1);

        // Heartbeat strictly before original deadline pushes expiry forward.
        let hb_delta = (lease_ms / 10).saturating_mul(hb_offset_frac).max(1).min(lease_ms - 1);
        let t_hb = t0.saturating_add(hb_delta);
        prop_assert_eq!(scheduler.heartbeat(&pid, t_hb), Ok(()));
        prop_assert_eq!(scheduler.heartbeat(&unknown, t_hb), Err(SchedulerError::NotLeased));

        // At original deadline, the lease is still alive.
        let at_original = scheduler.tick(t0.saturating_add(lease_ms));
        prop_assert!(at_original.is_empty());
        prop_assert_eq!(scheduler.counts(), (0, 1, 0, 0));

        // At extended deadline, the lease lapses and the job is handed out again.
        let at_extended = scheduler.tick(t_hb.saturating_add(lease_ms));
        prop_assert_eq!(at_extended.len(), 1);
        prop_assert_eq!(at_extended[0].plan_id, pid);
    }

    #[test]
    fn exponential_backoff_saturates_safely_and_parks_at_max_attempts(
        retry_base_ms in prop_oneof![
            Just(0_u64),
            1_u64..10_000,
            Just(u64::MAX / 2),
            Just(u64::MAX),
        ],
        max_attempts in 1_u32..8,
        start_now in prop_oneof![0_u64..100_000, Just(u64::MAX - 5)],
        seed in any::<u16>(),
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 1_000,
            jobs_per_tick: 4,
            max_in_flight: 4,
            lease_ms: 100,
            retry_base_ms,
            max_attempts,
        };
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };
        let pid = plan_id_from(seed);
        prop_assert_eq!(scheduler.enqueue(job_from(seed, "a".to_owned(), 1)), Ok(()));

        let mut now = start_now;
        for attempt in 1..=max_attempts {
            let handed = scheduler.tick(now);
            prop_assert_eq!(handed.len(), 1);
            let outcome = scheduler.fail(&pid, now);
            if attempt == max_attempts {
                prop_assert_eq!(outcome, Ok(FailOutcome::Parked));
                prop_assert_eq!(scheduler.counts(), (0, 0, 0, 1));
                let parked_ids: Vec<[u8; 32]> = scheduler.parked().map(|j| j.plan_id).collect();
                prop_assert_eq!(parked_ids, vec![pid]);
            } else {
                let shift = attempt.saturating_sub(1).min(32);
                let expected_delay = retry_base_ms.saturating_mul(1_u64 << shift);
                let expected_at = now.saturating_add(expected_delay);
                prop_assert_eq!(outcome, Ok(FailOutcome::RetryAt(expected_at)));
                // Avoid u64::MAX boundary where tick(u64::MAX) cannot dequeue RetryAt(u64::MAX)
                // (documented in PROPOSED_ISSUES.md).
                if expected_at == u64::MAX {
                    break;
                }
                now = expected_at;
            }
        }
    }

    #[test]
    fn checkpoint_resume_roundtrip_preserves_state_and_is_idempotent(
        limits in valid_limits_strategy(),
        ops in prop::collection::vec((0_u8..5, 0_u16..24, 1_u64..500), 1..80),
    ) {
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };
        let mut now = 0_u64;
        for (op, seed, step) in ops {
            now = now.saturating_add(step);
            let pid = plan_id_from(seed);
            match op {
                0 => {
                    let tenant = format!("t{}", seed % 4);
                    let _ = scheduler.enqueue(job_from(seed, tenant, u64::from(seed) * 10));
                }
                1 => {
                    let _ = scheduler.tick(now);
                }
                2 => {
                    let _ = scheduler.heartbeat(&pid, now);
                }
                3 => {
                    let _ = scheduler.complete(&pid);
                }
                _ => {
                    let _ = scheduler.fail(&pid, now);
                }
            }
        }

        let (q, l, w, p) = scheduler.counts();
        let Ok(bytes1) = scheduler.checkpoint() else {
            return Err(TestCaseError::fail("checkpoint encoding failed"));
        };
        let Ok(resumed1) = MigrationScheduler::resume(limits, &bytes1) else {
            return Err(TestCaseError::fail("resume failed on valid checkpoint"));
        };

        // Leased jobs are requeued on resume; waiting and parked counts are preserved.
        prop_assert_eq!(resumed1.counts(), (q + l, 0, w, p));

        // Second checkpoint/resume cycle must be strictly idempotent.
        let Ok(bytes2) = resumed1.checkpoint() else {
            return Err(TestCaseError::fail("second checkpoint encoding failed"));
        };
        let Ok(resumed2) = MigrationScheduler::resume(limits, &bytes2) else {
            return Err(TestCaseError::fail("second resume failed"));
        };
        prop_assert_eq!(&resumed2, &resumed1);
        let Ok(bytes3) = resumed2.checkpoint() else {
            return Err(TestCaseError::fail("third checkpoint encoding failed"));
        };
        prop_assert_eq!(bytes3, bytes2);
    }

    #[test]
    fn resume_rejects_malformed_wrong_version_and_duplicate_checkpoints(
        garbage in prop::collection::vec(any::<u8>(), 0..96),
        bad_version in (0_u64..100).prop_filter("must not be v1", |v| *v != SCHEDULER_CHECKPOINT_VERSION),
        seed in any::<u16>(),
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 1_000,
            jobs_per_tick: 4,
            max_in_flight: 4,
            lease_ms: 1_000,
            retry_base_ms: 100,
            max_attempts: 3,
        };

        // Random bytes either fail CBOR decode or fail schema validation.
        if let Err(err) = MigrationScheduler::resume(limits, &garbage) {
            prop_assert!(matches!(err, SchedulerError::Malformed(_) | SchedulerError::Duplicate));
        }

        // Wrong checkpoint version is rejected with Malformed("version").
        let wrong_ver = Value::Array(vec![
            Value::UInt(bad_version),
            Value::Array(Vec::new()),
            Value::Array(Vec::new()),
            Value::Array(Vec::new()),
        ]);
        let Ok(wrong_ver_bytes) = encode_canonical(&wrong_ver) else {
            return Err(TestCaseError::fail("canonical encode failed"));
        };
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &wrong_ver_bytes),
            Err(SchedulerError::Malformed("version"))
        );

        // Duplicate plan_id across queued and parked is rejected with Duplicate.
        let pid = plan_id_from(seed);
        let job_val = Value::Array(vec![
            Value::Bytes(pid.to_vec()),
            Value::Text("t".to_owned()),
            Value::UInt(42),
            Value::UInt(0),
        ]);
        let dup_ckpt = Value::Array(vec![
            Value::UInt(SCHEDULER_CHECKPOINT_VERSION),
            Value::Array(vec![job_val.clone()]),
            Value::Array(Vec::new()),
            Value::Array(vec![job_val]),
        ]);
        let Ok(dup_bytes) = encode_canonical(&dup_ckpt) else {
            return Err(TestCaseError::fail("canonical encode failed"));
        };
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &dup_bytes),
            Err(SchedulerError::Duplicate)
        );

        // Attempts exceeding u32::MAX are rejected with Malformed("attempts").
        let huge_attempts = Value::Array(vec![
            Value::UInt(SCHEDULER_CHECKPOINT_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(pid.to_vec()),
                Value::Text("t".to_owned()),
                Value::UInt(1),
                Value::UInt(u64::from(u32::MAX) + 1),
            ])]),
            Value::Array(Vec::new()),
            Value::Array(Vec::new()),
        ]);
        let Ok(huge_bytes) = encode_canonical(&huge_attempts) else {
            return Err(TestCaseError::fail("canonical encode failed"));
        };
        prop_assert_eq!(
            MigrationScheduler::resume(limits, &huge_bytes),
            Err(SchedulerError::Malformed("attempts"))
        );
    }

    #[test]
    fn drive_partitions_outcomes_and_conserves_job_counts(
        entries in prop::collection::vec((any::<bool>(), 1_u64..200), 1..16),
        max_attempts in 1_u32..4,
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 1_000,
            jobs_per_tick: 6,
            max_in_flight: 6,
            lease_ms: 1_000,
            retry_base_ms: 50,
            max_attempts,
        };
        let Ok(mut scheduler) = MigrationScheduler::new(limits) else {
            return Err(TestCaseError::fail("valid limits rejected"));
        };

        let mut should_succeed = BTreeMap::new();
        for (idx, (ok, bytes)) in entries.iter().copied().enumerate() {
            let seed = u16::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let pid = plan_id_from(seed);
            should_succeed.insert(pid, ok);
            let tenant = format!("t{}", idx % 3);
            prop_assert_eq!(scheduler.enqueue(job_from(seed, tenant, bytes)), Ok(()));
        }

        let mut committed_total = 0_usize;
        let mut now = 0_u64;
        for _ in 0..8 {
            let report = scheduler.drive(now, |job| {
                if should_succeed.get(&job.plan_id).copied().unwrap_or(false) {
                    Ok(job.bytes)
                } else {
                    Err("simulated failure")
                }
            });
            committed_total += report.committed.len();
            let (q, l, w, p) = scheduler.counts();
            prop_assert_eq!(l, 0);
            prop_assert_eq!(q + w + p + committed_total, entries.len());
            if q == 0 && w == 0 {
                break;
            }
            now = now.saturating_add(500);
        }
    }
}
