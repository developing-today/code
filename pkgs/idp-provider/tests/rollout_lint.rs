use idp_provider::rollout_lint::{Budget, RolloutRule, RolloutSpec, lint_rollout, lint_rollouts};

fn spec(
    name: &str,
    replicas: i32,
    surge: Option<Budget>,
    unavail: Option<Budget>,
    deadline: Option<i64>,
    min_ready: i64,
) -> RolloutSpec {
    RolloutSpec {
        name: name.into(),
        replicas,
        max_surge: surge,
        max_unavailable: unavail,
        progress_deadline_seconds: deadline,
        min_ready_seconds: min_ready,
    }
}

#[test]
fn percent_budgets_resolve_against_replicas() {
    assert_eq!(Budget::Percent(25).resolve(8), 2);
    assert_eq!(Budget::Percent(25).resolve(3), 0);
    assert_eq!(Budget::Pods(2).resolve(3), 2);
}

#[test]
fn compliant_rollout_passes() {
    let s = spec(
        "web",
        4,
        Some(Budget::Pods(1)),
        Some(Budget::Percent(25)),
        Some(600),
        10,
    );
    assert!(lint_rollout(&s).is_empty());
}

#[test]
fn implicit_budget_is_flagged() {
    let s = spec("web", 4, None, Some(Budget::Pods(1)), Some(600), 0);
    let f = lint_rollout(&s);
    assert!(f.iter().any(|x| x.rule == RolloutRule::BudgetNotExplicit));
}

#[test]
fn both_zero_budgets_deadlock() {
    let s = spec(
        "web",
        3,
        Some(Budget::Percent(25)),
        Some(Budget::Percent(25)),
        Some(600),
        0,
    );
    let f = lint_rollout(&s);
    assert!(f.iter().any(|x| x.rule == RolloutRule::BothBudgetsZero));
}

#[test]
fn missing_progress_deadline_is_flagged() {
    let s = spec(
        "web",
        4,
        Some(Budget::Pods(1)),
        Some(Budget::Pods(1)),
        None,
        0,
    );
    let f = lint_rollout(&s);
    assert!(
        f.iter()
            .any(|x| x.rule == RolloutRule::MissingOrInvalidProgressDeadline)
    );
}

#[test]
fn deadline_must_exceed_min_ready() {
    let s = spec(
        "web",
        4,
        Some(Budget::Pods(1)),
        Some(Budget::Pods(1)),
        Some(30),
        30,
    );
    let f = lint_rollout(&s);
    assert!(
        f.iter()
            .any(|x| x.rule == RolloutRule::DeadlineNotAfterMinReady)
    );
    assert_eq!(lint_rollouts(&[s]).len(), 1);
}
