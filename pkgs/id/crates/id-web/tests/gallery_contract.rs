#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::gallery::{
    AuthorAnswer, CollectionsAnswer, RecordsAnswer, SEARCH_ORDER, gallery_routes,
};
use std::collections::BTreeMap;

#[test]
fn gallery_search_order_and_router_construction() {
    assert_eq!(SEARCH_ORDER, "exact-name, category, most-recent-version");
    let _router = gallery_routes();
}

#[test]
fn gallery_answer_structs_json_round_trip() {
    let mut operator_tags = BTreeMap::new();
    operator_tags.insert("app-1".to_owned(), vec!["verified".to_owned()]);

    let records = RecordsAnswer {
        records: Vec::new(),
        order: Some(SEARCH_ORDER.to_owned()),
        operator_tags,
    };
    let json = serde_json::to_string(&records).expect("serialize RecordsAnswer");
    let decoded: RecordsAnswer = serde_json::from_str(&json).expect("deserialize RecordsAnswer");
    assert_eq!(decoded.order.as_deref(), Some(SEARCH_ORDER));
    assert_eq!(
        decoded.operator_tags.get("app-1").map(Vec::as_slice),
        Some(["verified".to_owned()].as_slice())
    );

    let author = AuthorAnswer {
        author: "alice".to_owned(),
        records: Vec::new(),
        operator_tags: vec!["creator".to_owned()],
    };
    let author_json = serde_json::to_string(&author).expect("serialize AuthorAnswer");
    let author_dec: AuthorAnswer =
        serde_json::from_str(&author_json).expect("deserialize AuthorAnswer");
    assert_eq!(author_dec.author, "alice");
    assert_eq!(author_dec.operator_tags, vec!["creator".to_owned()]);

    let collections = CollectionsAnswer {
        collections: Vec::new(),
    };
    let col_json = serde_json::to_string(&collections).expect("serialize CollectionsAnswer");
    let col_dec: CollectionsAnswer =
        serde_json::from_str(&col_json).expect("deserialize CollectionsAnswer");
    assert!(col_dec.collections.is_empty());
}
