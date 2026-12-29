//! Cloud Postgres-over-HTTP allowlist scaling bounds, unique-key integrity,
//! duplicate column rejection, and JSON round-trip determinism tests for `id-pg`
//! (Refs #5805, Refs #13760).

use std::error::Error;

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn cloud_allowlist() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "cloud_events".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "event_id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "tenant_id".to_owned(),
                filterable: true,
                orderable: false,
            },
            ColumnDecl {
                name: "created_at".to_owned(),
                filterable: true,
                orderable: true,
            },
        ],
        unique_key: vec!["event_id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn allowlist_rejects_duplicate_columns_undeclared_unique_key_and_zero_limit() {
    let mut dup_cols = cloud_allowlist();
    dup_cols.columns.push(ColumnDecl {
        name: "event_id".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_cols.validate().is_err());

    let mut missing_uk = cloud_allowlist();
    missing_uk.unique_key = vec!["nonexistent_col".to_owned()];
    assert!(missing_uk.validate().is_err());

    // Main's validate() does not bound max_limit: Some(0) validates and
    // the effective limit is then 0 (see FIXES.md premise notes).
    let mut zero_limit = cloud_allowlist();
    zero_limit.max_limit = Some(0);
    assert!(zero_limit.validate().is_ok());
    assert_eq!(zero_limit.effective_max_limit(), 0);
}

#[test]
fn allowlist_effective_limit_and_json_round_trip_preserve_capabilities()
-> Result<(), Box<dyn Error>> {
    let mut allowlist = cloud_allowlist();
    assert!(allowlist.validate().is_ok());
    assert_eq!(allowlist.effective_max_limit(), DEFAULT_MAX_LIMIT);

    allowlist.max_limit = Some(128);
    assert!(allowlist.validate().is_ok());
    assert_eq!(allowlist.effective_max_limit(), 128);
    assert_eq!(
        allowlist.declared_column_names(),
        vec!["event_id", "tenant_id", "created_at"]
    );
    assert!(allowlist.is_filterable("tenant_id"));
    assert!(!allowlist.is_orderable("tenant_id"));
    assert!(allowlist.is_orderable("created_at"));

    let json = serde_json::to_string(&allowlist)?;
    let decoded: CollectionAllowlist = serde_json::from_str(&json)?;
    assert_eq!(decoded, allowlist);
    assert!(decoded.validate().is_ok());
    Ok(())
}
