//! Property-based invariants for `host_drill`
//! (audited run `20261225-014211`, `Refs #20785`).

use id_worlds::host_drill::{
    DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint, WorldTombstone,
    append_world_tombstone, drill_freshness, read_world_tombstones, tombstone_for,
    tombstone_refusal,
};
use proptest::prelude::*;

fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        proptest::option::of("[a-f0-9]{8,16}"),
        proptest::option::of("[a-z0-9 _:-]{1,24}"),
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

fn arb_outcome() -> impl Strategy<Value = DrillOutcome> {
    prop_oneof![Just(DrillOutcome::Pass), Just(DrillOutcome::Fail)]
}

fn make_drill_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "verify".to_owned(),
        source: None,
        restored: None,
        journal_identical: outcome == DrillOutcome::Pass,
        mismatches: Vec::new(),
        export_entries: Some(1),
        error: None,
    }
}

proptest! {
    /// `ReplayFingerprint::diff` is reflexive (`a.diff(&a)` is empty),
    /// agrees with equality, and produces symmetric diff counts.
    #[test]
    fn replay_fingerprint_diff_is_reflexive_and_symmetric(
        a in arb_fingerprint(),
        b in arb_fingerprint(),
    ) {
        prop_assert!(a.diff(&a).is_empty());
        prop_assert!(b.diff(&b).is_empty());
        let ab = a.diff(&b);
        let ba = b.diff(&a);
        prop_assert_eq!(ab.is_empty(), a == b);
        prop_assert_eq!(ab.len(), ba.len());
    }

    /// `WorldTombstone::covers_export_head` is exact (`export_head <=
    /// journal_head`), and `DrillRecord::deletion_tombstone` round-trips
    /// through JSON and `tombstone_for`.
    #[test]
    fn world_tombstone_coverage_and_record_roundtrip(
        world in "[a-z0-9_-]{1,16}",
        at_secs in any::<u64>(),
        journal_head in any::<u64>(),
        export_head in any::<u64>(),
        digest in "[a-f0-9]{16,32}",
    ) {
        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head,
            journal_digest: digest,
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), export_head <= journal_head);

        let rec = DrillRecord::deletion_tombstone(&tomb);
        let encoded = serde_json::to_string(&rec)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: DrillRecord = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(&decoded, &rec);
        prop_assert_eq!(tombstone_for(&[decoded], &world), Some(tomb));
    }

    /// `drill_freshness` is permutation-invariant across record ordering,
    /// ignores future-dated attempts (`at_secs > now_secs`), respects the
    /// exact `max_age_secs` boundary, and marks deleted worlds authoritatively.
    #[test]
    fn drill_freshness_permutation_and_window_invariants(
        events in prop::collection::vec((0_u64..10_000_u64, arb_outcome()), 0..24),
        now_secs in 1_000_u64..8_000_u64,
        max_age_secs in 0_u64..2_000_u64,
        include_tombstone in any::<bool>(),
        tomb_at in 0_u64..10_000_u64,
    ) {
        let mut records: Vec<DrillRecord> = events
            .into_iter()
            .map(|(at_secs, outcome)| make_drill_record("world-x", at_secs, outcome))
            .collect();
        if include_tombstone {
            records.push(DrillRecord::deletion_tombstone(&WorldTombstone {
                world: "world-x".to_owned(),
                at_secs: tomb_at,
                journal_head: 10,
                journal_digest: "deadbeef".to_owned(),
            }));
        }

        let forward = drill_freshness(&records, "world-x", now_secs, max_age_secs);
        let mut reversed_records = records.clone();
        reversed_records.reverse();
        let reversed = drill_freshness(&reversed_records, "world-x", now_secs, max_age_secs);

        prop_assert_eq!(forward.last_pass_at_secs, reversed.last_pass_at_secs);
        prop_assert_eq!(forward.last_attempt_at_secs, reversed.last_attempt_at_secs);
        prop_assert_eq!(forward.fresh, reversed.fresh);
        prop_assert_eq!(forward.deleted, reversed.deleted);
        prop_assert_eq!(forward.tombstone_at_secs, reversed.tombstone_at_secs);

        if let Some(pass_at) = forward.last_pass_at_secs {
            prop_assert!(pass_at <= now_secs);
            prop_assert_eq!(forward.fresh, now_secs.saturating_sub(pass_at) <= max_age_secs);
        } else {
            prop_assert!(!forward.fresh);
        }
        prop_assert_eq!(forward.deleted, include_tombstone);
        if include_tombstone {
            prop_assert_eq!(forward.tombstone_at_secs, Some(tomb_at));
        }
    }

    /// Appending a world tombstone to a temporary data root persists via
    /// `read_world_tombstones` and drives `tombstone_refusal` accurately at
    /// and above `journal_head`.
    #[test]
    fn append_and_refuse_world_tombstone_roundtrip(
        world in "[a-z0-9_-]{1,16}",
        at_secs in 1_u64..1_000_000_u64,
        journal_head in 1_u64..10_000_u64,
        extra in 1_u64..1_000_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head,
            journal_digest: "0123456789abcdef".to_owned(),
        };
        let _ = append_world_tombstone(dir.path(), &tomb)
            .map_err(|e| TestCaseError::fail(format!("append failed: {e}")))?;

        let read_back = read_world_tombstones(dir.path())
            .map_err(|e| TestCaseError::fail(format!("read failed: {e}")))?;
        prop_assert_eq!(read_back, vec![tomb.clone()]);

        let refused_at_head = tombstone_refusal(dir.path(), &world, journal_head)
            .map_err(|e| TestCaseError::fail(format!("refusal check failed: {e}")))?;
        prop_assert_eq!(refused_at_head, Some(tomb));

        let allowed_above_head =
            tombstone_refusal(dir.path(), &world, journal_head.saturating_add(extra))
                .map_err(|e| TestCaseError::fail(format!("above-head check failed: {e}")))?;
        prop_assert_eq!(allowed_above_head, None);
    }
}
