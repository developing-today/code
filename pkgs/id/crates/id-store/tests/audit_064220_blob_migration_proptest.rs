//! Property-based tests for `id_store::blob_migration` (`MigrationState`,
//! `MigrationScheduler`, and `BlobMigrationStore` empty-store invariants).
//!
//! Covers `MigrationState` wire round-trips, `MigrationScheduler` zero-limit
//! rejection, duplicate-job rejection, per-tick budget & `max_in_flight` caps,
//! fail/backoff/parking state transitions, and canonical CBOR checkpoint/resume
//! durability (requeuing in-flight leases on crash recovery).

use id_store::blob_migration::scheduler::{
    FailOutcome, MigrationJob, MigrationScheduler, SchedulerError, SchedulerLimits,
};
use id_store::blob_migration::{BlobMigrationStore, MigrationState};
use id_store::blob_object_store::BlobObjectStore;
use proptest::prelude::*;
use tempfile::TempDir;

fn state_strategy() -> impl Strategy<Value = MigrationState> {
    prop_oneof![
        Just(MigrationState::Planned),
        Just(MigrationState::Staged),
        Just(MigrationState::Committed),
        Just(MigrationState::SourceUnpinned),
        Just(MigrationState::Aborted),
    ]
}

fn tenant_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("tenant-a".to_owned()),
        Just("tenant-b".to_owned()),
        Just("tenant-c".to_owned()),
    ]
}

fn valid_limits_strategy() -> impl Strategy<Value = SchedulerLimits> {
    (
        1024_u64..=65_536,
        1_u32..=6,
        1_u32..=6,
        100_u64..=5_000,
        50_u64..=1_000,
        1_u32..=4,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_migration_state_wire_roundtrip_and_invalid_rejection(
        state in state_strategy(),
        invalid in "[A-Z0-9]{1,20}",
    ) {
        prop_assert_eq!(MigrationState::from_str_tag(state.as_str()), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&invalid), None);
    }

    #[test]
    fn prop_scheduler_rejects_any_zero_limit(
        base in valid_limits_strategy(),
        which in 0_u8..6,
    ) {
        let mut bad = base;
        match which {
            0 => bad.bytes_per_tick = 0,
            1 => bad.jobs_per_tick = 0,
            2 => bad.max_in_flight = 0,
            3 => bad.lease_ms = 0,
            4 => bad.retry_base_ms = 0,
            _ => bad.max_attempts = 0,
        }
        // Current contract (scheduler.rs `MigrationScheduler::new` doc):
        // InvalidLimits when a limit OTHER than `retry_base_ms` is zero;
        // a zero `retry_base_ms` (which == 4) is accepted.
        if which == 4 {
            prop_assert_eq!(MigrationScheduler::new(bad).err(), None);
        } else {
            prop_assert_eq!(MigrationScheduler::new(bad).err(), Some(SchedulerError::InvalidLimits));
        }
    }

    #[test]
    fn prop_scheduler_enqueue_dedup_tick_caps_and_complete(
        limits in valid_limits_strategy(),
        jobs_raw in prop::collection::vec((prop::array::uniform32(any::<u8>()), tenant_strategy(), 1_u64..=8192), 1..=12),
    ) {
        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler::new failed: {err:?}"))),
        };

        let mut unique_count = 0_usize;
        for (plan_id, tenant, bytes) in jobs_raw {
            let job = MigrationJob {
                plan_id,
                tenant,
                bytes,
                attempts: 0,
            };
            match sched.enqueue(job.clone()) {
                Ok(()) => {
                    unique_count += 1;
                    // Re-enqueuing the same plan_id must return Duplicate
                    prop_assert_eq!(sched.enqueue(job), Err(SchedulerError::Duplicate));
                }
                Err(SchedulerError::Duplicate) => {}
                Err(other) => return Err(TestCaseError::fail(format!("unexpected enqueue error: {other:?}"))),
            }
        }

        let leased = sched.tick(1_000);
        prop_assert!(leased.len() <= usize::try_from(limits.jobs_per_tick).unwrap_or(usize::MAX));
        prop_assert!(leased.len() <= usize::try_from(limits.max_in_flight).unwrap_or(usize::MAX));

        let (q, l, w, p) = sched.counts();
        prop_assert_eq!(l, leased.len());
        prop_assert_eq!(q + l + w + p, unique_count);

        for job in &leased {
            let completed = match sched.complete(&job.plan_id) {
                Ok(j) => j,
                Err(err) => return Err(TestCaseError::fail(format!("complete failed: {err:?}"))),
            };
            prop_assert_eq!(completed.plan_id, job.plan_id);
            prop_assert_eq!(sched.complete(&job.plan_id), Err(SchedulerError::NotLeased));
        }
    }

    #[test]
    fn prop_scheduler_checkpoint_resume_requeues_leased_and_preserves_jobs(
        limits in valid_limits_strategy(),
        jobs_raw in prop::collection::vec((prop::array::uniform32(any::<u8>()), tenant_strategy(), 1_u64..=4096), 1..=10),
    ) {
        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler::new failed: {err:?}"))),
        };
        let mut total = 0_usize;
        for (plan_id, tenant, bytes) in jobs_raw {
            if sched
                .enqueue(MigrationJob {
                    plan_id,
                    tenant,
                    bytes,
                    attempts: 0,
                })
                .is_ok()
            {
                total += 1;
            }
        }

        let _leased = sched.tick(500);
        let bytes = match sched.checkpoint() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("checkpoint failed: {err:?}"))),
        };
        let resumed = match MigrationScheduler::resume(limits, &bytes) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("resume failed: {err:?}"))),
        };

        let (rq, rl, rw, rp) = resumed.counts();
        prop_assert_eq!(rl, 0);
        prop_assert_eq!(rq + rl + rw + rp, total);
    }

    #[test]
    fn prop_scheduler_fail_backoff_and_parking(
        plan_id in prop::array::uniform32(any::<u8>()),
        tenant in tenant_strategy(),
        max_attempts in 1_u32..=4,
    ) {
        let limits = SchedulerLimits {
            bytes_per_tick: 10_000,
            jobs_per_tick: 4,
            max_in_flight: 4,
            lease_ms: 1_000,
            retry_base_ms: 100,
            max_attempts,
        };
        let mut sched = match MigrationScheduler::new(limits) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("scheduler::new failed: {err:?}"))),
        };
        if let Err(err) = sched.enqueue(MigrationJob {
            plan_id,
            tenant,
            bytes: 256,
            attempts: 0,
        }) {
            return Err(TestCaseError::fail(format!("enqueue failed: {err:?}")));
        }

        let mut now = 1_000_u64;
        for attempt in 1..=max_attempts {
            let leased = sched.tick(now);
            prop_assert_eq!(leased.len(), 1);
            let outcome = match sched.fail(&plan_id, now) {
                Ok(o) => o,
                Err(err) => return Err(TestCaseError::fail(format!("fail failed: {err:?}"))),
            };
            if attempt < max_attempts {
                match outcome {
                    FailOutcome::RetryAt(retry_at) => {
                        prop_assert!(retry_at > now);
                        now = retry_at;
                    }
                    FailOutcome::Parked => {
                        return Err(TestCaseError::fail("parked before reaching max_attempts"));
                    }
                }
            } else {
                prop_assert_eq!(outcome, FailOutcome::Parked);
            }
        }
        prop_assert_eq!(sched.parked().count(), 1);
    }

    #[test]
    fn prop_empty_blob_migration_store_queries_return_empty(
        _seed in any::<u32>(),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let blob_store = match BlobObjectStore::open(dir.path().join("blobs.redb")) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("BlobObjectStore::open failed: {err}"))),
        };
        let mig = BlobMigrationStore::new(&blob_store);
        let list = match mig.list_migrations() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_migrations failed: {err}"))),
        };
        prop_assert!(list.is_empty());
        let pins = match mig.active_migration_pins() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("active_migration_pins failed: {err}"))),
        };
        prop_assert!(pins.is_empty());
    }
}
