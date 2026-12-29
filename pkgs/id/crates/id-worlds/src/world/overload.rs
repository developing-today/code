//! Sustained host and world pressure policy (#19837).
//!
//! The controller consumes the existing per-world hotness window and the
//! bounded host/session snapshot. It deliberately sets no host byte or
//! participant threshold: the design has not selected one. A non-empty live
//! outbound queue is a host pressure signal, while only the existing sustained
//! hotness report changes the pressure level.

use serde::{Deserialize, Serialize};

use super::{HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal};

/// Version of the shared hosted and peer-to-peer overload semantics.
pub const OVERLOAD_POLICY_VERSION: u16 = 1;

/// Full healthy hotness window size required before stepping down from a
/// degraded overload rung.
pub const OVERLOAD_RECOVERY_WINDOW_SAMPLES: usize = 8;

fn current_policy_version() -> u16 {
    OVERLOAD_POLICY_VERSION
}

/// Current overload level. Levels describe progressively stronger shedding
/// actions; they do not change authorization or accepted journal state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverloadLevel {
    /// No sustained hotness or live outbound backlog is visible.
    #[default]
    Healthy,
    /// Replaceable presentation work may be coalesced.
    Warning,
    /// History responses should be bounded and resumable.
    Critical,
    /// New guest work is refused before dispatch with a retryable result.
    RefusingNewWork,
}

/// A metric that contributed to the current overload decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverloadSignal {
    /// A signal from the existing sustained per-world hotness window.
    WorldHotness {
        /// Specific hotness signal that crossed its threshold.
        signal: HotnessSignal,
        /// Severity band reported for that signal.
        band: HotnessBand,
    },
    /// At least one outbound frame is still awaiting transport completion.
    HostOutboundBacklog,
}

/// Actions enabled at the current rung of the degradation ladder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverloadActions {
    /// Coalesce only replaceable ephemeral presence or presentation snapshots.
    pub coalesce_replaceable_presence: bool,
    /// Bound history responses and return a cursor that can resume the result.
    pub bound_history: bool,
    /// Refuse new guest work before dispatch and report a retryable result.
    pub refuse_new_guest_work: bool,
}

impl OverloadActions {
    /// Whether any degradation shedding action is currently active.
    #[must_use]
    pub const fn any_active(self) -> bool {
        self.coalesce_replaceable_presence || self.bound_history || self.refuse_new_guest_work
    }
}

impl OverloadLevel {
    /// Ordered actions enabled by this level.
    #[must_use]
    pub const fn actions(self) -> OverloadActions {
        match self {
            Self::Healthy => OverloadActions {
                coalesce_replaceable_presence: false,
                bound_history: false,
                refuse_new_guest_work: false,
            },
            Self::Warning => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: false,
                refuse_new_guest_work: false,
            },
            Self::Critical => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: true,
                refuse_new_guest_work: false,
            },
            Self::RefusingNewWork => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: true,
                refuse_new_guest_work: true,
            },
        }
    }

    /// Whether the world and host are at the healthy rung.
    #[must_use]
    pub const fn is_healthy(self) -> bool {
        matches!(self, Self::Healthy)
    }

    /// Whether any overload degradation rung is active.
    #[must_use]
    pub const fn is_degraded(self) -> bool {
        !self.is_healthy()
    }

    /// Whether new guest work is currently being refused before dispatch.
    #[must_use]
    pub const fn is_refusing_new_work(self) -> bool {
        matches!(self, Self::RefusingNewWork)
    }

    /// Canonical snake-case label matching the serialized representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Warning => "warning",
            Self::Critical => "critical",
            Self::RefusingNewWork => "refusing_new_work",
        }
    }
}

/// One deterministic decision from the current shared metrics snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverloadReport {
    /// Version of the policy that produced this result.
    #[serde(default = "current_policy_version")]
    pub policy_version: u16,
    /// Active degradation rung.
    pub level: OverloadLevel,
    /// Signals that explain the active level.
    pub signals: Vec<OverloadSignal>,
    /// Ordered actions enabled by `level`.
    pub actions: OverloadActions,
    /// Sample count carried by the existing hotness window.
    pub hotness_samples: usize,
}

impl Default for OverloadReport {
    fn default() -> Self {
        Self {
            policy_version: OVERLOAD_POLICY_VERSION,
            level: OverloadLevel::Healthy,
            signals: Vec::new(),
            actions: OverloadActions::default(),
            hotness_samples: 0,
        }
    }
}

impl OverloadReport {
    /// Whether this report reflects any degraded overload rung.
    #[must_use]
    pub const fn is_degraded(&self) -> bool {
        self.level.is_degraded()
    }

    /// Whether a live host outbound backlog contributed to this report.
    #[must_use]
    pub fn has_host_backlog(&self) -> bool {
        self.signals
            .iter()
            .any(|signal| matches!(signal, OverloadSignal::HostOutboundBacklog))
    }

    /// Count of contributing overload signals in this report.
    #[must_use]
    pub fn signal_count(&self) -> usize {
        self.signals.len()
    }
}

/// Stateful pressure controller. Recovery waits for a complete healthy
/// hotness window; that window is the existing eight-snapshot evaluator, so
/// this controller does not create a second timer or sampling interval.
#[derive(Clone, Debug, Default)]
pub struct OverloadController {
    level: OverloadLevel,
    active_signals: Vec<OverloadSignal>,
    last: OverloadReport,
}

impl OverloadController {
    /// Observe the existing per-world report and one host-wide snapshot.
    ///
    /// Entry follows the sustained hotness result immediately. Recovery from
    /// any degraded rung requires a full healthy hotness window and no live
    /// outbound backlog. A critical world only refuses new guest work while
    /// the host also has outbound work waiting for delivery.
    pub fn observe(
        &mut self,
        hotness: &HotnessReport,
        host: &HostCapacitySnapshot,
    ) -> OverloadReport {
        let has_backlog = host.outbound.queued_bytes > 0
            || host.outbound.queued_frames > 0
            || host.oldest_session_queued_age_ms > 0;
        let mut signals = Vec::with_capacity(hotness.fired.len() + usize::from(has_backlog));
        for fired in &hotness.fired {
            signals.push(OverloadSignal::WorldHotness {
                signal: fired.signal,
                band: fired.band,
            });
        }
        if has_backlog {
            signals.push(OverloadSignal::HostOutboundBacklog);
        }

        let mut target = match hotness.band {
            HotnessBand::Healthy => OverloadLevel::Healthy,
            HotnessBand::Warning => OverloadLevel::Warning,
            HotnessBand::Critical => OverloadLevel::Critical,
        };
        if has_backlog && target == OverloadLevel::Critical {
            target = OverloadLevel::RefusingNewWork;
        }

        if target >= self.level
            || (hotness.samples >= OVERLOAD_RECOVERY_WINDOW_SAMPLES && !has_backlog)
        {
            // Entry follows sustained hotness immediately; recovery waits for a
            // full healthy window with no live outbound backlog.
            self.level = target;
            self.active_signals = signals;
        }

        self.last.policy_version = OVERLOAD_POLICY_VERSION;
        self.last.level = self.level;
        self.last.signals.clone_from(&self.active_signals);
        self.last.actions = self.level.actions();
        self.last.hotness_samples = hotness.samples;
        self.last.clone()
    }

    /// Active degradation rung without cloning the full report.
    #[must_use]
    pub const fn level(&self) -> OverloadLevel {
        self.level
    }

    /// Ordered shedding actions for the current rung without allocation.
    #[must_use]
    pub const fn actions(&self) -> OverloadActions {
        self.level.actions()
    }

    /// Borrow the most recently observed policy result without cloning.
    #[must_use]
    pub fn report_ref(&self) -> &OverloadReport {
        &self.last
    }

    /// Return the most recently observed policy result.
    #[must_use]
    pub fn report(&self) -> OverloadReport {
        self.last.clone()
    }

    /// Whether the controller is currently in any degraded overload rung.
    #[must_use]
    pub const fn is_degraded(&self) -> bool {
        self.level.is_degraded()
    }

    /// Whether the controller is currently refusing new guest work.
    #[must_use]
    pub const fn is_refusing_new_work(&self) -> bool {
        self.level.is_refusing_new_work()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::FiredSignal;

    fn hotness(band: HotnessBand, samples: usize) -> HotnessReport {
        let fired = if band == HotnessBand::Healthy {
            Vec::new()
        } else {
            vec![FiredSignal {
                signal: HotnessSignal::CommandLatency,
                band,
            }]
        };
        HotnessReport {
            band,
            fired,
            samples,
        }
    }

    fn backlog() -> HostCapacitySnapshot {
        HostCapacitySnapshot {
            outbound: crate::world::OutboundSnapshot {
                queued_frames: 1,
                queued_bytes: 16,
                ..crate::world::OutboundSnapshot::default()
            },
            ..HostCapacitySnapshot::default()
        }
    }

    #[test]
    fn pressure_trace_activates_the_ladder_in_order_and_refuses_before_guest_dispatch() {
        let mut controller = OverloadController::default();
        let empty = HostCapacitySnapshot::default();

        let healthy = controller.observe(&hotness(HotnessBand::Healthy, 8), &empty);
        assert_eq!(healthy.level, OverloadLevel::Healthy);
        assert_eq!(healthy.actions, OverloadLevel::Healthy.actions());

        let warning = controller.observe(&hotness(HotnessBand::Warning, 3), &empty);
        assert_eq!(warning.level, OverloadLevel::Warning);
        assert!(warning.actions.coalesce_replaceable_presence);
        assert!(!warning.actions.bound_history);

        let critical = controller.observe(&hotness(HotnessBand::Critical, 3), &empty);
        assert_eq!(critical.level, OverloadLevel::Critical);
        assert!(critical.actions.bound_history);
        assert!(!critical.actions.refuse_new_guest_work);

        let refusing = controller.observe(&hotness(HotnessBand::Critical, 8), &backlog());
        assert_eq!(refusing.level, OverloadLevel::RefusingNewWork);
        assert!(refusing.actions.refuse_new_guest_work);
        assert!(
            refusing
                .signals
                .contains(&OverloadSignal::HostOutboundBacklog)
        );
    }

    #[test]
    fn recovery_waits_for_a_full_healthy_window_and_cleared_backlog() {
        let mut controller = OverloadController::default();
        let critical = hotness(HotnessBand::Critical, 8);
        controller.observe(&critical, &backlog());
        assert_eq!(controller.level, OverloadLevel::RefusingNewWork);

        let short_healthy = controller.observe(
            &hotness(HotnessBand::Healthy, 3),
            &HostCapacitySnapshot::default(),
        );
        assert_eq!(short_healthy.level, OverloadLevel::RefusingNewWork);
        assert!(
            short_healthy
                .signals
                .contains(&OverloadSignal::HostOutboundBacklog)
        );

        let still_queued = controller.observe(&hotness(HotnessBand::Healthy, 8), &backlog());
        assert_eq!(still_queued.level, OverloadLevel::RefusingNewWork);

        let recovered = controller.observe(
            &hotness(HotnessBand::Healthy, 8),
            &HostCapacitySnapshot::default(),
        );
        assert_eq!(recovered.level, OverloadLevel::Healthy);
    }

    #[test]
    fn host_backlog_is_reported_without_creating_a_second_pressure_window() {
        let mut controller = OverloadController::default();
        let mut host = HostCapacitySnapshot::default();
        host.outbound.queued_bytes = 1;
        let report = controller.observe(&hotness(HotnessBand::Healthy, 8), &host);
        assert_eq!(report.level, OverloadLevel::Healthy);
        assert!(
            report
                .signals
                .contains(&OverloadSignal::HostOutboundBacklog)
        );
    }

    #[test]
    fn overload_report_is_json_stable_and_contains_no_session_identity() {
        let mut controller = OverloadController::default();
        let report = controller.observe(
            &hotness(HotnessBand::Warning, 3),
            &HostCapacitySnapshot::default(),
        );
        let json = serde_json::to_value(report);
        assert!(json.is_ok());
        let json = json.unwrap_or_default();
        assert_eq!(json["level"], "warning");
        assert_eq!(json["policy_version"], OVERLOAD_POLICY_VERSION);
        assert_eq!(json["actions"]["coalesce_replaceable_presence"], true);
        assert!(json.get("session_id").is_none());
    }

    #[test]
    fn zero_clone_accessors_match_latest_report_across_transitions() {
        let mut controller = OverloadController::default();
        assert_eq!(controller.level(), OverloadLevel::Healthy);
        assert_eq!(controller.actions(), OverloadLevel::Healthy.actions());
        assert_eq!(controller.report_ref(), &controller.report());

        let report = controller.observe(&hotness(HotnessBand::Critical, 8), &backlog());
        assert_eq!(controller.level(), OverloadLevel::RefusingNewWork);
        assert_eq!(controller.actions(), report.actions);
        assert_eq!(controller.report_ref(), &report);
        assert_eq!(controller.report(), report);
    }

    #[test]
    fn observability_predicates_track_levels_actions_and_backlog() {
        let mut controller = OverloadController::default();
        assert!(controller.level().is_healthy());
        assert!(!controller.is_degraded());
        assert!(!controller.is_refusing_new_work());
        assert!(!controller.actions().any_active());
        assert_eq!(controller.level().as_str(), "healthy");
        assert!(!controller.report_ref().is_degraded());
        assert!(!controller.report_ref().has_host_backlog());
        assert_eq!(controller.report_ref().signal_count(), 0);

        let warning = controller.observe(
            &hotness(HotnessBand::Warning, 3),
            &HostCapacitySnapshot::default(),
        );
        assert!(warning.is_degraded());
        assert!(!warning.has_host_backlog());
        assert_eq!(warning.signal_count(), 1);
        assert_eq!(warning.level.as_str(), "warning");
        assert!(warning.actions.any_active());
        assert!(controller.is_degraded());
        assert!(!controller.is_refusing_new_work());

        let refusing = controller.observe(&hotness(HotnessBand::Critical, 8), &backlog());
        assert!(refusing.is_degraded());
        assert!(refusing.has_host_backlog());
        assert_eq!(refusing.signal_count(), 2);
        assert_eq!(refusing.level.as_str(), "refusing_new_work");
        assert!(controller.is_refusing_new_work());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;
    use crate::world::{FiredSignal, OutboundSnapshot};

    fn band_strategy() -> impl Strategy<Value = HotnessBand> {
        prop_oneof![
            Just(HotnessBand::Healthy),
            Just(HotnessBand::Warning),
            Just(HotnessBand::Critical),
        ]
    }

    fn signal_strategy() -> impl Strategy<Value = HotnessSignal> {
        prop_oneof![
            Just(HotnessSignal::CommandRate),
            Just(HotnessSignal::QueueGrowth),
            Just(HotnessSignal::CommandLatency),
            Just(HotnessSignal::JournalLatency),
        ]
    }

    fn level_strategy() -> impl Strategy<Value = OverloadLevel> {
        prop_oneof![
            Just(OverloadLevel::Healthy),
            Just(OverloadLevel::Warning),
            Just(OverloadLevel::Critical),
            Just(OverloadLevel::RefusingNewWork),
        ]
    }

    fn step_strategy() -> impl Strategy<Value = (HotnessBand, HotnessSignal, usize, u64, u64, u64)>
    {
        (
            band_strategy(),
            signal_strategy(),
            0usize..=16,
            0u64..=3,
            0u64..=3,
            0u64..=3,
        )
    }

    proptest! {
        #[test]
        fn overload_level_actions_are_monotone_with_level_order(
            a in level_strategy(),
            b in level_strategy(),
        ) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let lo_act = lo.actions();
            let hi_act = hi.actions();
            prop_assert!(hi_act.coalesce_replaceable_presence >= lo_act.coalesce_replaceable_presence);
            prop_assert!(hi_act.bound_history >= lo_act.bound_history);
            prop_assert!(hi_act.refuse_new_guest_work >= lo_act.refuse_new_guest_work);
        }

        #[test]
        fn overload_controller_matches_reference_hysteresis_state_machine(
            steps in proptest::collection::vec(step_strategy(), 1..=32),
        ) {
            let mut controller = OverloadController::default();
            let mut expected_level = OverloadLevel::Healthy;
            let mut expected_signals: Vec<OverloadSignal> = Vec::new();

            for (band, signal, samples, queued_bytes, queued_frames, oldest_age_ms) in steps {
                let fired = if band == HotnessBand::Healthy {
                    Vec::new()
                } else {
                    vec![FiredSignal { signal, band }]
                };
                let hotness = HotnessReport {
                    band,
                    fired: fired.clone(),
                    samples,
                };
                let host = HostCapacitySnapshot {
                    outbound: OutboundSnapshot {
                        queued_bytes,
                        queued_frames,
                        ..OutboundSnapshot::default()
                    },
                    oldest_session_queued_age_ms: oldest_age_ms,
                    ..HostCapacitySnapshot::default()
                };

                let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
                let mut target = match band {
                    HotnessBand::Healthy => OverloadLevel::Healthy,
                    HotnessBand::Warning => OverloadLevel::Warning,
                    HotnessBand::Critical => OverloadLevel::Critical,
                };
                if has_backlog && target == OverloadLevel::Critical {
                    target = OverloadLevel::RefusingNewWork;
                }

                let mut step_signals: Vec<OverloadSignal> = fired
                    .iter()
                    .map(|f| OverloadSignal::WorldHotness {
                        signal: f.signal,
                        band: f.band,
                    })
                    .collect();
                if has_backlog {
                    step_signals.push(OverloadSignal::HostOutboundBacklog);
                }

                if target >= expected_level
                    || (samples >= OVERLOAD_RECOVERY_WINDOW_SAMPLES && !has_backlog)
                {
                    expected_level = target;
                    expected_signals = step_signals;
                }

                let report = controller.observe(&hotness, &host);

                prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
                prop_assert_eq!(report.level, expected_level);
                prop_assert_eq!(&report.signals, &expected_signals);
                prop_assert_eq!(report.actions, expected_level.actions());
                prop_assert_eq!(report.hotness_samples, samples);

                // Zero-clone accessors stay strictly consistent with latest report.
                prop_assert_eq!(controller.level(), report.level);
                prop_assert_eq!(controller.actions(), report.actions);
                prop_assert_eq!(controller.report_ref(), &report);
                prop_assert_eq!(controller.report(), report);
            }
        }

        #[test]
        fn overload_report_json_round_trip_preserves_exact_equality(
            band in band_strategy(),
            signal in signal_strategy(),
            samples in 0usize..=16,
            has_backlog in any::<bool>(),
        ) {
            let mut controller = OverloadController::default();
            let hotness = HotnessReport {
                band,
                fired: if band == HotnessBand::Healthy {
                    Vec::new()
                } else {
                    vec![FiredSignal { signal, band }]
                },
                samples,
            };
            let host = HostCapacitySnapshot {
                outbound: OutboundSnapshot {
                    queued_frames: u64::from(has_backlog),
                    ..OutboundSnapshot::default()
                },
                ..HostCapacitySnapshot::default()
            };
            let report = controller.observe(&hotness, &host);
            let encoded = serde_json::to_string(&report).expect("OverloadReport serializes");
            let decoded: OverloadReport =
                serde_json::from_str(&encoded).expect("OverloadReport deserializes");
            prop_assert_eq!(decoded, report);
        }
    }

    #[test]
    fn overload_serde_types_reject_unknown_fields() {
        let actions = OverloadActions::default();
        let mut actions_val = serde_json::to_value(actions).expect("serialize OverloadActions");
        assert_eq!(
            serde_json::from_value::<OverloadActions>(actions_val.clone())
                .expect("roundtrip OverloadActions"),
            actions
        );
        actions_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<OverloadActions>(actions_val)
            .expect_err("OverloadActions must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let report = OverloadReport::default();
        let mut report_val = serde_json::to_value(&report).expect("serialize OverloadReport");
        assert_eq!(
            serde_json::from_value::<OverloadReport>(report_val.clone())
                .expect("roundtrip OverloadReport"),
            report
        );
        report_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<OverloadReport>(report_val)
            .expect_err("OverloadReport must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
