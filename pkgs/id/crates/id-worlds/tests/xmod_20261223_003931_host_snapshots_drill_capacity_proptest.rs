//! Cross-module property-based tests for `host_snapshots`,
//! `host_drill_schedule`, and `capacity_honesty` operational invariants.

use std::collections::BTreeSet;
use std::path::PathBuf;

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacitySample, ForecastStatus,
    HonestyThresholds, UnavailableReason, capacity_report,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_set_name, set_file_name,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn snapshot_set_name_roundtrip_and_lexicographical_order(
        at_a in any::<u64>(),
        entries_a in any::<u64>(),
        at_b in any::<u64>(),
        entries_b in any::<u64>()
    ) {
        let name_a = set_file_name(at_a, entries_a);
        let name_b = set_file_name(at_b, entries_b);
        prop_assert_eq!(parse_set_name(&name_a), Some((at_a, entries_a)));
        prop_assert_eq!(parse_set_name(&name_b), Some((at_b, entries_b)));
        prop_assert_eq!(name_a.cmp(&name_b), (at_a, entries_a).cmp(&(at_b, entries_b)));
    }

    #[test]
    fn snapshot_policy_validation_and_due_boundaries(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=86_400u64,
        keep in 1u32..=64u32,
        max_age in prop::option::of(1u64..=604_800u64),
        last_at in 1_000_000u64..=2_000_000_000u64,
        delta in 0u64..=172_800u64
    ) {
        prop_assert!(SnapshotPolicy::OFF.validate().is_ok());
        prop_assert!(!is_due(&SnapshotPolicy::OFF, None, last_at));

        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: max_age,
        };
        prop_assert!(policy.is_on());
        prop_assert!(policy.validate().is_ok());
        prop_assert!(is_due(&policy, None, last_at));

        let newest = SnapshotSet {
            world: "world-alpha".to_owned(),
            path: PathBuf::from(set_file_name(last_at, 1)),
            at_secs: last_at,
            entries: 1,
            bytes: 128,
        };
        let now = last_at.saturating_add(delta);
        prop_assert_eq!(is_due(&policy, Some(&newest), now), delta >= every_secs);
    }

    #[test]
    fn drill_plan_deduplicates_worlds_and_respects_max_per_run(
        worlds in prop::collection::vec("[a-z0-9-]{1,16}", 0..=16),
        now_secs in 1_000_000u64..=2_000_000_000u64,
        limit in prop::option::of(1usize..=8usize)
    ) {
        let cadence = DrillCadence {
            max_per_run: limit,
            ..DrillCadence::default()
        };
        let plan = plan_drills(&[], &worlds, now_secs, &cadence);
        let unique: BTreeSet<String> = worlds.into_iter().collect();

        prop_assert_eq!(plan.now_secs, now_secs);
        prop_assert!(plan.upcoming.is_empty());
        prop_assert!(plan.deleted.is_empty());
        prop_assert_eq!(plan.run_now.len() + plan.deferred.len(), unique.len());

        if let Some(cap) = limit {
            prop_assert!(plan.run_now.len() <= cap);
        }
        for scheduled in plan.run_now.iter().chain(plan.deferred.iter()) {
            prop_assert_eq!(scheduled.reason, DueReason::NeverDrilled);
            prop_assert!(unique.contains(&scheduled.world));
        }
        if unique.is_empty() {
            prop_assert_eq!(plan.next_run_at_secs(), None);
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }
    }

    #[test]
    fn capacity_report_schema_and_most_urgent_dominance(
        now in 1_700_000_000u64..=2_000_000_000u64,
        members_cap in 0u64..=10_000u64,
        members_val in 0u64..=10_000u64,
        storage_cap in 0u64..=1_000_000u64,
        storage_val in 0u64..=1_000_000u64
    ) {
        let thresholds = HonestyThresholds::default();
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: members_cap,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: members_val,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: storage_cap,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: storage_val,
                }],
            },
        ];

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.dimensions.len(), 2);

        if members_cap == 0 {
            let is_no_cap = matches!(
                report.dimensions[0].status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoCap,
                    ..
                }
            );
            prop_assert!(is_no_cap);
        }
        if let Some(best) = report.most_urgent() {
            let best_level = best.level();
            for dim in &report.dimensions {
                if let (Some(b), Some(d)) = (best_level, dim.level()) {
                    prop_assert!(b >= d);
                }
            }
        }
    }
}
