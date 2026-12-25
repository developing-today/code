#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::schema::{
    FINISH_RUN, PRUNE_STALE, SCHEMA, START_RUN, UPSERT_APP, UPSERT_INSTALLATION, UPSERT_ORG,
};

#[test]
fn schema_ddl_and_dml_statements_are_well_formed() {
    assert!(!SCHEMA.is_empty());
    assert!(SCHEMA.iter().all(|stmt| !stmt.trim().is_empty()));
    assert!(START_RUN.contains("INSERT"));
    assert!(FINISH_RUN.contains("UPDATE"));
    assert!(UPSERT_APP.contains("INSERT"));
    assert!(UPSERT_ORG.contains("INSERT"));
    assert!(UPSERT_INSTALLATION.contains("installations"));
    assert!(PRUNE_STALE.contains("DELETE FROM installations"));
}
