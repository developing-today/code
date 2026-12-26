//! Cross-module property-based tests for `host_drill`, `host_snapshots`,
//! and `session_host` (`Refs #20785`).
//!
//! Covers `WorldTombstone` head coverage, persistence, and `drill_freshness`,
//! `host_snapshots` file naming, policy validation, due boundaries, and
//! pruning plans, and `SessionHost::read_artifacts` over `WorldHub`.

use std::path::PathBuf;
use std::sync::Arc;

use id_sync::host::{Availability, SessionHost};
use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, WorldTombstone, append_world_tombstone, drill_freshness,
    read_drill_records, read_world_tombstones, tombstone_for, tombstone_refusal,
};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_set_name, prune_plan,
    replaces_previous, set_file_name,
};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;
use tempfile::TempDir;

struct StaticOpener {
    service: WorldService,
}

impl WorldOpener for StaticOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        let svc = self.service.clone();
        Box::pin(async move { Ok(Some(svc)) })
    }

    fn exists(&self, _name: &str) -> bool {
        true
    }

    fn list(&self) -> Vec<String> {
        vec!["default".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }
}

proptest! {
    #[test]
    fn host_drill_tombstone_coverage_and_persistence_roundtrip(
        world in "[a-z][a-z0-9-]{2,16}",
        at_secs in 1_000_u64..1_000_000_u64,
        journal_head in 1_u64..500_u64,
        probe_head in 0_u64..1_000_u64,
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head,
            journal_digest: "a".repeat(64),
        };
        prop_assert_eq!(tomb.covers_export_head(probe_head), probe_head <= journal_head);

        append_world_tombstone(dir.path(), &tomb)
            .map_err(|e| TestCaseError::fail(format!("append_world_tombstone failed: {e}")))?;
        let records = read_drill_records(dir.path())
            .map_err(|e| TestCaseError::fail(format!("read_drill_records failed: {e}")))?;
        prop_assert_eq!(tombstone_for(&records, &world), Some(tomb.clone()));
        let tombs = read_world_tombstones(dir.path())
            .map_err(|e| TestCaseError::fail(format!("read_world_tombstones failed: {e}")))?;
        prop_assert_eq!(tombs, vec![tomb.clone()]);

        let refusal = tombstone_refusal(dir.path(), &world, probe_head)
            .map_err(|e| TestCaseError::fail(format!("tombstone_refusal failed: {e}")))?;
        if probe_head <= journal_head {
            prop_assert_eq!(refusal, Some(tomb));
        } else {
            prop_assert_eq!(refusal, None);
        }

        let fresh = drill_freshness(
            &records,
            &world,
            at_secs.saturating_add(100),
            DEFAULT_DRILL_MAX_AGE_SECS,
        );
        prop_assert!(fresh.deleted);
        prop_assert_eq!(fresh.tombstone_at_secs, Some(at_secs));
    }

    #[test]
    fn host_snapshots_set_file_name_roundtrip_and_invalid_rejection(
        at_secs in 0_u64..10_000_000_000_u64,
        entries in 0_u64..1_000_000_u64,
        garbage in "[a-z]{3,12}\\.txt",
    ) {
        let name = set_file_name(at_secs, entries);
        prop_assert_eq!(parse_set_name(&name), Some((at_secs, entries)));
        prop_assert_eq!(parse_set_name(&garbage), None);
    }

    #[test]
    fn host_snapshots_policy_validation_and_due_boundary(
        extra_interval in 0_u64..86_400_u64,
        keep in 1_usize..32_usize,
        last_at in 1_000_u64..1_000_000_u64,
    ) {
        prop_assert!(!SnapshotPolicy::OFF.is_on());
        SnapshotPolicy::OFF
            .validate()
            .map_err(|e| TestCaseError::fail(format!("OFF validate failed: {e}")))?;

        let every_secs = MIN_SNAPSHOT_INTERVAL_SECS.saturating_add(extra_interval);
        let policy = SnapshotPolicy {
            every_secs,
            keep: u32::try_from(keep)
                .map_err(|e| TestCaseError::fail(format!("snapshot keep {keep} out of range: {e}")))?,
            max_age_secs: Some(every_secs.saturating_mul(10)),
        };
        prop_assert!(policy.is_on());
        policy
            .validate()
            .map_err(|e| TestCaseError::fail(format!("policy validate failed: {e}")))?;

        let last = SnapshotSet {
            world: "w".to_owned(),
            path: PathBuf::from("last.idexport"),
            at_secs: last_at,
            entries: 1,
            bytes: 16,
        };
        prop_assert!(!is_due(&policy, Some(&last), last_at.saturating_add(every_secs - 1)));
        prop_assert!(is_due(&policy, Some(&last), last_at.saturating_add(every_secs)));
        prop_assert!(is_due(&policy, None, last_at));
    }

    #[test]
    fn host_snapshots_prune_plan_respects_keep_and_replaces_previous(
        count in 1_usize..12_usize,
        keep in 1_usize..8_usize,
        head_a in 1_u64..100_u64,
        head_b in 1_u64..100_u64,
    ) {
        let policy = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep: u32::try_from(keep)
                .map_err(|e| TestCaseError::fail(format!("snapshot keep {keep} out of range: {e}")))?,
            max_age_secs: None,
        };
        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| SnapshotSet {
                world: "w".to_owned(),
                path: PathBuf::from(format!("s{i}.idexport")),
                at_secs: 1_000 + (i as u64) * 100,
                entries: (i as u64) + 1,
                bytes: 32,
            })
            .collect();
        let now_secs = 1_000 + (count as u64) * 100 + 50;
        let to_prune = prune_plan(&sets, &policy, now_secs);
        let expected_pruned = count.saturating_sub(keep);
        prop_assert_eq!(to_prune.len(), expected_pruned);
        for (idx, pruned) in to_prune.iter().enumerate() {
            prop_assert_eq!(pruned.at_secs, sets[idx].at_secs);
        }

        prop_assert!(replaces_previous(head_a, Some("digest-x"), head_a, "digest-x"));
        if head_a != head_b {
            prop_assert!(!replaces_previous(head_a, Some("digest-x"), head_b, "digest-x"));
        }
    }

    #[test]
    fn session_host_read_artifacts_returns_empty_available_on_fresh_hub(
        account in "[a-z][a-z0-9-]{2,16}",
        after in 0_u64..1_000_u64,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let outcome = rt.block_on(async {
            let core = WorldCore::new("session-host-test-world", WorldLimits::default())
                .map_err(|e| format!("WorldCore::new failed: {e}"))?;
            let world = WorldHandle::spawn(core);
            let opener = Arc::new(StaticOpener {
                service: WorldService::new(world, Some("admin".to_owned())),
            });
            let hub = WorldHub::new(
                opener,
                Some("admin".to_owned()),
                "default",
                HubLimits::default(),
            );
            hub.read_artifacts(account, after)
                .await
                .map_err(|e| format!("read_artifacts failed: {e}"))
        });

        let avail = outcome.map_err(TestCaseError::fail)?;
        match avail {
            Availability::Available(artifacts) => prop_assert!(artifacts.is_empty()),
            Availability::Busy => return Err(TestCaseError::fail("fresh hub unexpectedly busy")),
        }
    }
}
