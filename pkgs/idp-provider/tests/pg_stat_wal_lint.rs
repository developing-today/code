use idp_provider::pg_stat_wal_lint::{
    PgStatWalRule, WalCollector, lint_wal_collector, removed_columns_referenced,
};

fn c(name: &str, sql: &str, guard: bool, redirect: bool) -> WalCollector {
    WalCollector {
        name: name.into(),
        sql: sql.into(),
        server_version_num_guard: guard,
        pg18_uses_pg_stat_io: redirect,
    }
}

#[test]
fn guarded_redirected_collector_passes() {
    assert!(
        lint_wal_collector(&c(
            "wal",
            "SELECT wal_write, wal_sync FROM pg_stat_wal",
            true,
            true
        ))
        .is_empty()
    );
}

#[test]
fn collector_without_removed_columns_passes() {
    assert!(
        lint_wal_collector(&c(
            "wal",
            "SELECT wal_records, wal_fpi FROM pg_stat_wal",
            false,
            false
        ))
        .is_empty()
    );
}

#[test]
fn unguarded_removed_column_is_flagged() {
    let f = lint_wal_collector(&c(
        "wal",
        "SELECT wal_write_time FROM pg_stat_wal",
        false,
        false,
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == PgStatWalRule::RemovedColumnUnguarded)
    );
}

#[test]
fn guard_without_redirect_is_flagged() {
    let f = lint_wal_collector(&c("wal", "SELECT wal_sync FROM pg_stat_wal", true, false));
    assert!(
        f.iter()
            .any(|x| x.rule == PgStatWalRule::MissingPgStatIoRedirect)
    );
}

#[test]
fn every_removed_column_is_detected() {
    for col in ["wal_write", "wal_sync", "wal_write_time", "wal_sync_time"] {
        assert_eq!(
            removed_columns_referenced(&format!("SELECT {col} FROM pg_stat_wal")),
            vec![col]
        );
    }
    assert!(removed_columns_referenced("SELECT wal_records FROM pg_stat_wal").is_empty());
}
