//! Cross-module property-based tests for `host_drill`, `host_drill_schedule`, and `host_snapshots`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use id_worlds::host_drill::{
    DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint,
    WorldTombstone, drill_freshness,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_duration_secs,
    parse_set_name, prune_plan, replaces_previous, set_file_name,
};
use proptest::prelude::*;

fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of("[a-f0-9]{8,16}"),
        prop::option::of("[a-z0-9 _-]{1,24}"),
    )
        .prop_map(
            |(sequence, journal_entries, replayed_inputs, module_hash, program_error)| {
                ReplayFingerprint {
                    sequence,
                    journal_entries,
                    replayed_inputs,
                    module_hash,
                    program_error,
                }
            },
        )
}

fn make_drill_record(world: String, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world,
        outcome,
        stage: "verify".to_owned(),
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

fn make_tombstone_record(world: String, at_secs: u64) -> DrillRecord {
    let ts = WorldTombstone {
        world,
        at_secs,
        journal_head: 7,
        journal_digest: "deadbeef".to_owned(),
    };
    let mut rec = DrillRecord::deletion_tombstone(&ts);
    rec.tombstone = Some(DeletionTombstone {
        journal_head: 7,
        journal_digest: "deadbeef".to_owned(),
    });
    rec
}

proptest! {
    #[test]
    fn replay_fingerprint_diff_is_symmetric_sorted_and_reflexive(
        a in arb_fingerprint(),
        b in arb_fingerprint(),
    ) {
        prop_assert!(a.diff(&a).is_empty());
        let ab = a.diff(&b);
        let ba = b.diff(&a);
        prop_assert_eq!(&ab, &ba);
        let mut sorted = ab.clone();
        sorted.sort();
        prop_assert_eq!(&ab, &sorted);
        prop_assert_eq!(ab.is_empty(), a == b);
    }

    #[test]
    fn drill_freshness_ignores_future_attempts_and_plan_partitions_worlds(
        now_secs in 1_000_u64..=10_000_000_u64,
        max_age_secs in 60_u64..=1_000_000_u64,
        interval_secs in 60_u64..=500_000_u64,
        retry_secs in 60_u64..=50_000_u64,
        max_per_run in prop::option::of(0_usize..=5_usize),
        world_suffixes in prop::collection::vec("[a-z]{2,6}", 1..=8),
        pass_offset in 0_u64..=2_000_000_u64,
        future_offset in 1_u64..=50_000_u64,
    ) {
        let worlds: Vec<String> = world_suffixes
            .iter()
            .map(|s| format!("w-{s}"))
            .collect();
        let unique_worlds: BTreeSet<String> = worlds.iter().cloned().collect();
        let first_world = worlds[0].clone();
        let tombstoned_world = if worlds.len() > 1 {
            Some(worlds[1].clone())
        } else {
            None
        };

        let mut records = Vec::new();
        // Future-dated pass must not prove freshness at `now_secs`.
        records.push(make_drill_record(
            first_world.clone(),
            now_secs.saturating_add(future_offset),
            DrillOutcome::Pass,
        ));
        let fresh_before = drill_freshness(&records, &first_world, now_secs, max_age_secs);
        prop_assert!(!fresh_before.fresh);
        prop_assert_eq!(fresh_before.last_pass_at_secs, None);
        prop_assert_eq!(fresh_before.last_attempt_at_secs, None);

        // Add a past pass and check exact freshness boundary.
        let past_pass = now_secs.saturating_sub(pass_offset);
        records.push(make_drill_record(
            first_world.clone(),
            past_pass,
            DrillOutcome::Pass,
        ));
        let fresh_after = drill_freshness(&records, &first_world, now_secs, max_age_secs);
        prop_assert_eq!(fresh_after.last_pass_at_secs, Some(past_pass));
        prop_assert_eq!(
            fresh_after.fresh,
            now_secs.saturating_sub(past_pass) <= max_age_secs
        );

        if let Some(ref dead) = tombstoned_world {
            if dead != &first_world {
                records.push(make_tombstone_record(dead.clone(), now_secs));
            }
        }

        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: max_age_secs,
            max_per_run,
        };
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        // Partition invariant across run_now, deferred, upcoming, deleted.
        let total = plan.run_now.len()
            + plan.deferred.len()
            + plan.upcoming.len()
            + plan.deleted.len();
        prop_assert_eq!(total, unique_worlds.len());
        prop_assert_eq!(
            plan.total_active_worlds(),
            plan.run_now.len() + plan.deferred.len() + plan.upcoming.len()
        );
        prop_assert_eq!(plan.due_count(), plan.run_now.len() + plan.deferred.len());
        if let Some(cap) = max_per_run {
            prop_assert!(plan.run_now.len() <= cap);
        }

        // Alarms are prioritized before non-alarms in run_now + deferred.
        let combined_due: Vec<_> = plan.run_now.iter().chain(plan.deferred.iter()).collect();
        let mut saw_non_alarm = false;
        for d in &combined_due {
            prop_assert!(d.due_at_secs <= now_secs);
            if !d.alarm {
                saw_non_alarm = true;
            } else {
                prop_assert!(!saw_non_alarm);
            }
            if matches!(d.reason, DueReason::NeverDrilled) {
                prop_assert_eq!(d.due_at_secs, now_secs);
            }
        }
        for u in &plan.upcoming {
            prop_assert!(u.due_at_secs > now_secs);
        }
    }

    #[test]
    fn snapshot_naming_prune_and_duration_invariants(
        at_secs in 1_000_u64..=10_000_000_u64,
        entries in 0_u64..=1_000_000_u64,
        keep in 1_u32..=6_u32,
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=86_400_u64,
        max_age in prop::option::of(60_u64..=500_000_u64),
        count in 1_usize..=10_usize,
        duration_val in 1_u64..=10_000_u64,
        unit_idx in 0_usize..=4_usize,
    ) {
        let name = set_file_name(at_secs, entries);
        prop_assert_eq!(parse_set_name(&name), Some((at_secs, entries)));
        prop_assert_eq!(parse_set_name("not-a-snapshot.txt"), None);

        prop_assert!(replaces_previous(entries, Some("abc"), entries, "abc"));
        prop_assert!(!replaces_previous(entries, Some("abc"), entries, "def"));
        prop_assert!(!replaces_previous(entries, Some("abc"), entries.saturating_add(1), "abc"));

        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| SnapshotSet {
                world: "alpha".to_owned(),
                path: PathBuf::from(format!("/tmp/snap-{i}.idexport")),
                at_secs: at_secs.saturating_add((i as u64) * 120),
                entries: entries.saturating_add(i as u64),
                bytes: 512,
            })
            .collect();
        let newest = &sets[sets.len() - 1];
        let now_secs = newest.at_secs.saturating_add(every_secs);

        // OFF policy never marks due and never prunes.
        prop_assert!(!is_due(&SnapshotPolicy::OFF, Some(newest), now_secs));
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());

        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: max_age,
        };
        prop_assert!(policy.validate().is_ok());
        prop_assert!(is_due(&policy, None, now_secs));
        prop_assert!(is_due(&policy, Some(newest), now_secs));

        let pruned = prune_plan(&sets, &policy, now_secs);
        // The newest snapshot set is strictly never pruned.
        prop_assert!(!pruned.iter().any(|s| s.path == newest.path));
        prop_assert!(pruned.len() < sets.len());

        let (suffix, scale) = match unit_idx {
            0 => ("", 1_u64),
            1 => ("s", 1_u64),
            2 => ("m", 60_u64),
            3 => ("h", 3_600_u64),
            _ => ("d", 86_400_u64),
        };
        let text = format!("{duration_val}{suffix}");
        let parsed = parse_duration_secs(&text);
        prop_assert_eq!(parsed.ok(), Some(duration_val * scale));
        prop_assert!(parse_duration_secs("10w").is_err());
    }
}
