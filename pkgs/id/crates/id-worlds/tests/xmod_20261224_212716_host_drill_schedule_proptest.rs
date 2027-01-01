//! ABI.md boundary audit (Run 252, `2027-01-01T17:28:07Z` / `2027-01-01T11:28:07-0600`).
//!
//! This Rust property-based test exercises `id_worlds::host_drill` scheduling
//! purely on the native host side and does not export or call any Wasm32 guest
//! symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Additive property-based tests for `id_worlds::host_drill` and
//! `id_worlds::host_drill_schedule` (Run `20261224-212716`).

use std::collections::BTreeSet;

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DRILL_RECORD_FILE_NAME, DrillOutcome, DrillRecord, DrillRecordKind,
    ReplayFingerprint, WorldTombstone, drill_freshness, drill_record_path, tombstone_for,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;

fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        proptest::option::of("[a-f0-9]{8,16}"),
        proptest::option::of("[a-z0-9 _-]{1,24}"),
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
        error: None,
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
        prop_assert_eq!(&ab, &ba);

        let mut sorted = ab.clone();
        sorted.sort();
        prop_assert_eq!(&ab, &sorted);
        prop_assert_eq!(ab.is_empty(), a == b);

        let p = drill_record_path(std::path::Path::new("/tmp/id-worlds-drill"));
        prop_assert_eq!(
            p.file_name().and_then(|n| n.to_str()),
            Some(DRILL_RECORD_FILE_NAME)
        );
    }

    #[test]
    fn world_tombstone_covers_export_head_monotonically_and_resolves_authoritatively(
        world in "[a-z][a-z0-9_-]{1,16}",
        head in 0u64..10_000u64,
        export_head in 0u64..10_000u64,
        at_secs in 1u64..1_000_000u64,
    ) {
        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head: head,
            journal_digest: "0123456789abcdef".to_owned(),
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), export_head <= head);

        let record = DrillRecord::deletion_tombstone(&tomb);
        let found = tombstone_for(&[record], &world);
        prop_assert_eq!(found, Some(tomb));
        prop_assert_eq!(tombstone_for(&[], &world), None);
    }

    #[test]
    fn drill_freshness_is_order_independent_and_ignores_future_passes(
        world in "[a-z][a-z0-9_-]{1,16}",
        now_secs in 100_000u64..10_000_000u64,
        pass_age in 0u64..DEFAULT_DRILL_MAX_AGE_SECS,
        future_delta in 1u64..10_000u64,
    ) {
        let pass_at = now_secs.saturating_sub(pass_age);
        let fail_at = pass_at.saturating_add(1).min(now_secs);
        let future_at = now_secs.saturating_add(future_delta);

        let r_pass = make_drill_record(&world, pass_at, DrillOutcome::Pass);
        let r_fail = make_drill_record(&world, fail_at, DrillOutcome::Fail);
        let r_future = make_drill_record(&world, future_at, DrillOutcome::Pass);

        let f_forward = drill_freshness(
            &[r_pass.clone(), r_fail.clone(), r_future.clone()],
            &world,
            now_secs,
            DEFAULT_DRILL_MAX_AGE_SECS,
        );
        let f_reverse = drill_freshness(
            &[r_future, r_fail, r_pass],
            &world,
            now_secs,
            DEFAULT_DRILL_MAX_AGE_SECS,
        );
        prop_assert_eq!(&f_forward, &f_reverse);
        prop_assert!(f_forward.fresh);
        prop_assert_eq!(f_forward.last_pass_at_secs, Some(pass_at));
        prop_assert!(!f_forward.deleted);

        // A future pass alone cannot prove freshness at `now_secs`.
        let future_only = drill_freshness(
            &[make_drill_record(&world, future_at, DrillOutcome::Pass)],
            &world,
            now_secs,
            DEFAULT_DRILL_MAX_AGE_SECS,
        );
        prop_assert!(!future_only.fresh);
        prop_assert_eq!(future_only.last_pass_at_secs, None);
    }

    #[test]
    fn plan_drills_deduplicates_respects_max_per_run_and_excludes_deleted(
        worlds in proptest::collection::vec("[a-z][a-z0-9]{1,8}", 1..10),
        max_per_run in 1usize..5usize,
        now_secs in 100_000u64..5_000_000u64,
    ) {
        let mut unique: Vec<String> = worlds.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let deleted_world = unique.remove(0);

        let tomb = WorldTombstone {
            world: deleted_world.clone(),
            at_secs: now_secs.saturating_sub(10),
            journal_head: 5,
            journal_digest: "deadbeef".to_owned(),
        };
        let records = vec![DrillRecord::deletion_tombstone(&tomb)];

        let mut duplicated = worlds.clone();
        duplicated.extend(worlds.iter().cloned().rev());

        let cadence = DrillCadence {
            max_per_run: Some(max_per_run),
            ..DrillCadence::default()
        };
        let plan_a = plan_drills(&records, &worlds, now_secs, &cadence);
        let plan_b = plan_drills(&records, &duplicated, now_secs, &cadence);

        prop_assert_eq!(&plan_a, &plan_b);
        prop_assert_eq!(&plan_a.deleted, &vec![deleted_world]);
        prop_assert!(plan_a.run_now.len() <= max_per_run);
        prop_assert_eq!(plan_a.total_active_worlds(), unique.len());
        prop_assert_eq!(plan_a.due_count(), plan_a.run_now.len() + plan_a.deferred.len());

        for item in plan_a.run_now.iter().chain(plan_a.deferred.iter()) {
            prop_assert_eq!(item.reason, DueReason::NeverDrilled);
            prop_assert!(item.alarm);
        }
    }
}
