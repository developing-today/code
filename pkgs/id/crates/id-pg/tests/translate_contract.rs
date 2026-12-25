#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{CollectionAllowlist, ColumnDecl, Direction, OrderKey, Translator, effective_ordering};

fn items_collection() -> CollectionAllowlist {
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
                filterable: true,
                orderable: true,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: Some(100),
    }
}

#[test]
fn translator_try_new_validates_allowlists_and_effective_ordering_appends_unique_key() {
    let col = items_collection();
    assert!(Translator::try_new(vec![col.clone()]).is_ok());

    let mut invalid = col.clone();
    invalid.unique_key.clear();
    assert!(Translator::try_new(vec![invalid]).is_err());

    let requested = vec![OrderKey {
        column: "created_at".to_owned(),
        direction: Direction::Desc,
    }];
    let effective = effective_ordering(&col, &requested);
    assert_eq!(effective.len(), 2);
    assert_eq!(effective[0].column, "created_at");
    assert_eq!(effective[1].column, "id");
}
