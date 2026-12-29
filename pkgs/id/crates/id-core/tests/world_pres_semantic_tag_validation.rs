#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    MAX_CELL_TAGS, MAX_TAG_BYTES, SCREEN_VERSION_TAGGED, validate_semantic_tag,
};

#[test]
fn validate_semantic_tag_enforces_closed_namespace_and_syntax() {
    assert_eq!(SCREEN_VERSION_TAGGED, 2);
    assert_eq!(MAX_CELL_TAGS, 16);
    assert_eq!(MAX_TAG_BYTES, 64);

    assert!(validate_semantic_tag("sys.color.blue").is_ok());
    assert!(validate_semantic_tag("world.appearance.cape_1").is_ok());
    assert!(validate_semantic_tag("sys.effect.sparkle").is_ok());

    assert!(validate_semantic_tag("").is_err());
    assert!(validate_semantic_tag("sys").is_err());
    assert!(validate_semantic_tag("custom.color.red").is_err());
    assert!(validate_semantic_tag("sys.Color.blue").is_err());
    assert!(validate_semantic_tag("sys.1bad").is_err());
    assert!(validate_semantic_tag("sys..blue").is_err());

    let overlong = format!("sys.{}", "a".repeat(MAX_TAG_BYTES));
    assert!(validate_semantic_tag(&overlong).is_err());
}
