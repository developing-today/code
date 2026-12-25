#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::freshness::{InputId, ViewId};

#[test]
fn view_id_of_definition_is_deterministic_and_sensitive() {
    let a = ViewId::of_definition(b"board:ops + projection:tree + policy:1");
    let b = ViewId::of_definition(b"board:ops + projection:tree + policy:1");
    let c = ViewId::of_definition(b"board:ops + projection:tree + policy:2");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.as_bytes().len(), 32);
    assert_eq!(a.as_bytes(), &a.0);
}

#[test]
fn input_id_conversions_display_and_ordering() {
    let from_new = InputId::new("comments");
    let from_str: InputId = "comments".into();
    let from_string: InputId = String::from("topics").into();
    assert_eq!(from_new, from_str);
    assert_eq!(from_new.as_str(), "comments");
    assert_eq!(format!("{from_string}"), "topics");
    assert!(from_str < from_string);
}
