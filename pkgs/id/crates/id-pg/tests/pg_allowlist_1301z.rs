//! Contract tests for `id-pg` `CollectionAllowlist` validation, PostgREST
//! directive hygiene, unique-key pagination invariants, and row-cap lookup.

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn sample_allowlist() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "tasks".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "created_at".to_owned(),
                filterable: false,
                orderable: true,
            },
            ColumnDecl {
                name: "status".to_owned(),
                filterable: true,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn effective_max_limit_and_column_lookup_predicates_match_declarations() {
    let mut list = sample_allowlist();
    assert_eq!(list.validate(), Ok(()));
    assert_eq!(list.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(
        list.declared_column_names(),
        vec!["id", "created_at", "status"]
    );

    assert!(list.is_declared("id"));
    assert!(list.is_filterable("id"));
    assert!(list.is_orderable("id"));

    assert!(list.is_declared("created_at"));
    assert!(!list.is_filterable("created_at"));
    assert!(list.is_orderable("created_at"));

    assert!(list.is_declared("status"));
    assert!(list.is_filterable("status"));
    assert!(!list.is_orderable("status"));

    assert!(!list.is_declared("secret_token"));
    assert!(!list.is_filterable("secret_token"));
    assert!(!list.is_orderable("secret_token"));
    assert!(list.column("secret_token").is_none());

    list.max_limit = Some(125);
    assert_eq!(list.effective_max_limit(), 125);
}

#[test]
fn validate_rejects_all_reserved_postgrest_directive_column_names() {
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
        let mut list = sample_allowlist();
        list.columns.push(ColumnDecl {
            name: name.to_owned(),
            filterable: true,
            orderable: true,
        });
        let result = list.validate();
        assert!(result.is_err(), "reserved column {name} must be rejected");
        if let Err(msg) = result {
            assert!(msg.contains(name), "error should mention {name}: {msg}");
        }
    }
}

#[test]
fn validate_rejects_injection_identifiers_duplicates_and_bad_unique_keys() {
    // Injection / non-ASCII / digit-leading schema & relation names
    for bad in [
        "",
        "1schema",
        "pub lic",
        "public;drop",
        "public/v2",
        "schéma",
    ] {
        let mut bad_schema = sample_allowlist();
        bad_schema.schema = bad.to_owned();
        assert!(bad_schema.validate().is_err());

        let mut bad_rel = sample_allowlist();
        bad_rel.relation = bad.to_owned();
        assert!(bad_rel.validate().is_err());
    }

    // Injection-like column names (commas, parens, quotes, spaces)
    for bad_col in ["a,b", "id()", "name\"", "col space", "9col"] {
        let mut list = sample_allowlist();
        list.columns.push(ColumnDecl {
            name: bad_col.to_owned(),
            filterable: false,
            orderable: false,
        });
        assert!(list.validate().is_err());
    }

    // Duplicate column declaration
    let mut dup_col = sample_allowlist();
    dup_col.columns.push(ColumnDecl {
        name: "status".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    // Empty, undeclared, and duplicate unique_key entries
    let mut empty_uk = sample_allowlist();
    empty_uk.unique_key.clear();
    assert!(empty_uk.validate().is_err());

    let mut missing_uk = sample_allowlist();
    missing_uk.unique_key = vec!["nonexistent".to_owned()];
    assert!(missing_uk.validate().is_err());

    let mut dup_uk = sample_allowlist();
    dup_uk.unique_key = vec!["id".to_owned(), "id".to_owned()];
    assert!(dup_uk.validate().is_err());

    // Composite unique key of distinct declared columns succeeds
    let mut composite = sample_allowlist();
    composite.unique_key = vec!["created_at".to_owned(), "id".to_owned()];
    assert_eq!(composite.validate(), Ok(()));
}

#[test]
fn allowlist_serde_roundtrip_and_deny_unknown_fields() {
    let original = sample_allowlist();
    let encoded = serde_json::to_string(&original);
    assert!(encoded.is_ok());
    if let Ok(json_text) = encoded {
        let decoded: Result<CollectionAllowlist, _> = serde_json::from_str(&json_text);
        assert_eq!(decoded.ok(), Some(original));
    }

    let unknown_col = r#"{"name":"id","filterable":true,"orderable":true,"hidden":false}"#;
    assert!(serde_json::from_str::<ColumnDecl>(unknown_col).is_err());

    let unknown_list = r#"{"schema":"public","relation":"tasks","columns":[],"unique_key":["id"],"max_limit":10,"extra":1}"#;
    assert!(serde_json::from_str::<CollectionAllowlist>(unknown_list).is_err());
}
