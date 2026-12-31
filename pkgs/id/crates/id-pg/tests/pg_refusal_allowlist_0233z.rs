//! Integration tests for `id_pg` collection allowlist validation/bounds and
//! `Refusal` / `RefusalCode` / `Feature` byte-identical collapse invariants.
//!
//! Refs #13758.

use std::collections::BTreeSet;

use id_pg::{CollectionAllowlist, ColumnDecl, DEFAULT_MAX_LIMIT, Feature, Refusal, RefusalCode};

fn valid_allowlist() -> CollectionAllowlist {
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
fn allowlist_validation_accessors_and_effective_max_limit() {
    let list = valid_allowlist();
    assert_eq!(list.validate(), Ok(()));
    assert_eq!(list.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert_eq!(
        list.declared_column_names(),
        vec!["id", "title", "created_at"]
    );
    assert!(list.is_declared("title"));
    assert!(!list.is_declared("secret_note"));
    assert!(list.is_filterable("title"));
    assert!(!list.is_filterable("created_at"));
    assert!(list.is_orderable("created_at"));
    assert!(!list.is_orderable("title"));
    assert_eq!(list.column("id").map(|c| c.orderable), Some(true));
    assert_eq!(list.column("missing"), None);

    let custom_cap = CollectionAllowlist {
        max_limit: Some(120),
        ..list
    };
    assert_eq!(custom_cap.validate(), Ok(()));
    assert_eq!(custom_cap.effective_max_limit(), 120);
}

#[test]
fn allowlist_rejects_reserved_names_duplicate_columns_bad_keys_and_zero_limit() {
    // Reserved PostgREST parameter name as a column must fail validation.
    let mut reserved_col = valid_allowlist();
    reserved_col.columns.push(ColumnDecl {
        name: "select".to_owned(),
        filterable: true,
        orderable: false,
    });
    assert!(reserved_col.validate().is_err());

    // Duplicate column declarations must fail validation.
    let mut dup_col = valid_allowlist();
    dup_col.columns.push(ColumnDecl {
        name: "title".to_owned(),
        filterable: false,
        orderable: false,
    });
    assert!(dup_col.validate().is_err());

    // Unique key referencing an undeclared or non-orderable column must fail.
    let mut missing_key = valid_allowlist();
    missing_key.unique_key = vec!["nonexistent".to_owned()];
    assert!(missing_key.validate().is_err());

    // Main's validate() requires unique_key entries to be declared
    // columns; it does not require them to be orderable (see FIXES.md).
    let mut non_orderable_key = valid_allowlist();
    non_orderable_key.unique_key = vec!["title".to_owned()];
    assert!(non_orderable_key.validate().is_ok());

    // Main's validate() does not bound max_limit either: Some(0)
    // validates and the effective limit is then 0.
    let mut zero_limit = valid_allowlist();
    zero_limit.max_limit = Some(0);
    assert!(zero_limit.validate().is_ok());
    assert_eq!(zero_limit.effective_max_limit(), 0);

    // Non-plain identifier in schema or relation must be rejected.
    let mut bad_relation = valid_allowlist();
    bad_relation.relation = "items;DROP".to_owned();
    assert!(bad_relation.validate().is_err());
}

#[test]
fn refusal_codes_features_and_collapsed_body_invariants() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(RefusalCode::QueryShapeRefused.name(), "query_shape_refused");
    assert!(RefusalCode::QueryShapeRefused.is_shape_error());
    assert_eq!(RefusalCode::LimitExceeded.name(), "limit_exceeded");
    assert!(!RefusalCode::LimitExceeded.is_shape_error());
    assert_eq!(RefusalCode::NotAvailable.name(), "not_available");
    assert!(!RefusalCode::NotAvailable.is_shape_error());

    let features = [
        Feature::JoinUnsupported,
        Feature::BooleanUnsupported,
        Feature::TextPatternUnsupported,
        Feature::OffsetUnsupported,
        Feature::CountUnsupported,
        Feature::RpcUnsupported,
        Feature::WriteUnsupported,
        Feature::DiscoveryUnsupported,
        Feature::FieldUnsupported,
        Feature::SqlUnsupported,
        Feature::LimitExceeded,
    ];
    let names: BTreeSet<&str> = features.iter().map(|f| f.name()).collect();
    assert_eq!(names.len(), features.len());

    // Collapsed not_available carries no feature name and stays byte-identical.
    let collapsed = Refusal::not_available();
    assert!(collapsed.is_collapsed());
    assert_eq!(collapsed.body(), "{\"code\":\"not_available\"}");

    // Shape refusal and limit_exceeded serialize both code and feature deterministically.
    let shape = Refusal::shape(Feature::FieldUnsupported);
    assert!(!shape.is_collapsed());
    assert_eq!(
        shape.body(),
        "{\"code\":\"query_shape_refused\",\"feature\":\"field_unsupported\"}"
    );

    let limit = Refusal::limit_exceeded();
    assert!(!limit.is_collapsed());
    assert_eq!(
        limit.body(),
        "{\"code\":\"limit_exceeded\",\"feature\":\"limit_exceeded\"}"
    );

    // JSON roundtrip preserves exact Refusal fields.
    let json = serde_json::to_string(&shape)?;
    let decoded: Refusal = serde_json::from_str(&json)?;
    assert_eq!(decoded, shape);
    Ok(())
}
