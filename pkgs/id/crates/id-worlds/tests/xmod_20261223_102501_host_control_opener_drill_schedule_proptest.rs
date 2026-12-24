//! Cross-module property-based tests for `host_control`, `host_opener`, and
//! `host_drill_schedule` (audit run `20261223-102501`, pick #1 `[37cf8cd60405]`).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use id_worlds::host::{HostLifecycle, WakeMode};
use id_worlds::host_control::{ControlRequest, parse_source};
use id_worlds::host_drill::{DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::host_opener::HostedOpener;
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use proptest::prelude::*;
use tempfile::TempDir;

#[derive(Debug)]
struct StubOpener {
    known: BTreeSet<String>,
}

impl WorldOpener for StubOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, name: &str) -> bool {
        self.known.contains(name)
    }

    fn list(&self) -> Vec<String> {
        self.known.iter().cloned().collect()
    }

    fn durable(&self) -> bool {
        false
    }
}

fn drill_record(world: &str, at_secs: u64, passed: bool) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome: if passed {
            DrillOutcome::Pass
        } else {
            DrillOutcome::Fail
        },
        stage: "compare".to_owned(),
        source: None,
        restored: None,
        journal_identical: passed,
        mismatches: Vec::new(),
        export_entries: Some(1),
        error: (!passed).then(|| "simulated failure".to_owned()),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ControlRequest` JSON round-trips losslessly across operator variants,
    /// and `parse_source` accepts exactly 64 hex chars and rejects malformed input.
    #[test]
    fn host_control_request_roundtrip_and_parse_source(
        world in "[a-z0-9_-]{1,12}",
        actor in "[a-z]{1,8}",
        pinned in any::<bool>(),
        disk_limit in prop::option::of(1u64..1_000_000),
        key_bytes in any::<[u8; 32]>(),
        bad_source in "[g-z]{1,20}",
    ) {
        let requests = vec![
            ControlRequest::List,
            ControlRequest::Inspect { world: world.clone() },
            ControlRequest::Start { world: world.clone(), actor: actor.clone() },
            ControlRequest::Stop { world: world.clone(), actor: actor.clone() },
            ControlRequest::Archive { world: world.clone(), actor: actor.clone() },
            ControlRequest::Restore { world: world.clone(), actor: actor.clone() },
            ControlRequest::SetPinned { world: world.clone(), pinned },
            ControlRequest::SetWake { world: world.clone(), wake: WakeMode::Operator },
            ControlRequest::SetDiskLimit { world: world.clone(), bytes: disk_limit },
            ControlRequest::MigrateOut {
                world: world.clone(),
                path: PathBuf::from("/tmp/out.export"),
                actor: actor.clone(),
            },
            ControlRequest::AbortMigration { world, actor },
        ];

        for req in requests {
            let encoded = serde_json::to_string(&req)
                .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
            let decoded: ControlRequest = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
            prop_assert_eq!(decoded, req);
        }

        let hex_key = id_worlds::world_session::encode_hex(&key_bytes);
        let parsed = parse_source(&hex_key)
            .map_err(|err| TestCaseError::fail(format!("parse_source failed: {err}")))?;
        prop_assert_eq!(parsed, key_bytes);
        prop_assert!(parse_source(&bad_source).is_err());
    }

    /// `plan_drills` partitions all live worlds across `run_now`, `deferred`,
    /// and `upcoming` without duplicates, enforces `max_per_run`, and flags
    /// never-drilled worlds as `DueReason::NeverDrilled`.
    #[test]
    fn host_drill_schedule_partition_and_cap_invariants(
        world_count in 1usize..7,
        max_per_run in prop::option::of(1usize..4),
        interval_secs in 60u64..86_400,
        retry_secs in 10u64..3_600,
        now_secs in 100_000u64..200_000,
        passed_first in any::<bool>(),
    ) {
        let worlds: Vec<String> = (0..world_count).map(|i| format!("w-{i}")).collect();
        let records = vec![drill_record("w-0", now_secs.saturating_sub(10), passed_first)];
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: interval_secs.saturating_mul(2),
            max_per_run,
        };

        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.now_secs, now_secs);

        if let Some(cap) = max_per_run {
            prop_assert!(plan.run_now.len() <= cap);
        }

        let mut seen: BTreeSet<String> = BTreeSet::new();
        for item in plan
            .run_now
            .iter()
            .chain(plan.deferred.iter())
            .chain(plan.upcoming.iter())
        {
            prop_assert!(seen.insert(item.world.clone()));
            if item.world != "w-0" {
                prop_assert_eq!(item.reason, DueReason::NeverDrilled);
            }
        }
        let expected_set: BTreeSet<String> = worlds.into_iter().collect();
        prop_assert_eq!(seen, expected_set);

        if plan.run_now.is_empty() && plan.deferred.is_empty() {
            if let Some(next_at) = plan.next_run_at_secs() {
                prop_assert!(next_at >= now_secs);
            }
        }
    }

    /// `HostedOpener` delegates `exists`/`list` cleanly over its storage opener
    /// and exposes the bound `HostLifecycle` root without panicking.
    #[test]
    fn host_opener_delegates_storage_queries(
        world_names in prop::collection::btree_set("[a-z]{2,8}", 0..6),
        probe in "[a-z]{2,8}",
    ) {
        let root = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
        let host = Arc::new(
            HostLifecycle::open(root.path())
                .map_err(|err| TestCaseError::fail(format!("HostLifecycle::open failed: {err}")))?,
        );
        // HostedOpener::exists/list are catalog-scoped (host_opener.rs):
        // a name counts only when the host catalog holds a matching record
        // for the storage partition. Register every stub world first.
        for name in &world_names {
            host.admit_create(name)
                .map_err(|err| TestCaseError::fail(format!("admit_create failed: {err}")))?;
        }
        let storage = StubOpener {
            known: world_names.clone(),
        };
        let hosted = HostedOpener::new(storage, Arc::clone(&host));

        prop_assert_eq!(hosted.exists(&probe), world_names.contains(&probe));
        let listed: BTreeSet<String> = hosted.list().into_iter().collect();
        prop_assert_eq!(listed, world_names);
        prop_assert_eq!(hosted.host().root(), root.path());
    }
}
