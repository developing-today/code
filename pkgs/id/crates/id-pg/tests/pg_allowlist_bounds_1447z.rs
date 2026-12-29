//! Integration tests for `id_pg::CollectionAllowlist` schema/relation/column
//! validation, PostgREST reserved parameter rejection, unique-key invariants,
//! and row-cap defaults (`Refs #5805`, `#13760`).

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn sample_allowlist() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "events".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "created_at".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "payload".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn valid_allowlist_applies_default_limit_and_column_lookup_flags() {
    let mut list = sample_allowlist();
    assert_eq!(list.validate(), Ok(()));
    assert_eq!(list.effective_max_limit(), DEFAULT_MAX_LIMIT);

    list.max_limit = Some(125);
    assert_eq!(list.effective_max_limit(), 125);

    assert!(list.is_declared("id"));
    assert!(list.is_filterable("created_at"));
    assert!(list.is_orderable("created_at"));
    assert!(list.is_declared("payload"));
    assert!(!list.is_filterable("payload"));
    assert!(!list.is_orderable("payload"));
    assert!(!list.is_declared("withheld_secret"));
    assert!(list.column("withheld_secret").is_none());
}

#[test]
fn validation_rejects_unsafe_identifiers_reserved_params_and_broken_unique_keys() {
    // Invalid schema / relation identifiers.
    let mut bad_schema = sample_allowlist();
    bad_schema.schema = "public;drop".to_owned();
    assert!(bad_schema.validate().is_err());

    let mut bad_rel = sample_allowlist();
    bad_rel.relation = "9_starts_with_digit".to_owned();
    assert!(bad_rel.validate().is_err());

    // Reserved PostgREST parameter names cannot be declared as columns.
    for reserved in [
        "select",
        "order",
        "limit",
        "offset",
        "or",
        "and",
        "not",
        "columns",
        "on_conflict",
    ] {
        let mut with_reserved = sample_allowlist();
        with_reserved.columns.push(ColumnDecl {
            name: reserved.to_owned(),
            filterable: true,
            orderable: false,
        });
        assert!(
            with_reserved.validate().is_err(),
            "reserved PostgREST parameter {reserved} must be rejected"
        );
    }

    // Duplicate declared column.
    let mut dup_col = sample_allowlist();
    dup_col.columns.push(ColumnDecl {
        name: "id".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    // Empty unique_key, undeclared unique_key, and duplicate unique_key.
    let mut empty_key = sample_allowlist();
    empty_key.unique_key.clear();
    assert!(empty_key.validate().is_err());

    let mut unknown_key = sample_allowlist();
    unknown_key.unique_key = vec!["nonexistent".to_owned()];
    assert!(unknown_key.validate().is_err());

    let mut dup_key = sample_allowlist();
    dup_key.unique_key = vec!["id".to_owned(), "id".to_owned()];
    assert!(dup_key.validate().is_err());
}
