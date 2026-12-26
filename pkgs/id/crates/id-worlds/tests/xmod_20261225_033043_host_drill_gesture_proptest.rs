//! Property-based tests for `host_drill` and `world_session` Android gestures
//! (`Refs #20785`).
//!
//! Covers `ReplayFingerprint::diff` symmetry/sorting, `drill_freshness`
//! permutation invariance, future-timestamp filtering, tombstone authority,
//! `WorldTombstone::covers_export_head` boundary semantics, and
//! `AndroidGestures` subset-refusal and disconnect idempotence.

use id_worlds::host_drill::{
    DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint, WorldTombstone,
    drill_freshness, tombstone_for,
};
use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};
use proptest::prelude::*;

fn fingerprint_strategy() -> impl Strategy<Value = ReplayFingerprint> {
    (
        0_u64..1_000_u64,
        0_u64..1_000_u64,
        0_u64..1_000_u64,
        prop::option::of("[0-9a-f]{4,8}"),
        prop::option::of("[a-z ]{1,12}"),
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

fn make_drill(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "compare".to_owned(),
        source: None,
        restored: None,
        journal_identical: matches!(outcome, DrillOutcome::Pass),
        mismatches: Vec::new(),
        export_entries: None,
        error: None,
    }
}

proptest! {
    #[test]
    fn replay_fingerprint_diff_is_symmetric_sorted_and_exact(
        left in fingerprint_strategy(),
        right in fingerprint_strategy(),
    ) {
        let diff_lr = left.diff(&right);
        let diff_rl = right.diff(&left);
        prop_assert_eq!(&diff_lr, &diff_rl);
        prop_assert_eq!(diff_lr.is_empty(), left == right);

        let mut sorted = diff_lr.clone();
        sorted.sort();
        sorted.dedup();
        prop_assert_eq!(diff_lr, sorted);
    }

    #[test]
    fn drill_freshness_permutation_future_filter_and_tombstone_invariants(
        now_secs in 10_000_u64..500_000_u64,
        max_age_secs in 1_u64..100_000_u64,
        entries in prop::collection::vec((0_u64..600_000_u64, any::<bool>()), 0..16),
        tombstone_head in 0_u64..10_000_u64,
        export_head in 0_u64..12_000_u64,
        include_tombstone in any::<bool>(),
    ) {
        let world = "world-alpha";
        let mut records: Vec<DrillRecord> = entries
            .iter()
            .map(|&(at, pass)| {
                let outcome = if pass {
                    DrillOutcome::Pass
                } else {
                    DrillOutcome::Fail
                };
                make_drill(world, at, outcome)
            })
            .collect();

        let tomb = WorldTombstone {
            world: world.to_owned(),
            at_secs: now_secs.saturating_sub(10),
            journal_head: tombstone_head,
            journal_digest: "ab".repeat(32),
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), export_head <= tombstone_head);

        if include_tombstone {
            records.push(DrillRecord::deletion_tombstone(&tomb));
        }

        let mut reversed = records.clone();
        reversed.reverse();

        let f1 = drill_freshness(&records, world, now_secs, max_age_secs);
        let f2 = drill_freshness(&reversed, world, now_secs, max_age_secs);
        prop_assert_eq!(f1.last_pass_at_secs, f2.last_pass_at_secs);
        prop_assert_eq!(f1.fresh, f2.fresh);
        prop_assert_eq!(f1.deleted, f2.deleted);
        prop_assert_eq!(f1.tombstone_at_secs, f2.tombstone_at_secs);

        // Future drill records (> now_secs) never contribute to last_pass_at_secs or last_attempt_at_secs.
        if let Some(pass_at) = f1.last_pass_at_secs {
            prop_assert!(pass_at <= now_secs);
            prop_assert_eq!(f1.fresh, now_secs.saturating_sub(pass_at) <= max_age_secs);
        } else {
            prop_assert!(!f1.fresh);
        }
        if let Some(attempt_at) = f1.last_attempt_at_secs {
            prop_assert!(attempt_at <= now_secs);
        }

        // Tombstone lookup and deletion status agree.
        let found_tomb = tombstone_for(&records, world);
        prop_assert_eq!(found_tomb.is_some(), include_tombstone);
        prop_assert_eq!(f1.deleted, include_tombstone);
    }

    #[test]
    fn android_gestures_refuses_unsupported_inputs_and_disconnect_idempotent(
        x in 0_u16..200_u16,
        y in 0_u16..100_u16,
        t0 in 1_000_u64..100_000_u64,
        tap_ms in 1_u64..100_u64,
    ) {
        let mut gestures = AndroidGestures::new();

        for input in [
            TouchInput::PinchStart,
            TouchInput::StylusHover { x, y },
            TouchInput::SecondaryDown { x, y },
        ] {
            let out = gestures.handle(input);
            prop_assert_eq!(out.len(), 1);
            prop_assert!(matches!(out[0], AndroidGestureOutput::Refused { .. }), "assertion failed");
        }

        // A quick down/up tap emits pointer frames and leaves no open contact.
        let down_out = gestures.handle(TouchInput::Down {
            pointer_id: 1,
            x,
            y,
            at_ms: t0,
        });
        let up_out = gestures.handle(TouchInput::Up {
            pointer_id: 1,
            x,
            y,
            at_ms: t0.saturating_add(tap_ms),
        });
        let combined: Vec<_> = down_out.into_iter().chain(up_out).collect();
        prop_assert!(!combined.is_empty());
        for item in &combined {
            if let AndroidGestureOutput::Frame(val) = item {
                prop_assert_eq!(val.get("type").and_then(serde_json::Value::as_str), Some("pointer"));
            }
        }

        // Disconnect after an open Down emits cancel once, then is idempotent.
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: 2,
            x,
            y,
            at_ms: t0.saturating_add(500),
        });
        let first_disc = gestures.disconnect();
        let second_disc = gestures.disconnect();
        prop_assert!(!first_disc.is_empty());
        prop_assert!(second_disc.is_empty());
    }
}
