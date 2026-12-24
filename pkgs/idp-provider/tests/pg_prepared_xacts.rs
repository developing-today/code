//! PostgreSQL prepared-transaction alerting and preflight tests
//! (code#24957).
//!
//! Oracle: the rules modelled in `idp_provider::prepared_xacts` —
//! age is `now() - prepared`, warn/critical thresholds page on the
//! oldest unresolved prepared transaction first, and a standby's
//! `max_prepared_transactions` must be >= the primary's or replay
//! of a prepared transaction fails.

use idp_provider::prepared_xacts::{
    AlertLevel, PreflightError, PreparedXact, Thresholds, assess, check_preflight,
    two_phase_enabled, worst_level,
};

const NOW: i64 = 1_700_100_000;

fn xact(gid: &str, age_seconds: i64) -> PreparedXact {
    PreparedXact {
        transaction_id: 1000 + age_seconds as u32,
        gid: gid.into(),
        prepared_unix: NOW - age_seconds,
        owner: "app".into(),
        database: "prod".into(),
    }
}

#[test]
fn age_is_now_minus_prepared_and_never_negative() {
    assert_eq!(xact("g1", 600).age_seconds(NOW), 600);
    // Clock skew: a prepared timestamp in the future reads as 0.
    let future = PreparedXact {
        prepared_unix: NOW + 60,
        ..xact("g2", 0)
    };
    assert_eq!(future.age_seconds(NOW), 0);
}

#[test]
fn thresholds_warn_then_critical_at_their_boundaries() {
    let t = Thresholds::default();
    assert_eq!(t.level_for_age(t.warn_seconds - 1), AlertLevel::Ok);
    assert_eq!(t.level_for_age(t.warn_seconds), AlertLevel::Warn);
    assert_eq!(t.level_for_age(t.critical_seconds - 1), AlertLevel::Warn);
    assert_eq!(t.level_for_age(t.critical_seconds), AlertLevel::Critical);
}

#[test]
fn assessment_is_oldest_first_and_reports_the_worst_level() {
    let alerts = assess(
        &[xact("young", 60), xact("old", 90_000), xact("mid", 7_200)],
        NOW,
        Thresholds::default(),
    );
    let gids: Vec<&str> = alerts.iter().map(|a| a.gid.as_str()).collect();
    assert_eq!(gids, ["old", "mid", "young"]);
    assert_eq!(alerts[0].level, AlertLevel::Critical);
    assert_eq!(alerts[1].level, AlertLevel::Warn);
    assert_eq!(alerts[2].level, AlertLevel::Ok);
    assert_eq!(worst_level(&alerts), AlertLevel::Critical);
    assert_eq!(worst_level(&[]), AlertLevel::Ok);
}

#[test]
fn preflight_requires_standby_at_least_primary() {
    // Equal is sufficient; above is fine.
    assert_eq!(check_preflight(10, 10), Ok(()));
    assert_eq!(check_preflight(10, 25), Ok(()));
    // Below fails, naming both settings.
    assert_eq!(
        check_preflight(10, 5),
        Err(PreflightError::StandbyBelowPrimary {
            primary: 10,
            standby: 5
        })
    );
    // A primary with two-phase commit disabled prepares nothing, so
    // a zero standby still passes the comparison.
    assert_eq!(check_preflight(0, 0), Ok(()));
}

#[test]
fn zero_max_prepared_transactions_disables_two_phase_commit() {
    assert!(!two_phase_enabled(0));
    assert!(two_phase_enabled(1));
}
