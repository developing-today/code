//! Property-based tests for `id_worlds::host_drill` replay fingerprints,
//! deletion tombstones, and drill freshness evaluation (`src/host_drill.rs`,
//! Refs #20785).

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DeletionTombstone, DrillFreshness, DrillOutcome, DrillRecord,
    DrillRecordKind, ReplayFingerprint, WorldTombstone, drill_freshness, tombstone_for,
};
use proptest::prelude::*;

fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of("[a-f0-9]{8,16}".prop_map(String::from)),
        prop::option::of("[a-z0-9 _-]{1,24}".prop_map(String::from)),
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

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}".prop_map(String::from)
}

fn make_drill_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "compare".to_owned(),
        source: None,
        restored: None,
        journal_identical: outcome == DrillOutcome::Pass,
        mismatches: Vec::new(),
        export_entries: Some(1),
        error: if outcome == DrillOutcome::Fail {
            Some("mismatch".to_owned())
        } else {
            None
        },
    }
}

proptest! {
    #[test]
    fn replay_fingerprint_diff_is_reflexive_symmetric_and_sorted(
        a in arb_fingerprint(),
        b in arb_fingerprint(),
    ) {
        prop_assert!(a.diff(&a).is_empty());
        let ab = a.diff(&b);
        let ba = b.diff(&a);
        prop_assert_eq!(ab.clone(), ba);
        prop_assert_eq!(ab.is_empty(), a == b);

        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let json = match serde_json::to_string(&a) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ReplayFingerprint = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn world_tombstone_covers_export_head_at_or_below_deletion_head(
        world in arb_world_name(),
        at_secs in any::<u64>(),
        journal_head in any::<u64>(),
        export_head in any::<u64>(),
    ) {
        let tombstone = WorldTombstone {
            world,
            at_secs,
            journal_head,
            journal_digest: "0".repeat(64),
        };
        prop_assert_eq!(
            tombstone.covers_export_head(export_head),
            export_head <= journal_head
        );
    }

    #[test]
    fn tombstone_for_selects_newest_timestamp_and_ignores_other_worlds(
        world in arb_world_name(),
        other_world in arb_world_name(),
        t1 in 0u64..=10_000_000u64,
        t2 in 0u64..=10_000_000u64,
        head1 in any::<u64>(),
        head2 in any::<u64>(),
    ) {
        prop_assume!(world != other_world);
        prop_assume!(t1 != t2);

        let wt1 = WorldTombstone {
            world: world.clone(),
            at_secs: t1,
            journal_head: head1,
            journal_digest: "a".repeat(64),
        };
        let wt2 = WorldTombstone {
            world: world.clone(),
            at_secs: t2,
            journal_head: head2,
            journal_digest: "b".repeat(64),
        };
        let other = WorldTombstone {
            world: other_world,
            at_secs: t1.max(t2).saturating_add(100),
            journal_head: 999,
            journal_digest: "c".repeat(64),
        };

        let rec1 = DrillRecord::deletion_tombstone(&wt1);
        prop_assert_eq!(rec1.kind, DrillRecordKind::Tombstone);
        prop_assert_eq!(
            rec1.tombstone,
            Some(DeletionTombstone {
                journal_head: head1,
                journal_digest: "a".repeat(64),
            })
        );

        let rec2 = DrillRecord::deletion_tombstone(&wt2);
        let rec_other = DrillRecord::deletion_tombstone(&other);

        let json = match serde_json::to_string(&rec1) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("record serialize failed: {err}"))),
        };
        let decoded: DrillRecord = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("record deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, rec1.clone());

        let expected = if t1 > t2 { wt1 } else { wt2 };
        let forward = tombstone_for(&[rec1.clone(), rec_other.clone(), rec2.clone()], &world);
        let reverse = tombstone_for(&[rec2, rec_other, rec1], &world);
        prop_assert_eq!(forward, Some(expected.clone()));
        prop_assert_eq!(reverse, Some(expected));
    }

    #[test]
    fn drill_freshness_respects_window_future_exclusion_and_tombstones(
        world in arb_world_name(),
        now_secs in 10_000u64..=10_000_000u64,
        max_age_secs in 1u64..=DEFAULT_DRILL_MAX_AGE_SECS,
        pass_age in 0u64..=2 * DEFAULT_DRILL_MAX_AGE_SECS,
        future_delta in 1u64..=10_000u64,
        include_tombstone in any::<bool>(),
    ) {
        let pass_at = now_secs.saturating_sub(pass_age);
        let fail_at = now_secs;
        let future_pass_at = now_secs.saturating_add(future_delta);

        let mut records = vec![
            make_drill_record(&world, pass_at, DrillOutcome::Pass),
            make_drill_record(&world, fail_at, DrillOutcome::Fail),
            make_drill_record(&world, future_pass_at, DrillOutcome::Pass),
        ];
        if include_tombstone {
            records.push(DrillRecord::deletion_tombstone(&WorldTombstone {
                world: world.clone(),
                at_secs: now_secs,
                journal_head: 10,
                journal_digest: "d".repeat(64),
            }));
        }

        let freshness = drill_freshness(&records, &world, now_secs, max_age_secs);
        prop_assert_eq!(freshness.world.as_str(), world.as_str());
        prop_assert_eq!(freshness.last_pass_at_secs, Some(pass_at));
        prop_assert_eq!(freshness.last_attempt_at_secs, Some(fail_at));
        prop_assert_eq!(freshness.last_attempt_outcome, Some(DrillOutcome::Fail));
        prop_assert_eq!(freshness.fresh, now_secs.saturating_sub(pass_at) <= max_age_secs);
        prop_assert_eq!(freshness.deleted, include_tombstone);
        prop_assert_eq!(
            freshness.tombstone_at_secs,
            if include_tombstone { Some(now_secs) } else { None }
        );
        prop_assert_eq!(DEFAULT_DRILL_MAX_AGE_SECS, 7 * 24 * 60 * 60);

        let json = match serde_json::to_string(&freshness) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("freshness serialize failed: {err}"))),
        };
        let decoded: DrillFreshness = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("freshness deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, freshness);
    }
}
