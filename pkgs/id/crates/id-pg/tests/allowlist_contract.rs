#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
                name: "title".to_owned(),
                filterable: true,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: None,
    }
}

#[test]
fn valid_allowlist_reports_column_capabilities_and_default_limit() {
    assert_eq!(DEFAULT_MAX_LIMIT, 500);
    let mut allowlist = sample_allowlist();
    assert!(allowlist.validate().is_ok());
    assert_eq!(allowlist.effective_max_limit(), DEFAULT_MAX_LIMIT);
    assert!(allowlist.is_declared("id"));
    assert!(allowlist.is_filterable("title"));
    assert!(allowlist.is_orderable("id"));
    assert!(!allowlist.is_orderable("title"));
    assert!(!allowlist.is_declared("secret"));
    assert_eq!(allowlist.column("id").unwrap().name, "id");
    assert_eq!(allowlist.declared_column_names(), vec!["id", "title"]);

    allowlist.max_limit = Some(50);
    assert_eq!(allowlist.effective_max_limit(), 50);
}

#[test]
fn allowlist_validation_rejects_empty_unique_key() {
    let mut allowlist = sample_allowlist();
    allowlist.unique_key.clear();
    assert!(allowlist.validate().is_err());
}
