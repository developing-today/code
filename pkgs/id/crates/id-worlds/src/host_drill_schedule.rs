//! Restore-drill scheduling (#22982, IDEA-0168; follow-up of #13744).
//!
//! [`crate::host_drill`] runs one drill and keeps the record; `drill-status`
//! alarms when a world has no recent pass. This module decides *when* each
//! world should be drilled, so a host timer can fire often (hourly, say)
//! and drill only the worlds that are due instead of every world on every
//! tick. The plan is pure: it reads the drill records and the list of
//! worlds and never runs a drill.
//!
//! A world is due when:
//!
//! - it has never been drilled ([`DueReason::NeverDrilled`]);
//! - its newest attempt failed and no pass came after it, and the retry
//!   delay has passed since that failure ([`DueReason::RetryAfterFailure`]);
//!   a failed drill is retried sooner than the cadence, because the alarm
//!   is already close;
//! - otherwise, its newest pass is at least one cadence interval old
//!   ([`DueReason::Cadence`]).
//!
//! The default cadence is half the alarm's allowed age, so a world drilled
//! on schedule always has a fresh pass when `drill-status` looks. A world
//! with a deletion tombstone is never scheduled: it is gone, and drilling
//! it would only fail. When more worlds are due than one run may drill,
//! the ones whose alarm already fires go first, then the most overdue, so
//! a capped run never starves the world closest to an alarm.

use serde::Serialize;

use crate::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DrillFreshness, DrillOutcome, DrillRecord, drill_freshness,
};

/// How often to drill, and how many worlds one run may drill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DrillCadence {
    /// Drill a world again once its newest pass is this old.
    pub interval_secs: u64,
    /// Retry a world this long after a failed drill.
    pub retry_after_failure_secs: u64,
    /// The alarm's allowed pass age, as `drill-status --max-age` uses it.
    pub alarm_max_age_secs: u64,
    /// Drill at most this many worlds in one run; `None` is no limit.
    pub max_per_run: Option<usize>,
}

impl Default for DrillCadence {
    /// Every 3.5 days (half the default alarm age), a failed drill retried
    /// after one hour, and no per-run limit.
    fn default() -> Self {
        Self {
            interval_secs: DEFAULT_DRILL_MAX_AGE_SECS / 2,
            retry_after_failure_secs: 60 * 60,
            alarm_max_age_secs: DEFAULT_DRILL_MAX_AGE_SECS,
            max_per_run: None,
        }
    }
}

/// Why a world is scheduled when it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum DueReason {
    /// The world has no drill attempt on record.
    NeverDrilled,
    /// The newest attempt failed, with no pass after it.
    RetryAfterFailure {
        /// When that failed attempt finished.
        failed_at_secs: u64,
    },
    /// The newest pass is due for renewal.
    Cadence {
        /// When the newest pass finished.
        last_pass_at_secs: u64,
    },
}

/// One world's place in the schedule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScheduledDrill {
    /// The world.
    pub world: String,
    /// When it is due, in unix seconds; at or before the plan's time
    /// means due now.
    pub due_at_secs: u64,
    /// Why it is due then.
    pub reason: DueReason,
    /// Whether `drill-status` already alarms on it.
    pub alarm: bool,
}

/// The schedule at one instant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DrillPlan {
    /// The plan's time, in unix seconds.
    pub now_secs: u64,
    /// The worlds to drill in this run, in order.
    pub run_now: Vec<ScheduledDrill>,
    /// Due worlds left for a later run by `max_per_run`, in order.
    pub deferred: Vec<ScheduledDrill>,
    /// Worlds not yet due, soonest first.
    pub upcoming: Vec<ScheduledDrill>,
    /// Worlds a deletion tombstone names, never scheduled.
    pub deleted: Vec<String>,
}

impl DrillPlan {
    /// When the next run should fire: now if anything is due or deferred,
    /// otherwise the soonest upcoming world, or `None` with nothing to
    /// drill.
    #[must_use]
    pub fn next_run_at_secs(&self) -> Option<u64> {
        if self.run_now.is_empty() && self.deferred.is_empty() {
            self.upcoming.first().map(|drill| drill.due_at_secs)
        } else {
            Some(self.now_secs)
        }
    }

    /// Total due worlds (`run_now + deferred`), saturating on overflow.
    #[must_use]
    pub const fn due_count(&self) -> usize {
        self.run_now.len().saturating_add(self.deferred.len())
    }

    /// Total non-deleted worlds tracked by this plan (`run_now + deferred + upcoming`).
    #[must_use]
    pub const fn total_active_worlds(&self) -> usize {
        self.due_count().saturating_add(self.upcoming.len())
    }

    /// Whether no world is due or deferred at `now_secs`.
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.run_now.is_empty() && self.deferred.is_empty()
    }

    /// Number of scheduled worlds whose alarm is currently firing.
    #[must_use]
    pub fn alarm_count(&self) -> usize {
        self.run_now
            .iter()
            .chain(&self.deferred)
            .chain(&self.upcoming)
            .filter(|drill| drill.alarm)
            .count()
    }

    /// Whether at least one tracked world is currently alarming.
    #[must_use]
    pub fn has_alarms(&self) -> bool {
        self.alarm_count() > 0
    }
}

/// Schedule `worlds` at `now_secs` from their drill `records`.
///
/// Worlds are deduplicated; the order they are given in does not matter.
#[must_use]
pub fn plan_drills(
    records: &[DrillRecord],
    worlds: &[String],
    now_secs: u64,
    cadence: &DrillCadence,
) -> DrillPlan {
    let mut names: Vec<&str> = worlds.iter().map(String::as_str).collect();
    names.sort_unstable();
    names.dedup();
    let mut plan = DrillPlan {
        now_secs,
        ..DrillPlan::default()
    };
    let mut due = Vec::new();
    for name in names {
        let freshness = drill_freshness(records, name, now_secs, cadence.alarm_max_age_secs);
        if freshness.deleted {
            plan.deleted.push(name.to_owned());
            continue;
        }
        let drill = schedule_one(&freshness, now_secs, cadence);
        if drill.due_at_secs <= now_secs {
            due.push(drill);
        } else {
            plan.upcoming.push(drill);
        }
    }
    // Alarming worlds first, then the most overdue, then by name.
    due.sort_by(|left, right| {
        right
            .alarm
            .cmp(&left.alarm)
            .then(left.due_at_secs.cmp(&right.due_at_secs))
            .then_with(|| left.world.cmp(&right.world))
    });
    let take = cadence.max_per_run.unwrap_or(usize::MAX).min(due.len());
    plan.deferred = due.split_off(take);
    plan.run_now = due;
    plan.upcoming.sort_by(|left, right| {
        (left.due_at_secs, &left.world).cmp(&(right.due_at_secs, &right.world))
    });
    plan
}

fn schedule_one(
    freshness: &DrillFreshness,
    now_secs: u64,
    cadence: &DrillCadence,
) -> ScheduledDrill {
    let failed_last = freshness.last_attempt_outcome == Some(DrillOutcome::Fail)
        && freshness
            .last_attempt_at_secs
            .zip(freshness.last_pass_at_secs)
            .is_none_or(|(attempt, pass)| attempt > pass);
    let (due_at_secs, reason) = match (freshness.last_attempt_at_secs, freshness.last_pass_at_secs)
    {
        (None, _) => (now_secs, DueReason::NeverDrilled),
        (Some(failed_at_secs), _) if failed_last => (
            failed_at_secs.saturating_add(cadence.retry_after_failure_secs),
            DueReason::RetryAfterFailure { failed_at_secs },
        ),
        (Some(_), Some(last_pass_at_secs)) => (
            last_pass_at_secs.saturating_add(cadence.interval_secs),
            DueReason::Cadence { last_pass_at_secs },
        ),
        // An attempt with no pass that is not a failure cannot occur
        // (outcomes are pass or fail); schedule it now rather than never.
        (Some(_), None) => (now_secs, DueReason::NeverDrilled),
    };
    ScheduledDrill {
        world: freshness.world.clone(),
        due_at_secs,
        reason,
        alarm: !freshness.fresh,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::host_drill::{DeletionTombstone, DrillRecordKind};

    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3_600;
    const DAY: u64 = 24 * HOUR;

    fn drill(world: &str, ago: u64, outcome: DrillOutcome) -> DrillRecord {
        DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs: NOW - ago,
            world: world.to_owned(),
            outcome,
            stage: "compare".to_owned(),
            source: None,
            restored: None,
            journal_identical: outcome == DrillOutcome::Pass,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        }
    }

    fn tombstone(world: &str, ago: u64) -> DrillRecord {
        DrillRecord {
            kind: DrillRecordKind::Tombstone,
            tombstone: Some(DeletionTombstone {
                journal_head: 1,
                journal_digest: "00".repeat(32),
            }),
            ..drill(world, ago, DrillOutcome::Pass)
        }
    }

    fn worlds(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn names(drills: &[ScheduledDrill]) -> Vec<&str> {
        drills.iter().map(|drill| drill.world.as_str()).collect()
    }

    #[test]
    fn each_world_is_due_for_its_own_reason() {
        // Oracle (#22982): a world never drilled is due now; one that
        // passed four days ago is past the 3.5-day cadence; one that passed
        // a day ago is upcoming at pass + 3.5 days; one whose newest drill
        // failed two hours ago is retried one hour after that failure, even
        // though an older pass is still inside the cadence.
        let records = [
            drill("old", 4 * DAY, DrillOutcome::Pass),
            drill("recent", DAY, DrillOutcome::Pass),
            drill("broken", DAY, DrillOutcome::Pass),
            drill("broken", 2 * HOUR, DrillOutcome::Fail),
        ];
        let plan = plan_drills(
            &records,
            &worlds(&["recent", "old", "new", "broken"]),
            NOW,
            &DrillCadence::default(),
        );
        // The never-drilled world already alarms, so it runs first; the
        // other two follow by how overdue they are.
        assert_eq!(names(&plan.run_now), ["new", "old", "broken"]);
        let reasons: Vec<DueReason> = plan.run_now.iter().map(|drill| drill.reason).collect();
        assert_eq!(
            reasons,
            [
                DueReason::NeverDrilled,
                DueReason::Cadence {
                    last_pass_at_secs: NOW - 4 * DAY
                },
                DueReason::RetryAfterFailure {
                    failed_at_secs: NOW - 2 * HOUR
                },
            ]
        );
        assert_eq!(names(&plan.upcoming), ["recent"]);
        assert_eq!(plan.upcoming[0].due_at_secs, NOW - DAY + DAY * 7 / 2);
        assert!(plan.deferred.is_empty());
        assert_eq!(plan.next_run_at_secs(), Some(NOW));
    }

    #[test]
    fn a_failure_is_retried_after_the_delay_and_a_later_pass_clears_it() {
        // Oracle (#22982): a failure thirty minutes ago waits for the
        // one-hour retry delay; a pass after the failure puts the world
        // back on the normal cadence.
        let cadence = DrillCadence::default();
        let waiting = plan_drills(
            &[drill("w", 30 * 60, DrillOutcome::Fail)],
            &worlds(&["w"]),
            NOW,
            &cadence,
        );
        assert!(waiting.run_now.is_empty());
        assert_eq!(waiting.upcoming[0].due_at_secs, NOW + 30 * 60);
        assert_eq!(waiting.next_run_at_secs(), Some(NOW + 30 * 60));

        let recovered = plan_drills(
            &[
                drill("w", 2 * HOUR, DrillOutcome::Fail),
                drill("w", HOUR, DrillOutcome::Pass),
            ],
            &worlds(&["w"]),
            NOW,
            &cadence,
        );
        assert_eq!(
            recovered.upcoming[0].reason,
            DueReason::Cadence {
                last_pass_at_secs: NOW - HOUR
            }
        );
    }

    #[test]
    fn a_capped_run_drills_alarming_worlds_first() {
        // Oracle (#22982): with room for two drills, the two worlds whose
        // alarm already fires (no pass inside seven days) run before a world
        // that is merely due, which is deferred rather than dropped.
        let records = [
            drill("due", 4 * DAY, DrillOutcome::Pass),
            drill("stale-a", 9 * DAY, DrillOutcome::Pass),
            drill("stale-b", 8 * DAY, DrillOutcome::Pass),
        ];
        let cadence = DrillCadence {
            max_per_run: Some(2),
            ..DrillCadence::default()
        };
        let plan = plan_drills(
            &records,
            &worlds(&["due", "stale-b", "stale-a"]),
            NOW,
            &cadence,
        );
        assert_eq!(names(&plan.run_now), ["stale-a", "stale-b"]);
        assert!(plan.run_now.iter().all(|drill| drill.alarm));
        assert_eq!(names(&plan.deferred), ["due"]);
        assert!(!plan.deferred[0].alarm);
        assert_eq!(plan.next_run_at_secs(), Some(NOW));
    }

    #[test]
    fn future_attempts_never_mask_due_work_or_override_deletion() {
        let mut future_pass = drill("never", 0, DrillOutcome::Pass);
        future_pass.at_secs = NOW + 1;
        let mut future_fail = drill("retry", 0, DrillOutcome::Fail);
        future_fail.at_secs = NOW + DAY;
        let mut future_tombstone = tombstone("gone", 0);
        future_tombstone.at_secs = NOW + 1;
        let records = [
            future_pass,
            drill("retry", 2 * HOUR, DrillOutcome::Fail),
            future_fail,
            drill("present", 0, DrillOutcome::Pass),
            future_tombstone,
        ];
        let plan = plan_drills(
            &records,
            &worlds(&["gone", "present", "retry", "never"]),
            NOW,
            &DrillCadence::default(),
        );
        assert_eq!(names(&plan.run_now), ["retry", "never"]);
        assert_eq!(
            plan.run_now[0].reason,
            DueReason::RetryAfterFailure {
                failed_at_secs: NOW - 2 * HOUR,
            }
        );
        assert_eq!(plan.run_now[1].reason, DueReason::NeverDrilled);
        assert_eq!(names(&plan.upcoming), ["present"]);
        assert_eq!(plan.deleted, ["gone"]);
    }

    #[test]
    fn deleted_and_duplicate_worlds_are_handled() {
        // Oracle (#22982): a tombstoned world is listed as deleted and never
        // scheduled; a world named twice is planned once; with nothing to
        // drill there is no next run.
        let records = [tombstone("gone", DAY)];
        let plan = plan_drills(
            &records,
            &worlds(&["gone", "gone"]),
            NOW,
            &DrillCadence::default(),
        );
        assert_eq!(plan.deleted, ["gone"]);
        assert!(plan.run_now.is_empty() && plan.upcoming.is_empty());
        assert_eq!(plan.next_run_at_secs(), None);

        let twice = plan_drills(&[], &worlds(&["w", "w"]), NOW, &DrillCadence::default());
        assert_eq!(names(&twice.run_now), ["w"]);
    }

    #[test]
    fn the_plan_serializes_with_tagged_reasons() {
        let plan = plan_drills(&[], &worlds(&["w"]), NOW, &DrillCadence::default());
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["run_now"][0]["reason"]["reason"], "never_drilled");
        assert_eq!(json["run_now"][0]["alarm"], true);
    }

    #[test]
    fn drill_plan_summary_helpers_reflect_due_deferred_and_alarm_state() {
        let empty = plan_drills(&[], &[], NOW, &DrillCadence::default());
        assert!(empty.is_idle());
        assert_eq!(empty.due_count(), 0);
        assert_eq!(empty.total_active_worlds(), 0);
        assert_eq!(empty.alarm_count(), 0);
        assert!(!empty.has_alarms());

        let idle_records = [
            drill("fresh", DAY, DrillOutcome::Pass),
            tombstone("gone", DAY),
        ];
        let idle = plan_drills(
            &idle_records,
            &worlds(&["fresh", "gone"]),
            NOW,
            &DrillCadence::default(),
        );
        assert!(idle.is_idle());
        assert_eq!(idle.due_count(), 0);
        assert_eq!(idle.total_active_worlds(), 1);
        assert_eq!(idle.alarm_count(), 0);
        assert!(!idle.has_alarms());

        let busy_records = [
            drill("stale", 9 * DAY, DrillOutcome::Pass),
            drill("due", 4 * DAY, DrillOutcome::Pass),
            drill("fresh", DAY, DrillOutcome::Pass),
        ];
        let cadence = DrillCadence {
            max_per_run: Some(1),
            ..DrillCadence::default()
        };
        let busy = plan_drills(
            &busy_records,
            &worlds(&["stale", "due", "fresh"]),
            NOW,
            &cadence,
        );
        assert!(!busy.is_idle());
        assert_eq!(busy.due_count(), 2);
        assert_eq!(busy.total_active_worlds(), 3);
        assert_eq!(busy.alarm_count(), 1);
        assert!(busy.has_alarms());
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;
    use crate::host_drill::{DeletionTombstone, DrillRecordKind};

    fn world_name_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("alpha".to_owned()),
            Just("beta".to_owned()),
            Just("gamma".to_owned()),
            Just("delta".to_owned()),
            Just("epsilon".to_owned()),
        ]
    }

    fn record_strategy() -> impl Strategy<Value = DrillRecord> {
        (
            world_name_strategy(),
            any::<u64>(),
            0u8..3u8,
        )
            .prop_map(|(world, at_secs, kind_tag)| match kind_tag {
                0 => DrillRecord {
                    kind: DrillRecordKind::Drill,
                    tombstone: None,
                    at_secs,
                    world,
                    outcome: DrillOutcome::Pass,
                    stage: "compare".to_owned(),
                    source: None,
                    restored: None,
                    journal_identical: true,
                    mismatches: Vec::new(),
                    export_entries: None,
                    error: None,
                },
                1 => DrillRecord {
                    kind: DrillRecordKind::Drill,
                    tombstone: None,
                    at_secs,
                    world,
                    outcome: DrillOutcome::Fail,
                    stage: "compare".to_owned(),
                    source: None,
                    restored: None,
                    journal_identical: false,
                    mismatches: Vec::new(),
                    export_entries: None,
                    error: Some("simulated failure".to_owned()),
                },
                _ => DrillRecord {
                    kind: DrillRecordKind::Tombstone,
                    tombstone: Some(DeletionTombstone {
                        journal_head: 1,
                        journal_digest: "00".repeat(32),
                    }),
                    at_secs,
                    world,
                    outcome: DrillOutcome::Pass,
                    stage: "tombstone".to_owned(),
                    source: None,
                    restored: None,
                    journal_identical: true,
                    mismatches: Vec::new(),
                    export_entries: None,
                    error: None,
                },
            })
    }

    fn cadence_strategy() -> impl Strategy<Value = DrillCadence> {
        (
            any::<u64>(),
            any::<u64>(),
            any::<u64>(),
            prop::option::of(0usize..8usize),
        )
            .prop_map(
                |(interval_secs, retry_after_failure_secs, alarm_max_age_secs, max_per_run)| {
                    DrillCadence {
                        interval_secs,
                        retry_after_failure_secs,
                        alarm_max_age_secs,
                        max_per_run,
                    }
                },
            )
    }

    proptest! {
        #[test]
        fn plan_drills_conserves_unique_worlds_and_is_permutation_invariant(
            records in prop::collection::vec(record_strategy(), 0..24),
            worlds in prop::collection::vec(world_name_strategy(), 0..16),
            now_secs in any::<u64>(),
            cadence in cadence_strategy(),
        ) {
            let plan = plan_drills(&records, &worlds, now_secs, &cadence);
            prop_assert_eq!(plan.now_secs, now_secs);

            let expected: BTreeSet<String> = worlds.iter().cloned().collect();
            let mut seen: Vec<String> = Vec::new();
            seen.extend(plan.run_now.iter().map(|d| d.world.clone()));
            seen.extend(plan.deferred.iter().map(|d| d.world.clone()));
            seen.extend(plan.upcoming.iter().map(|d| d.world.clone()));
            seen.extend(plan.deleted.iter().cloned());

            let unique_seen: BTreeSet<String> = seen.iter().cloned().collect();
            prop_assert_eq!(seen.len(), unique_seen.len());
            prop_assert_eq!(unique_seen, expected);

            let mut reversed_worlds = worlds.clone();
            reversed_worlds.reverse();
            let reversed_plan = plan_drills(&records, &reversed_worlds, now_secs, &cadence);
            prop_assert_eq!(&plan, &reversed_plan);

            let mut doubled_worlds = worlds;
            doubled_worlds.extend(reversed_worlds);
            let doubled_plan = plan_drills(&records, &doubled_worlds, now_secs, &cadence);
            prop_assert_eq!(&plan, &doubled_plan);
        }

        #[test]
        fn plan_drills_enforces_cap_ordering_and_next_run_invariants(
            records in prop::collection::vec(record_strategy(), 0..24),
            worlds in prop::collection::vec(world_name_strategy(), 0..16),
            now_secs in any::<u64>(),
            cadence in cadence_strategy(),
        ) {
            let plan = plan_drills(&records, &worlds, now_secs, &cadence);

            if let Some(cap) = cadence.max_per_run {
                prop_assert!(plan.run_now.len() <= cap);
                if !plan.deferred.is_empty() {
                    prop_assert_eq!(plan.run_now.len(), cap);
                }
            } else {
                prop_assert!(plan.deferred.is_empty());
            }

            let due: Vec<&ScheduledDrill> = plan.run_now.iter().chain(plan.deferred.iter()).collect();
            for drill in &due {
                prop_assert!(drill.due_at_secs <= now_secs);
            }
            for pair in due.windows(2) {
                let left = (!pair[0].alarm, pair[0].due_at_secs, pair[0].world.as_str());
                let right = (!pair[1].alarm, pair[1].due_at_secs, pair[1].world.as_str());
                prop_assert!(left <= right);
            }

            for drill in &plan.upcoming {
                prop_assert!(drill.due_at_secs > now_secs);
            }
            for pair in plan.upcoming.windows(2) {
                let left = (pair[0].due_at_secs, pair[0].world.as_str());
                let right = (pair[1].due_at_secs, pair[1].world.as_str());
                prop_assert!(left <= right);
            }

            for pair in plan.deleted.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }

            let expected_next = if !plan.run_now.is_empty() || !plan.deferred.is_empty() {
                Some(now_secs)
            } else {
                plan.upcoming.first().map(|d| d.due_at_secs)
            };
            prop_assert_eq!(plan.next_run_at_secs(), expected_next);
        }

        #[test]
        fn plan_drills_extreme_u64_timestamps_never_overflow(
            at_offset in 0u64..10_000u64,
            now_offset in 0u64..10_000u64,
            interval_offset in 0u64..10_000u64,
            retry_offset in 0u64..10_000u64,
            failed in any::<bool>(),
        ) {
            let at_secs = u64::MAX - at_offset;
            let now_secs = u64::MAX - now_offset;
            let cadence = DrillCadence {
                interval_secs: u64::MAX - interval_offset,
                retry_after_failure_secs: u64::MAX - retry_offset,
                alarm_max_age_secs: u64::MAX,
                max_per_run: Some(1),
            };
            let record = DrillRecord {
                kind: DrillRecordKind::Drill,
                tombstone: None,
                at_secs,
                world: "edge".to_owned(),
                outcome: if failed { DrillOutcome::Fail } else { DrillOutcome::Pass },
                stage: "compare".to_owned(),
                source: None,
                restored: None,
                journal_identical: !failed,
                mismatches: Vec::new(),
                export_entries: None,
                error: None,
            };
            let plan = plan_drills(&[record], &["edge".to_owned()], now_secs, &cadence);
            prop_assert_eq!(
                plan.run_now.len() + plan.deferred.len() + plan.upcoming.len() + plan.deleted.len(),
                1
            );
        }
    }
}
