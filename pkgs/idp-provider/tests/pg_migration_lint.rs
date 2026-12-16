//! PostgreSQL migration lint vectors (code#24903): DDL needs a
//! prior bounded `SET LOCAL lock_timeout` in the same transaction;
//! plain `CREATE INDEX` on existing tables yields to CONCURRENTLY;
//! CHECK/FK additions use NOT VALID + VALIDATE CONSTRAINT.

use idp_provider::pg_migration_lint::{MigrationRule, lint_migration};

fn rules(sql: &str) -> Vec<MigrationRule> {
    lint_migration(sql).into_iter().map(|f| f.rule).collect()
}

#[test]
fn ddl_without_lock_timeout_is_flagged() {
    let m = "BEGIN;\nALTER TABLE t ADD COLUMN c int;\nCOMMIT;";
    assert_eq!(rules(m), vec![MigrationRule::MissingLockTimeout]);
}

#[test]
fn ddl_with_bounded_lock_timeout_passes_and_resets_per_transaction() {
    let ok = "BEGIN;\nSET LOCAL lock_timeout = '5s';\nALTER TABLE t ADD COLUMN c int;\nCOMMIT;";
    assert!(lint_migration(ok).is_empty());
    // A new transaction must set it again.
    let m = "BEGIN;\nSET LOCAL lock_timeout = '5s';\nALTER TABLE t ADD COLUMN c int;\nCOMMIT;\nBEGIN;\nALTER TABLE t DROP COLUMN c;\nCOMMIT;";
    assert_eq!(rules(m), vec![MigrationRule::MissingLockTimeout]);
    // Zero / disabled are unbounded and do not count.
    let zero = "SET LOCAL lock_timeout = 0;\nALTER TABLE t ADD COLUMN c int;";
    assert_eq!(rules(zero), vec![MigrationRule::MissingLockTimeout]);
}

#[test]
fn plain_create_index_on_existing_table_is_flagged_concurrently_passes() {
    let flagged = "SET LOCAL lock_timeout = '5s';\nCREATE INDEX i ON existing_t (c);";
    assert_eq!(rules(flagged), vec![MigrationRule::PlainCreateIndex]);
    let ok = "SET LOCAL lock_timeout = '5s';\nCREATE INDEX CONCURRENTLY i ON existing_t (c);";
    assert!(lint_migration(ok).is_empty());
    // An index on a table created in the same migration is not an
    // existing-table build.
    let new_table =
        "SET LOCAL lock_timeout = '5s';\nCREATE TABLE new_t (c int);\nCREATE INDEX i ON new_t (c);";
    assert!(lint_migration(new_table).is_empty());
}

#[test]
fn check_and_fk_without_not_valid_are_flagged() {
    let m = "SET LOCAL lock_timeout = '5s';\nALTER TABLE t ADD CHECK (c > 0);\nALTER TABLE u ADD CONSTRAINT fk FOREIGN KEY (t_id) REFERENCES t (id);";
    assert_eq!(
        rules(m),
        vec![
            MigrationRule::CheckWithoutNotValid,
            MigrationRule::ForeignKeyWithoutNotValid
        ]
    );
}

#[test]
fn not_valid_requires_a_later_validate_constraint() {
    let missing =
        "SET LOCAL lock_timeout = '5s';\nALTER TABLE t ADD CONSTRAINT ck CHECK (c > 0) NOT VALID;";
    assert_eq!(
        rules(missing),
        vec![MigrationRule::MissingValidateConstraint]
    );
    let ok = "SET LOCAL lock_timeout = '5s';\nALTER TABLE t ADD CONSTRAINT ck CHECK (c > 0) NOT VALID;\nALTER TABLE t VALIDATE CONSTRAINT ck;";
    assert!(lint_migration(ok).is_empty());
}

#[test]
fn non_ddl_and_comments_do_not_trip_the_lint() {
    let m = "-- ALTER TABLE fake ADD COLUMN x int;\nINSERT INTO t VALUES (1);\nSELECT 1;";
    assert!(lint_migration(m).is_empty());
}
