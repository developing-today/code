//! Contract tests for `id_pg` collection allowlist validation (#5805, #13760, #14795).
//!
//! Verifies default and explicit row caps, declaration-order column lookups,
//! PostgREST reserved parameter rejection, identifier injection guards,
//! duplicate/missing unique-key checks, and fail-closed `serde_json`
//! deserialization (`deny_unknown_fields`).

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT};

fn sample_allowlist() -> CollectionAllowlist {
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
                name: "created_at".to_owned(),
                filterable: false,
                orderable: true,
            },
            ColumnDecl {
                name: "payload_note".to_owned(),
                filterable: true,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn valid_allowlist_preserves_column_order_flags_and_row_cap() {
    assert_eq!(DEFAULT_MAX_LIMIT, 500);

    let mut list = sample_allowlist();
    assert_eq!(list.validate(), Ok(()));
    assert_eq!(list.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(
        list.declared_column_names(),
        vec!["id", "created_at", "payload_note"]
    );

    assert!(list.is_declared("id"));
    assert!(list.is_filterable("id"));
    assert!(list.is_orderable("id"));

    assert!(list.is_declared("created_at"));
    assert!(!list.is_filterable("created_at"));
    assert!(list.is_orderable("created_at"));

    assert!(list.is_declared("payload_note"));
    assert!(list.is_filterable("payload_note"));
    assert!(!list.is_orderable("payload_note"));

    assert!(!list.is_declared("withheld_secret"));
    assert!(!list.is_filterable("withheld_secret"));
    assert!(!list.is_orderable("withheld_secret"));
    assert!(list.column("withheld_secret").is_none());

    list.max_limit = Some(120);
    assert_eq!(list.effective_max_limit(), 120);
}

#[test]
fn validate_rejects_reserved_postgrest_params_and_injection_identifiers() {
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
        assert!(list.validate().is_err(), "reserved column {name} must fail");
    }

    for bad_ident in ["", "9start", "a,b", "a(b)", "a/b", "a b", "public\r\nX:1"] {
        let mut bad_schema = sample_allowlist();
        bad_schema.schema = bad_ident.to_owned();
        assert!(bad_schema.validate().is_err());

        let mut bad_rel = sample_allowlist();
        bad_rel.relation = bad_ident.to_owned();
        assert!(bad_rel.validate().is_err());

        let mut bad_col = sample_allowlist();
        bad_col.columns.push(ColumnDecl {
            name: bad_ident.to_owned(),
            filterable: false,
            orderable: false,
        });
        assert!(bad_col.validate().is_err());
    }
}

#[test]
fn validate_rejects_duplicate_columns_and_invalid_unique_keys() {
    let mut dup_col = sample_allowlist();
    dup_col.columns.push(ColumnDecl {
        name: "created_at".to_owned(),
        filterable: true,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    let mut empty_key = sample_allowlist();
    empty_key.unique_key.clear();
    assert!(empty_key.validate().is_err());

    let mut missing_key = sample_allowlist();
    missing_key.unique_key = vec!["id".to_owned(), "undeclared".to_owned()];
    assert!(missing_key.validate().is_err());

    let mut dup_key = sample_allowlist();
    dup_key.unique_key = vec!["id".to_owned(), "id".to_owned()];
    assert!(dup_key.validate().is_err());
}

#[test]
fn allowlist_serde_roundtrips_and_denies_unknown_fields() -> Result<(), Box<dyn std::error::Error>> {
    let list = sample_allowlist();
    let encoded = serde_json::to_string(&list)?;
    let decoded: CollectionAllowlist = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, list);

    let bad_col = r#"{"name":"id","filterable":true,"orderable":true,"extra":false}"#;
    assert!(serde_json::from_str::<ColumnDecl>(bad_col).is_err());

    let bad_list = r#"{"schema":"public","relation":"items","columns":[],"unique_key":["id"],"max_limit":10,"extra":1}"#;
    assert!(serde_json::from_str::<CollectionAllowlist>(bad_list).is_err());
    Ok(())
}
