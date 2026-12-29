//! Defensive offline-replay verification guards for `id_caps::world_manifest`.
//!
//! Covers fail-closed TOML parsing (unknown keys, mutual exclusion of
//! `module_hash` and `module_source`, unknown `role_config.schema_version`),
//! omitted-ceiling non-widening, schedule-horizon clock-skew bounds, and
//! idempotent `plan` + `apply` convergence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_caps::MAX_SCHEDULE_HORIZON_MS;
use id_caps::world_manifest::{
    ApplyStep, WorldState, apply, check_schedule_horizon, diff, parse, plan, round_trip,
};

#[test]
fn parse_fails_closed_on_unknown_keys_bad_schema_and_dual_module_sources() {
    assert!(
        parse("unknown_future_key = true\n").is_err(),
        "unknown top-level manifest keys must be rejected"
    );
    assert!(
        parse("[profile]\nunknown_limit = 10\n").is_err(),
        "unknown keys inside [profile] must be rejected"
    );
    assert!(
        parse("module_hash = \"abc123\"\nmodule_source = \"app.roc\"\n").is_err(),
        "module_hash and module_source must remain mutually exclusive"
    );
    assert!(
        parse("[role_config]\nschema_version = 99\n").is_err(),
        "unsupported role_config schema_version must fail closed at parse time"
    );
    assert!(
        parse("schedules = { \"zero\" = 0 }\n").is_err(),
        "schedule with zero fire timestamp must be rejected"
    );
}

#[test]
fn omitted_ceiling_never_widens_live_ceiling_on_replay() {
    let manifest = parse("grants = [\"chat.say\"]\n").expect("minimal manifest must parse");
    let mut state = WorldState {
        ceiling: Some(vec!["chat.say".to_owned()]),
        ..WorldState::default()
    };

    let steps = plan(&manifest, &state);
    assert!(
        !steps
            .iter()
            .any(|s| matches!(s, ApplyStep::SetCeiling { .. })),
        "omitted ceiling field must not plan a SetCeiling step"
    );

    let applied = apply(&steps, &mut state).expect("apply must succeed");
    assert_eq!(applied, steps.len());
    assert_eq!(
        state.ceiling,
        Some(vec!["chat.say".to_owned()]),
        "live ceiling must remain narrowed when manifest omits ceiling"
    );
}

#[test]
fn schedule_horizon_enforces_upper_bound_without_overflow() {
    let now_ms = 1_700_000_000_000_u64;
    let at_limit = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
    let ok_step = vec![ApplyStep::ScheduleAt {
        id: "at-horizon".to_owned(),
        at_ms: at_limit,
    }];
    assert!(
        check_schedule_horizon(&ok_step, now_ms).is_ok(),
        "schedule exactly at MAX_SCHEDULE_HORIZON_MS must be accepted"
    );

    let beyond_limit = vec![ApplyStep::ScheduleAt {
        id: "past-horizon".to_owned(),
        at_ms: at_limit + 1,
    }];
    assert!(
        check_schedule_horizon(&beyond_limit, now_ms).is_err(),
        "schedule exceeding MAX_SCHEDULE_HORIZON_MS must be rejected"
    );

    let saturated_steps = vec![ApplyStep::ScheduleAt {
        id: "max-u64".to_owned(),
        at_ms: u64::MAX,
    }];
    assert!(
        check_schedule_horizon(&saturated_steps, u64::MAX - 10).is_ok(),
        "horizon arithmetic must saturate rather than wrap on extreme clock values"
    );
}

#[test]
fn plan_and_apply_converge_idempotently_to_no_drift() {
    let toml_doc = r#"
module_hash = "deadbeef01"
seed = 77
grants = ["chat.say", "time.now"]
ceiling = ["chat.say", "time.now", "records.read"]
schedules = { "tick" = 1800000000000 }
"#;
    let manifest = parse(toml_doc).expect("valid manifest must parse");
    assert_eq!(
        round_trip(&manifest).expect("round_trip must succeed"),
        manifest
    );

    let mut state = WorldState::default();
    let first_plan = plan(&manifest, &state);
    assert!(!first_plan.is_empty());
    apply(&first_plan, &mut state).expect("first apply must succeed");

    assert!(
        plan(&manifest, &state).is_empty(),
        "re-planning after apply must yield zero steps"
    );
    assert_eq!(
        diff(&manifest, &state),
        "no drift",
        "diff after convergence must report no drift"
    );
}
