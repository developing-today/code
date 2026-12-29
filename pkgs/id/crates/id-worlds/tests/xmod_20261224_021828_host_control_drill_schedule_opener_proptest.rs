//! Cross-module property-based tests for `host_control`, `host_drill_schedule`,
//! and `host_opener` (`id-worlds` audit run `20261224-021828`).

use id_worlds::host::HostLifecycle;
use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::host_opener::HostedOpener;
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use proptest::prelude::*;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
struct DummyOpener;

impl WorldOpener for DummyOpener {
    fn open(&self, _name: &str, _create: bool) -> OpenFuture {
        Box::pin(async { Err(anyhow::anyhow!("dummy opener")) })
    }
    fn exists(&self, _name: &str) -> bool {
        false
    }
    fn list(&self) -> Vec<String> {
        Vec::new()
    }
    fn durable(&self) -> bool {
        false
    }
}

proptest! {
    /// `host_control::socket_path` appends `CONTROL_SOCKET_NAME` ("host.sock")
    /// to any root directory, and `ControlRequest`/`ControlResponse` round-trip JSON.
    #[test]
    fn host_control_socket_path_and_json_roundtrip(
        root_seg in "[a-z][a-z0-9_-]{1,16}",
        world in "[a-z][a-z0-9-]{2,16}",
        ok in any::<bool>(),
    ) {
        let p = socket_path(Path::new(&root_seg));
        prop_assert_eq!(
            p.file_name().and_then(|s| s.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
        prop_assert_eq!(CONTROL_SOCKET_NAME, "host.sock");

        let req = ControlRequest::Inspect { world: world.clone() };
        let Ok(req_json) = serde_json::to_string(&req) else {
            return Err(TestCaseError::fail("ControlRequest serialize failed"));
        };
        let Ok(req_back) = serde_json::from_str::<ControlRequest>(&req_json) else {
            return Err(TestCaseError::fail("ControlRequest deserialize failed"));
        };
        match req_back {
            ControlRequest::Inspect { world: got } => prop_assert_eq!(got, world),
            _ => return Err(TestCaseError::fail("expected Inspect variant")),
        }

        let resp = ControlResponse {
            ok,
            error: (!ok).then(|| "refused".to_owned()),
            body: None,
        };
        let Ok(resp_json) = serde_json::to_string(&resp) else {
            return Err(TestCaseError::fail("ControlResponse serialize failed"));
        };
        let Ok(resp_back) = serde_json::from_str::<ControlResponse>(&resp_json) else {
            return Err(TestCaseError::fail("ControlResponse deserialize failed"));
        };
        prop_assert_eq!(resp_back.ok, ok);
    }

    /// `host_control::parse_source` parses valid 64-char hex keys and rejects
    /// invalid lengths or non-hex strings.
    #[test]
    fn host_control_parse_source_valid_and_invalid(
        bytes in any::<[u8; 32]>(),
        bad_len in 0usize..63,
    ) {
        let mut hex = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        let Ok(parsed) = parse_source(&hex) else {
            return Err(TestCaseError::fail("valid 64-hex source should parse"));
        };
        prop_assert_eq!(parsed, bytes);

        let short = "a".repeat(bad_len);
        prop_assert!(parse_source(&short).is_err());
        prop_assert!(parse_source(&"z".repeat(64)).is_err());
    }

    /// `host_drill_schedule::plan_drills` deduplicates world names, orders
    /// never-drilled worlds as due now (`DueReason::NeverDrilled`), and enforces `max_per_run`.
    #[test]
    fn host_drill_schedule_dedup_and_max_per_run_cap(
        mut worlds in prop::collection::vec("[a-z][a-z0-9]{2,8}", 1..10),
        max_per_run in 1usize..5,
        now_secs in 10_000u64..10_000_000,
    ) {
        let mut unique = worlds.clone();
        unique.sort();
        unique.dedup();
        // Add a duplicate to test deduplication
        if let Some(first) = worlds.first().cloned() {
            worlds.push(first);
        }

        let cadence = DrillCadence {
            interval_secs: 3600,
            retry_after_failure_secs: 600,
            alarm_max_age_secs: 7200,
            max_per_run: Some(max_per_run),
        };
        let plan = plan_drills(&[], &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.now_secs, now_secs);
        prop_assert!(plan.run_now.len() <= max_per_run);
        prop_assert_eq!(plan.run_now.len() + plan.deferred.len(), unique.len());
        prop_assert!(plan.upcoming.is_empty());
        prop_assert!(plan.deleted.is_empty());
        for d in plan.run_now.iter().chain(plan.deferred.iter()) {
            prop_assert_eq!(d.reason, DueReason::NeverDrilled);
            prop_assert!(d.due_at_secs <= now_secs);
        }
    }

    /// `host_drill_schedule::plan_drills` with `max_per_run: None` schedules
    /// all never-drilled worlds in `run_now` and leaves `deferred` empty.
    #[test]
    fn host_drill_schedule_unbounded_runs_all_due(
        worlds in prop::collection::vec("[a-z][a-z0-9]{2,8}", 0..8),
        now_secs in 1_000u64..1_000_000,
    ) {
        let mut unique = worlds.clone();
        unique.sort();
        unique.dedup();

        let cadence = DrillCadence {
            interval_secs: 3600,
            retry_after_failure_secs: 300,
            alarm_max_age_secs: 7200,
            max_per_run: None,
        };
        let plan = plan_drills(&[], &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.run_now.len(), unique.len());
        prop_assert!(plan.deferred.is_empty());
        if unique.is_empty() {
            prop_assert_eq!(plan.next_run_at_secs(), None);
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }
    }

    /// `host_opener::HostedOpener` preserves its host lifecycle and storage
    /// opener references cleanly across construction and replica configuration.
    #[test]
    fn host_opener_construction_and_accessors(
        attach_replica in any::<bool>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(host) = HostLifecycle::open(dir.path()) else {
            return Err(TestCaseError::fail("HostLifecycle::open failed"));
        };
        let host_arc = Arc::new(host);
        let mut opener = HostedOpener::new(DummyOpener, Arc::clone(&host_arc));
        if attach_replica {
            opener = opener.with_member_read_replica_opener(Arc::new(DummyOpener));
        }
        prop_assert!(Arc::ptr_eq(opener.host(), &host_arc));
        let dbg_str = format!("{opener:?}");
        prop_assert!(dbg_str.contains("HostedOpener"));
    }
}
