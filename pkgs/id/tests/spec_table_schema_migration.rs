//! Spec-derived test table for `id_core::graph::schema_migration` (#20793, #20785).
//!
//! Covers plan validation, throttled backfill with oversized first-record
//! progress, write routing and read-from across all phases, phase transition
//! guards, rollback, tick error/failure handling, and checkpoint/resume.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::schema_lineage::MAX_MIGRATION_BYTES;
use id_core::graph::schema_migration::{
    CHECKPOINT_VERSION, DropGeneration, MAX_CHECKPOINT_BYTES, MAX_KEY_BYTES, MigrationError,
    MigrationPlan, MigrationRunner, Phase, ReadFrom, TickBudget, Watermark, WriteRoute,
};
use id_core::id_shape::{ContentId, HashProfile};

fn schema(seed: &[u8]) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap()
}

fn plan() -> MigrationPlan {
    MigrationPlan::new(schema(b"schema-v1"), schema(b"schema-v2"), "v1-to-v2").unwrap()
}

#[allow(clippy::unnecessary_wraps)]
fn upper(_key: &[u8], record: &[u8]) -> Result<Vec<u8>, &'static str> {
    Ok(record.to_ascii_uppercase())
}

#[test]
fn schema_migration_constants_and_plan_validation_table() {
    assert_eq!(CHECKPOINT_VERSION, 1);
    assert_eq!(MAX_KEY_BYTES, 4096);
    assert_eq!(MAX_CHECKPOINT_BYTES, MAX_KEY_BYTES + 512);

    let s1 = schema(b"s1");
    let s2 = schema(b"s2");
    assert!(matches!(
        MigrationPlan::new(s1, s1, "same"),
        Err(MigrationError::InvalidPlan(_))
    ));
    assert!(matches!(
        MigrationPlan::new(s1, s2, ""),
        Err(MigrationError::InvalidPlan(_))
    ));
    let over = "m".repeat(MAX_MIGRATION_BYTES + 1);
    assert!(matches!(
        MigrationPlan::new(s1, s2, &over),
        Err(MigrationError::InvalidPlan(_))
    ));

    let p1 = MigrationPlan::new(s1, s2, "m1").unwrap();
    let p2 = MigrationPlan::new(s1, s2, "m2").unwrap();
    assert_eq!(p1.from(), &s1);
    assert_eq!(p1.to(), &s2);
    assert_eq!(p1.name(), "m1");
    assert_eq!(p1.id(), MigrationPlan::new(s1, s2, "m1").unwrap().id());
    assert_ne!(p1.id(), p2.id());
}

#[test]
fn schema_migration_throttled_backfill_and_oversized_first_record() {
    let recs: Vec<(&[u8], &[u8])> = vec![
        (b"k1", b"abcdefghij"),
        (b"k2", b"xy"),
        (b"k3", b"z"),
    ];
    let mut r1 = MigrationRunner::new(plan());
    let tiny_bytes = TickBudget {
        max_records: 10,
        max_bytes: 3,
    };

    // First record is 10 bytes > max_bytes(3), yet must make progress alone.
    let t1 = r1.tick(recs.iter().copied(), tiny_bytes, upper).unwrap();
    assert_eq!(t1.writes.len(), 1);
    assert_eq!(t1.writes[0].key, b"k1");
    assert_eq!(t1.writes[0].record, b"ABCDEFGHIJ");
    assert!(t1.throttled);
    assert!(!t1.exhausted);
    assert_eq!(r1.watermark(), &Watermark::After(b"k1".to_vec()));

    // Remaining two records sum to 3 bytes <= max_bytes(3) and exhaust the source.
    let t2 = r1.tick(recs.iter().copied(), tiny_bytes, upper).unwrap();
    assert_eq!(t2.writes.len(), 2);
    assert!(!t2.throttled);
    assert!(t2.exhausted);
    assert_eq!(r1.watermark(), &Watermark::End);
    assert_eq!(r1.migrated(), 3);
    assert_eq!(r1.bytes(), 13);

    // Independent runner over the same source in one tick produces the exact same digest.
    let mut r2 = MigrationRunner::new(plan());
    let full = TickBudget {
        max_records: 100,
        max_bytes: 1024,
    };
    let t_all = r2.tick(recs.iter().copied(), full, upper).unwrap();
    assert!(t_all.exhausted);
    assert_eq!(r1.digest(), r2.digest());
}

#[test]
fn schema_migration_read_from_and_write_routing_across_phases() {
    let mut runner = MigrationRunner::new(plan());
    assert_eq!(runner.phase(), Phase::Backfilling);
    assert_eq!(runner.read_from(), ReadFrom::Source);
    assert_eq!(runner.route_write(b"a"), WriteRoute::SourceOnly);

    let recs: Vec<(&[u8], &[u8])> = vec![(b"a", b"1"), (b"b", b"2"), (b"c", b"3")];
    let one = TickBudget {
        max_records: 1,
        max_bytes: 1024,
    };
    runner.tick(recs.iter().copied(), one, upper).unwrap();
    assert_eq!(runner.watermark(), &Watermark::After(b"a".to_vec()));
    assert_eq!(runner.route_write(b"a"), WriteRoute::Both);
    assert_eq!(runner.route_write(b"b"), WriteRoute::SourceOnly);

    let all = TickBudget {
        max_records: 10,
        max_bytes: 1024,
    };
    runner.tick(recs.iter().copied(), all, upper).unwrap();
    assert_eq!(runner.watermark(), &Watermark::End);
    assert_eq!(runner.route_write(b"zzz"), WriteRoute::Both);

    runner.cut_over().unwrap();
    assert_eq!(runner.phase(), Phase::CutOver);
    assert_eq!(runner.read_from(), ReadFrom::Derived);
    assert_eq!(runner.route_write(b"zzz"), WriteRoute::Both);

    runner.contract().unwrap();
    assert_eq!(runner.phase(), Phase::Contracted);
    assert_eq!(runner.read_from(), ReadFrom::Derived);
    assert_eq!(runner.route_write(b"zzz"), WriteRoute::DerivedOnly);
}

#[test]
fn schema_migration_phase_guards_and_rollback_table() {
    let p = plan();
    let mut runner = MigrationRunner::new(p.clone());

    assert_eq!(
        runner.cut_over().unwrap_err(),
        MigrationError::BackfillIncomplete
    );
    assert_eq!(
        runner.contract().unwrap_err(),
        MigrationError::WrongPhase {
            expected: Phase::CutOver,
            actual: Phase::Backfilling,
        }
    );

    let drop = runner.rollback().unwrap();
    assert_eq!(
        drop,
        DropGeneration {
            schema: *p.to(),
            plan_id: p.id(),
        }
    );
    assert_eq!(runner.phase(), Phase::RolledBack);
    assert_eq!(runner.read_from(), ReadFrom::Source);
    assert_eq!(runner.route_write(b"a"), WriteRoute::SourceOnly);
    assert_eq!(
        runner.rollback().unwrap_err(),
        MigrationError::WrongPhase {
            expected: Phase::CutOver,
            actual: Phase::RolledBack,
        }
    );
}

#[test]
fn schema_migration_tick_errors_and_callback_failure_preserve_watermark() {
    let mut runner = MigrationRunner::new(plan());
    let empty: Vec<(&[u8], &[u8])> = vec![];
    assert_eq!(
        runner
            .tick(
                empty.iter().copied(),
                TickBudget {
                    max_records: 0,
                    max_bytes: 10,
                },
                upper,
            )
            .unwrap_err(),
        MigrationError::InvalidBudget
    );
    assert_eq!(
        runner
            .tick(
                empty.iter().copied(),
                TickBudget {
                    max_records: 1,
                    max_bytes: 0,
                },
                upper,
            )
            .unwrap_err(),
        MigrationError::InvalidBudget
    );

    let budget = TickBudget {
        max_records: 10,
        max_bytes: 1024,
    };
    let ooo: Vec<(&[u8], &[u8])> = vec![(b"b", b"1"), (b"a", b"2")];
    assert_eq!(
        runner.tick(ooo.iter().copied(), budget, upper).unwrap_err(),
        MigrationError::OutOfOrder
    );

    let long_key = vec![b'k'; MAX_KEY_BYTES + 1];
    let too_long: Vec<(&[u8], &[u8])> = vec![(long_key.as_slice(), b"1")];
    assert_eq!(
        runner
            .tick(too_long.iter().copied(), budget, upper)
            .unwrap_err(),
        MigrationError::KeyTooLong
    );

    let recs: Vec<(&[u8], &[u8])> = vec![(b"a", b"ok"), (b"b", b"bad"), (b"c", b"ok")];
    let tick = runner
        .tick(recs.iter().copied(), budget, |k, v| {
            if k == b"b" {
                Err("bad-record")
            } else {
                Ok(v.to_ascii_uppercase())
            }
        })
        .unwrap();
    assert_eq!(tick.writes.len(), 1);
    assert_eq!(tick.writes[0].key, b"a");
    let failure = tick.failure.expect("expected failure on b");
    assert_eq!(failure.key, b"b");
    assert_eq!(failure.error, "bad-record");
    assert_eq!(runner.watermark(), &Watermark::After(b"a".to_vec()));
}

#[test]
fn schema_migration_checkpoint_resume_and_rejection_table() {
    let p = plan();
    let mut runner = MigrationRunner::new(p.clone());
    let recs: Vec<(&[u8], &[u8])> = vec![(b"a", b"1"), (b"b", b"2")];
    runner
        .tick(
            recs.iter().copied(),
            TickBudget {
                max_records: 1,
                max_bytes: 1024,
            },
            upper,
        )
        .unwrap();

    let cp = runner.checkpoint().unwrap();
    let resumed = MigrationRunner::resume(p.clone(), &cp).unwrap();
    assert_eq!(resumed, runner);

    let other_plan = MigrationPlan::new(schema(b"schema-v1"), schema(b"schema-v2"), "other").unwrap();
    assert_eq!(
        MigrationRunner::resume(other_plan, &cp).unwrap_err(),
        MigrationError::PlanMismatch
    );

    let oversized = vec![0u8; MAX_CHECKPOINT_BYTES + 1];
    assert!(matches!(
        MigrationRunner::resume(p.clone(), &oversized),
        Err(MigrationError::Checkpoint(_))
    ));

    let bad_ver = encode_canonical(&Value::Array(vec![
        Value::UInt(CHECKPOINT_VERSION + 1),
        Value::Bytes(p.id().to_vec()),
        Value::UInt(0),
        Value::Array(vec![Value::UInt(0)]),
        Value::UInt(0),
        Value::UInt(0),
        Value::Bytes(vec![0u8; 32]),
    ]))
    .unwrap();
    assert!(matches!(
        MigrationRunner::resume(p.clone(), &bad_ver),
        Err(MigrationError::Checkpoint(_))
    ));

    // CutOver phase (tag 1) with Start watermark (tag 0) must be rejected.
    let inconsistent = encode_canonical(&Value::Array(vec![
        Value::UInt(CHECKPOINT_VERSION),
        Value::Bytes(p.id().to_vec()),
        Value::UInt(1),
        Value::Array(vec![Value::UInt(0)]),
        Value::UInt(0),
        Value::UInt(0),
        Value::Bytes(vec![0u8; 32]),
    ]))
    .unwrap();
    assert!(matches!(
        MigrationRunner::resume(p, &inconsistent),
        Err(MigrationError::Checkpoint(_))
    ));
}
