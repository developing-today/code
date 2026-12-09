#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::error::Error;
use std::error::Error as StdError;

#[test]
fn error_variants_display_and_std_error_trait() {
    let fatal = Error::fatal("corrupt index");
    let backend = Error::backend("turso timeout");
    let embed = Error::Embed("onnx missing".to_owned());

    assert_eq!(fatal.to_string(), "corrupt index");
    assert_eq!(backend.to_string(), "turso timeout");
    assert_eq!(embed.to_string(), "onnx missing");

    let boxed: Box<dyn StdError> = Box::new(fatal);
    assert_eq!(boxed.to_string(), "corrupt index");
}
