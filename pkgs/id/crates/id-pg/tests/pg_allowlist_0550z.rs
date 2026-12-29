//! Regression tests for PostgREST collection allowlist validation,
//! reserved parameter rejection, and row-cap lookup in `id-pg` (#5805, #13760, #14795).

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn valid_collection() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "world_items".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "title".to_owned(),
                filterable: true,
                orderable: false,
            },
            ColumnDecl {
                name: "created_at".to_owned(),
                filterable: false,
                orderable: true,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn valid_allowlist_validates_and_preserves_column_order_and_flags() {
    let allowlist = valid_collection();
    assert_eq!(allowlist.validate(), Ok(()));
    assert_eq!(allowlist.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(DEFAULT_MAX_LIMIT, 500);

    assert_eq!(
        allowlist.declared_column_names(),
        vec!["id", "title", "created_at"]
    );
    assert!(allowlist.is_declared("id"));
    assert!(allowlist.is_filterable("title"));
    assert!(!allowlist.is_orderable("title"));
    assert!(!allowlist.is_filterable("created_at"));
    assert!(allowlist.is_orderable("created_at"));

    // Withheld or nonexistent columns are indistinguishable and never filterable/orderable.
    assert!(!allowlist.is_declared("secret_hash"));
    assert!(!allowlist.is_filterable("secret_hash"));
    assert!(!allowlist.is_orderable("secret_hash"));
    assert!(allowlist.column("secret_hash").is_none());

    let mut capped = valid_collection();
    capped.max_limit = Some(125);
    assert_eq!(capped.effective_max_limit(), 125);
}

#[test]
fn validate_rejects_non_plain_schema_and_relation_identifiers() {
    for bad in ["", "1bad", "public;drop", "a.b", "has space", "a-b"] {
        let mut bad_schema = valid_collection();
        bad_schema.schema = bad.to_owned();
        assert!(bad_schema.validate().is_err());

        let mut bad_relation = valid_collection();
        bad_relation.relation = bad.to_owned();
        assert!(bad_relation.validate().is_err());
    }
}

#[test]
fn validate_rejects_reserved_postgrest_parameter_column_names() {
    let reserved = [
        "select",
        "order",
        "limit",
        "offset",
        "or",
        "and",
        "not",
        "columns",
        "on_conflict",
    ];
    for name in reserved {
        let mut allowlist = valid_collection();
        allowlist.columns.push(ColumnDecl {
            name: name.to_owned(),
            filterable: true,
            orderable: true,
        });
        assert!(allowlist.validate().is_err());
    }
}

#[test]
fn validate_rejects_duplicate_columns_and_invalid_unique_keys() {
    // Duplicate declared column
    let mut dup_col = valid_collection();
    dup_col.columns.push(ColumnDecl {
        name: "title".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    // Empty unique_key breaks total ordering / keyset pagination (#14795)
    let mut empty_key = valid_collection();
    empty_key.unique_key.clear();
    assert!(empty_key.validate().is_err());

    // Undeclared unique_key column
    let mut undeclared_key = valid_collection();
    undeclared_key.unique_key = vec!["missing_col".to_owned()];
    assert!(undeclared_key.validate().is_err());

    // Duplicate unique_key entry
    let mut dup_key = valid_collection();
    dup_key.unique_key = vec!["id".to_owned(), "id".to_owned()];
    assert!(dup_key.validate().is_err());
}
