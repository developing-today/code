//! Cross-module property-based tests for `host_drill_schedule`, `host_drill`,
//! and `host_control` (`id-worlds` audit batch `20261223-193308`).

use std::collections::BTreeSet;

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint,
    WorldTombstone, drill_freshness,
};
use id_worlds::host_drill_schedule::{DrillCadence, plan_drills};
use proptest::prelude::*;

fn make_drill_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "complete".to_owned(),
        source: None,
        restored: None,
        journal_identical: outcome == DrillOutcome::Pass,
        mismatches: Vec::new(),
        export_entries: Some(1),
        error: if outcome == DrillOutcome::Fail {
            Some("synthetic failure".to_owned())
        } else {
            None
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `plan_drills` deduplicates worlds, is invariant to the input ordering of
    /// `worlds`, and partitions every unique world into exactly one of
    /// `run_now`, `deferred`, `upcoming`, or `deleted`.
    #[test]
    fn drill_plan_order_invariance_and_deduplication(
        world_indices in prop::collection::vec(0_u8..=7, 1..=12),
        pass_offsets in prop::collection::vec(0_u64..=500_000, 1..=8),
        now_secs in 1_000_000_u64..=2_000_000,
    ) {
        let worlds: Vec<String> = world_indices.iter().map(|i| format!("w-{i}")).collect();
        let mut reversed = worlds.clone();
        reversed.reverse();

        let records: Vec<DrillRecord> = pass_offsets
            .iter()
            .enumerate()
            .map(|(i, offset)| {
                let w = format!("w-{i}");
                make_drill_record(&w, now_secs.saturating_sub(*offset), DrillOutcome::Pass)
            })
            .collect();

        let cadence = DrillCadence::default();
        let plan_a = plan_drills(&records, &worlds, now_secs, &cadence);
        let plan_b = plan_drills(&records, &reversed, now_secs, &cadence);
        prop_assert_eq!(&plan_a, &plan_b);

        let expected_unique: BTreeSet<String> = worlds.into_iter().collect();
        let mut seen = BTreeSet::new();
        for d in plan_a
            .run_now
            .iter()
            .chain(plan_a.deferred.iter())
            .chain(plan_a.upcoming.iter())
        {
            prop_assert!(seen.insert(d.world.clone()));
        }
        for w in &plan_a.deleted {
            prop_assert!(seen.insert(w.clone()));
        }
        prop_assert_eq!(seen, expected_unique);
    }

    /// `plan_drills` enforces `max_per_run`, places all due items at or before
    /// `now_secs`, places all upcoming items strictly after `now_secs`, orders
    /// alarming worlds before non-alarming worlds, and computes
    /// `next_run_at_secs()` consistently.
    #[test]
    fn drill_plan_cap_and_alarm_priority(
        max_per_run in 0_usize..=5,
        ages in prop::collection::vec((0_u64..=1_000_000, any::<bool>()), 1..=8),
        now_secs in 2_000_000_u64..=3_000_000,
    ) {
        let mut worlds = Vec::new();
        let mut records = Vec::new();
        for (i, (age, is_pass)) in ages.iter().enumerate() {
            let name = format!("world-{i:02}");
            worlds.push(name.clone());
            let outcome = if *is_pass {
                DrillOutcome::Pass
            } else {
                DrillOutcome::Fail
            };
            records.push(make_drill_record(
                &name,
                now_secs.saturating_sub(*age),
                outcome,
            ));
        }

        let cadence = DrillCadence {
            max_per_run: Some(max_per_run),
            ..DrillCadence::default()
        };
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert!(plan.run_now.len() <= max_per_run);

        for item in plan.run_now.iter().chain(plan.deferred.iter()) {
            prop_assert!(item.due_at_secs <= now_secs);
        }
        for item in &plan.upcoming {
            prop_assert!(item.due_at_secs > now_secs);
        }

        let all_due: Vec<_> = plan.run_now.iter().chain(plan.deferred.iter()).collect();
        let mut seen_non_alarm = false;
        for item in &all_due {
            if !item.alarm {
                seen_non_alarm = true;
            } else {
                prop_assert!(!seen_non_alarm);
            }
        }

        if all_due.is_empty() {
            prop_assert_eq!(
                plan.next_run_at_secs(),
                plan.upcoming.first().map(|d| d.due_at_secs)
            );
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }
    }

    /// A deletion tombstone at or before `now_secs` marks the world deleted in
    /// `drill_freshness`, excludes it from runnable/upcoming drills in
    /// `plan_drills`, and covers export heads iff `export_head <= journal_head`.
    #[test]
    fn tombstone_excludes_from_schedule_and_covers_head(
        tomb_at in 100_u64..=10_000,
        delta_now in 0_u64..=10_000,
        journal_head in 0_u64..=500,
        probe_head in 0_u64..=600,
    ) {
        let now_secs = tomb_at.saturating_add(delta_now);
        let tomb = WorldTombstone {
            world: "w-tomb".to_owned(),
            at_secs: tomb_at,
            journal_head,
            journal_digest: "aa".repeat(32),
        };
        prop_assert_eq!(tomb.covers_export_head(probe_head), probe_head <= journal_head);

        let rec = DrillRecord::deletion_tombstone(&tomb);
        let freshness = drill_freshness(
            &[rec.clone()],
            "w-tomb",
            now_secs,
            DEFAULT_DRILL_MAX_AGE_SECS,
        );
        prop_assert!(freshness.deleted);
        prop_assert_eq!(freshness.tombstone_at_secs, Some(tomb_at));

        let plan = plan_drills(
            &[rec],
            &["w-tomb".to_owned()],
            now_secs,
            &DrillCadence::default(),
        );
        prop_assert_eq!(&plan.deleted, &vec!["w-tomb".to_owned()]);
        prop_assert!(plan.run_now.is_empty());
        prop_assert!(plan.deferred.is_empty());
        prop_assert!(plan.upcoming.is_empty());
        prop_assert_eq!(plan.next_run_at_secs(), None);
    }

    /// `ReplayFingerprint::diff` is reflexive (empty on identical values),
    /// symmetric in mismatch count, and empty iff the two fingerprints are
    /// structurally equal.
    #[test]
    fn replay_fingerprint_diff_symmetry_and_identity(
        seq_a in 0_u64..=100,
        seq_b in 0_u64..=100,
        entries_a in 0_u64..=100,
        entries_b in 0_u64..=100,
        inputs_a in 0_u64..=100,
        inputs_b in 0_u64..=100,
        mod_a in prop::option::of("[a-f0-9]{4}"),
        mod_b in prop::option::of("[a-f0-9]{4}"),
        err_a in prop::option::of("[a-z]{3}"),
        err_b in prop::option::of("[a-z]{3}"),
    ) {
        let a = ReplayFingerprint {
            sequence: seq_a,
            journal_entries: entries_a,
            replayed_inputs: inputs_a,
            module_hash: mod_a,
            program_error: err_a,
        };
        let b = ReplayFingerprint {
            sequence: seq_b,
            journal_entries: entries_b,
            replayed_inputs: inputs_b,
            module_hash: mod_b,
            program_error: err_b,
        };
        prop_assert!(a.diff(&a).is_empty());
        prop_assert_eq!(a.diff(&b).len(), b.diff(&a).len());
        prop_assert_eq!(a.diff(&b).is_empty(), a == b);
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `host_control::parse_source` decodes any 32-byte hex key losslessly and
    /// rejects invalid lengths; `ControlRequest` and `ControlResponse` round-trip
    /// through JSON.
    #[test]
    fn host_control_parse_source_and_json_roundtrip(
        key in prop::array::uniform32(any::<u8>()),
        world in "[a-z0-9_-]{1,16}",
        pinned in any::<bool>(),
        ok in any::<bool>(),
    ) {
        use id_worlds::host_control::{ControlRequest, ControlResponse, parse_source};

        let mut hex = String::with_capacity(64);
        for byte in key {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        let Ok(parsed) = parse_source(&hex) else {
            return Err(TestCaseError::fail("parse_source failed on valid 64-char hex"));
        };
        prop_assert_eq!(parsed, key);
        prop_assert!(parse_source(&hex[..62]).is_err());

        let req = ControlRequest::SetPinned {
            world: world.clone(),
            pinned,
        };
        let Ok(req_json) = serde_json::to_string(&req) else {
            return Err(TestCaseError::fail("failed to serialize ControlRequest"));
        };
        let Ok(req_back) = serde_json::from_str::<ControlRequest>(&req_json) else {
            return Err(TestCaseError::fail("failed to deserialize ControlRequest"));
        };
        prop_assert!(matches!(
            req_back,
            ControlRequest::SetPinned {
                world: ref back_world,
                pinned: back_pinned,
            } if back_world == &world && back_pinned == pinned
        ), "assertion failed");

        let resp = ControlResponse {
            ok,
            error: if ok { None } else { Some("err".to_owned()) },
            body: None,
        };
        let Ok(resp_json) = serde_json::to_string(&resp) else {
            return Err(TestCaseError::fail("failed to serialize ControlResponse"));
        };
        let Ok(resp_back) = serde_json::from_str::<ControlResponse>(&resp_json) else {
            return Err(TestCaseError::fail("failed to deserialize ControlResponse"));
        };
        prop_assert_eq!(resp_back.ok, ok);
    }
}
