//! Tests for the PostgreSQL event-trigger migration-safety
//! checklist (code#25253).
//!
//! Named oracles: the issue's four checks — coverage of the
//! `login` / `ddl_command_end` / `sql_drop` events, a standby
//! read-only guard built on `pg_is_in_recovery()` in every
//! trigger function, `pg_event_trigger_dropped_objects()` usage
//! in the `sql_drop` function, and an `event_triggers = false`
//! recovery drill shipped with the bundle.

use idp_provider::pg_event_trigger_lint::{Bundle, EventKind, Problem, TriggerDef, check};

fn trigger(name: &str, event: EventKind, body: &str) -> TriggerDef {
    TriggerDef {
        name: name.to_string(),
        event,
        function_body: body.to_string(),
    }
}

fn compliant_bundle() -> Bundle {
    Bundle {
        triggers: vec![
            trigger(
                "audit_login",
                EventKind::Login,
                "BEGIN IF pg_is_in_recovery() THEN RETURN; END IF; \
                 INSERT INTO login_audit VALUES (session_user, now()); END",
            ),
            trigger(
                "audit_ddl",
                EventKind::DdlCommandEnd,
                "BEGIN IF NOT pg_is_in_recovery() THEN \
                 INSERT INTO ddl_audit SELECT * FROM pg_event_trigger_ddl_commands(); \
                 END IF; END",
            ),
            trigger(
                "audit_drop",
                EventKind::SqlDrop,
                "BEGIN IF pg_is_in_recovery() = false THEN \
                 INSERT INTO drop_audit SELECT objid::text \
                 FROM pg_event_trigger_dropped_objects(); END IF; END",
            ),
        ],
        recovery_sql: vec![
            "SET event_triggers = false; -- repair drill: fix or drop the broken trigger"
                .to_string(),
        ],
    }
}

#[test]
fn compliant_bundle_passes() {
    assert_eq!(check(&compliant_bundle()), vec![]);
}

#[test]
fn missing_event_is_flagged() {
    let mut bundle = compliant_bundle();
    bundle.triggers.retain(|t| t.event != EventKind::Login);
    assert_eq!(
        check(&bundle),
        vec![Problem::MissingEvent(EventKind::Login)]
    );
    // And each required event is named in SQL form for the report.
    assert_eq!(EventKind::Login.as_sql(), "login");
    assert_eq!(EventKind::DdlCommandEnd.as_sql(), "ddl_command_end");
    assert_eq!(EventKind::SqlDrop.as_sql(), "sql_drop");
}

#[test]
fn empty_bundle_fails_coverage_and_drill() {
    let problems = check(&Bundle::default());
    assert_eq!(
        problems,
        vec![
            Problem::MissingEvent(EventKind::Login),
            Problem::MissingEvent(EventKind::DdlCommandEnd),
            Problem::MissingEvent(EventKind::SqlDrop),
            Problem::MissingRecoveryDrill,
        ]
    );
}

#[test]
fn trigger_without_standby_guard_is_flagged() {
    let mut bundle = compliant_bundle();
    bundle.triggers[0].function_body =
        "BEGIN INSERT INTO login_audit VALUES (session_user, now()); END".to_string();
    assert_eq!(
        check(&bundle),
        vec![Problem::MissingStandbyGuard("audit_login".to_string())]
    );
}

#[test]
fn positive_test_without_return_is_not_a_guard() {
    // Merely testing pg_is_in_recovery() and carrying on (or
    // using it for the opposite branch) does not refuse work on
    // a standby.
    let mut bundle = compliant_bundle();
    bundle.triggers[0].function_body =
        "BEGIN IF pg_is_in_recovery() THEN RAISE NOTICE 'standby'; END IF; \
         INSERT INTO login_audit VALUES (session_user, now()); END"
            .to_string();
    assert_eq!(
        check(&bundle),
        vec![Problem::MissingStandbyGuard("audit_login".to_string())]
    );
}

#[test]
fn guard_shapes_are_all_accepted() {
    for body in [
        "IF NOT pg_is_in_recovery() THEN PERFORM 1; END IF",
        "IF pg_is_in_recovery() = false THEN PERFORM 1; END IF",
        "IF pg_is_in_recovery() IS FALSE THEN PERFORM 1; END IF",
        "IF pg_is_in_recovery() THEN RETURN; END IF; PERFORM 1",
        "if  pg_is_in_recovery()\nthen return; end if; perform 1",
    ] {
        let mut bundle = compliant_bundle();
        bundle.triggers[0].function_body = body.to_string();
        assert_eq!(check(&bundle), vec![], "guard shape must pass: {body}");
    }
}

#[test]
fn sql_drop_without_dropped_objects_is_flagged() {
    let mut bundle = compliant_bundle();
    bundle.triggers[2].function_body =
        "BEGIN IF NOT pg_is_in_recovery() THEN RAISE NOTICE 'dropped'; END IF; END".to_string();
    assert_eq!(
        check(&bundle),
        vec![Problem::SqlDropWithoutDroppedObjects(
            "audit_drop".to_string()
        )]
    );
}

#[test]
fn dropped_objects_in_other_triggers_does_not_count() {
    // The call must be in the sql_drop function itself.
    let mut bundle = compliant_bundle();
    bundle.triggers[2].function_body =
        "BEGIN IF NOT pg_is_in_recovery() THEN RAISE NOTICE 'dropped'; END IF; END".to_string();
    bundle.triggers[1].function_body = format!(
        "{} -- pg_event_trigger_dropped_objects()",
        bundle.triggers[1].function_body
    );
    assert!(
        check(&bundle).contains(&Problem::SqlDropWithoutDroppedObjects(
            "audit_drop".to_string()
        ))
    );
}

#[test]
fn missing_recovery_drill_is_flagged() {
    let mut bundle = compliant_bundle();
    bundle.recovery_sql = vec!["DROP EVENT TRIGGER audit_login;".to_string()];
    assert_eq!(check(&bundle), vec![Problem::MissingRecoveryDrill]);
}

#[test]
fn recovery_drill_spellings_are_accepted() {
    for sql in [
        "SET event_triggers = false;",
        "set event_triggers to off",
        "SET SESSION event_triggers = OFF;",
    ] {
        let mut bundle = compliant_bundle();
        bundle.recovery_sql = vec![sql.to_string()];
        assert_eq!(check(&bundle), vec![], "drill spelling must pass: {sql}");
    }
    // Merely mentioning the GUC without disabling it is no drill.
    let mut bundle = compliant_bundle();
    bundle.recovery_sql = vec!["SHOW event_triggers;".to_string()];
    assert_eq!(check(&bundle), vec![Problem::MissingRecoveryDrill]);
}
