//! Contract tests for `id-pg` collection allowlist identifier hygiene,
//! validation invariants, row-cap defaults, and strict serde decoding (Refs #13760).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn base_allowlist() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "items".to_owned(),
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
                name: "updated_at".to_owned(),
                filterable: false,
                orderable: true,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn identifier_and_reserved_param_checks_reject_unsafe_or_directive_names() {
    // The identifier helpers are not re-exported at the crate root on
    // current main; CollectionAllowlist::validate() is the public surface
    // that enforces them (schema/relation via is_plain_identifier, column
    // names via is_usable_field_name), so the checks run through it.
    fn with_relation(relation: &str) -> CollectionAllowlist {
        let mut allowlist = base_allowlist();
        allowlist.relation = relation.to_owned();
        allowlist
    }
    fn with_column(name: &str) -> CollectionAllowlist {
        let mut allowlist = base_allowlist();
        allowlist.columns.push(ColumnDecl {
            name: name.to_owned(),
            filterable: false,
            orderable: false,
        });
        allowlist
    }

    assert!(with_relation("items").validate().is_ok());
    assert!(with_relation("_internal_2").validate().is_ok());
    assert!(with_relation("").validate().is_err());
    assert!(with_relation("2fast").validate().is_err());
    assert!(with_relation("a,b").validate().is_err());
    assert!(with_relation("a(b)").validate().is_err());
    assert!(with_relation("a b").validate().is_err());
    assert!(with_relation("public.items").validate().is_err());

    // The reserved PostgREST parameter names (production
    // RESERVED_PARAM_NAMES): plain identifiers as relation names, but
    // never usable as field names.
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
        assert!(with_relation(reserved).validate().is_ok());
        assert!(with_column(reserved).validate().is_err());
    }
    assert!(with_column("created_at").validate().is_ok());
}

#[test]
fn allowlist_validation_enforces_schema_relation_columns_and_unique_key() {
    let valid = base_allowlist();
    assert!(valid.validate().is_ok());
    assert_eq!(valid.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(
        valid.declared_column_names(),
        vec!["id", "title", "updated_at"]
    );
    assert!(valid.is_declared("title"));
    assert!(!valid.is_declared("secret_col"));
    assert!(valid.is_filterable("title"));
    assert!(!valid.is_orderable("title"));
    assert!(!valid.is_filterable("updated_at"));
    assert!(valid.is_orderable("updated_at"));

    let mut custom_cap = base_allowlist();
    custom_cap.max_limit = Some(125);
    assert_eq!(custom_cap.effective_max_limit(), 125);

    let mut bad_schema = base_allowlist();
    bad_schema.schema = "bad-schema".to_owned();
    assert!(bad_schema.validate().is_err());

    let mut bad_relation = base_allowlist();
    bad_relation.relation = "items;drop".to_owned();
    assert!(bad_relation.validate().is_err());

    let mut reserved_col = base_allowlist();
    reserved_col.columns.push(ColumnDecl {
        name: "select".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(reserved_col.validate().is_err());

    let mut dup_col = base_allowlist();
    dup_col.columns.push(ColumnDecl {
        name: "title".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    let mut empty_key = base_allowlist();
    empty_key.unique_key.clear();
    assert!(empty_key.validate().is_err());

    let mut undeclared_key = base_allowlist();
    undeclared_key.unique_key = vec!["missing_id".to_owned()];
    assert!(undeclared_key.validate().is_err());

    let mut dup_key = base_allowlist();
    dup_key.unique_key = vec!["id".to_owned(), "id".to_owned()];
    assert!(dup_key.validate().is_err());
}

#[test]
fn allowlist_serde_denies_unknown_fields_and_roundtrips_cleanly() {
    let valid = base_allowlist();
    let json = serde_json::to_string(&valid).unwrap();
    let restored: CollectionAllowlist = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, valid);

    let with_extra = r#"{
        "schema": "public",
        "relation": "items",
        "columns": [{"name": "id", "filterable": true, "orderable": true}],
        "unique_key": ["id"],
        "unexpected": true
    }"#;
    assert!(serde_json::from_str::<CollectionAllowlist>(with_extra).is_err());
}
