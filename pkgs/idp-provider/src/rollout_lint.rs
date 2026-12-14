//! Kubernetes Deployment rollout budget lint (issue #25386).
//!
//! Oracles: the apps/v1 Deployment contract — `maxSurge` and
//! `maxUnavailable` may not both be zero (the rollout could
//! neither add nor remove a pod and would deadlock), percentages
//! resolve against the replica count (25% of 3 rounds to a whole
//! pod budget that must still move), and a rollout whose
//! `progressDeadlineSeconds` does not exceed `minReadySeconds`
//! can be declared failed before a new pod is even counted
//! ready. An explicit budget is required: the API defaults
//! (25%/25%) are invisible to review.

/// An int-or-percentage budget value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Budget {
    Pods(i32),
    Percent(i32),
}

impl Budget {
    /// Resolve to a whole-pod count against `replicas`
    /// (percentages round down, as the controller does for
    /// maxUnavailable; surge uses the same floor here so the
    /// both-zero check is conservative).
    #[must_use]
    pub fn resolve(self, replicas: i32) -> i32 {
        match self {
            Budget::Pods(n) => n,
            Budget::Percent(p) => replicas * p / 100,
        }
    }
}

/// One Deployment's rollout strategy, reduced to the budget.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RolloutSpec {
    pub name: String,
    pub replicas: i32,
    pub max_surge: Option<Budget>,
    pub max_unavailable: Option<Budget>,
    pub progress_deadline_seconds: Option<i64>,
    pub min_ready_seconds: i64,
}

/// The budget rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RolloutRule {
    /// A budget field is unset and falls back to API defaults.
    BudgetNotExplicit,
    /// Surge and unavailable both resolve to zero pods.
    BothBudgetsZero,
    /// No progress deadline, or a non-positive one.
    MissingOrInvalidProgressDeadline,
    /// Progress deadline does not exceed minReadySeconds.
    DeadlineNotAfterMinReady,
}

/// One budget violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RolloutFinding {
    pub rule: RolloutRule,
    pub detail: String,
}

/// Lint one Deployment rollout strategy.
#[must_use]
pub fn lint_rollout(spec: &RolloutSpec) -> Vec<RolloutFinding> {
    let mut out = Vec::new();
    if spec.max_surge.is_none() || spec.max_unavailable.is_none() {
        out.push(RolloutFinding {
            rule: RolloutRule::BudgetNotExplicit,
            detail: format!(
                "{}: maxSurge/maxUnavailable must both be explicit",
                spec.name
            ),
        });
    } else if spec.max_surge.unwrap().resolve(spec.replicas) == 0
        && spec.max_unavailable.unwrap().resolve(spec.replicas) == 0
    {
        out.push(RolloutFinding {
            rule: RolloutRule::BothBudgetsZero,
            detail: format!(
                "{}: maxSurge and maxUnavailable both resolve to 0 pods; the rollout deadlocks",
                spec.name
            ),
        });
    }
    match spec.progress_deadline_seconds {
        Some(d) if d > 0 => {
            if d <= spec.min_ready_seconds {
                out.push(RolloutFinding {
                    rule: RolloutRule::DeadlineNotAfterMinReady,
                    detail: format!(
                        "{}: progressDeadlineSeconds {d} does not exceed minReadySeconds {}",
                        spec.name, spec.min_ready_seconds
                    ),
                });
            }
        }
        other => out.push(RolloutFinding {
            rule: RolloutRule::MissingOrInvalidProgressDeadline,
            detail: format!(
                "{}: progressDeadlineSeconds is {other:?}; a rollout needs a positive deadline",
                spec.name
            ),
        }),
    }
    out
}

/// Lint every Deployment; an empty result is a compliant set.
#[must_use]
pub fn lint_rollouts(specs: &[RolloutSpec]) -> Vec<RolloutFinding> {
    specs.iter().flat_map(lint_rollout).collect()
}
