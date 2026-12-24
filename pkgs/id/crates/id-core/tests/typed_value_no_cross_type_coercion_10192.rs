#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{TYPE_BYTES, TYPE_INTEGER, TYPE_TEXT, TypedValue, ValueError};

#[test]
fn distinct_tags_with_identical_bytes_are_unequal_and_never_coerce() {
    let text_one = TypedValue::text("1");
    let bytes_one = TypedValue::bytes(b"1".to_vec());
    let int_one = TypedValue::integer(1);

    assert_eq!(text_one.payload(), bytes_one.payload());
    assert_ne!(text_one, bytes_one);
    assert_ne!(text_one, int_one);
    assert_ne!(bytes_one, int_one);

    assert_eq!(
        int_one.as_text().unwrap_err(),
        ValueError::WrongType {
            expected: "text",
            found: TYPE_INTEGER.to_owned(),
        }
    );
    assert_eq!(
        text_one.as_bytes().unwrap_err(),
        ValueError::WrongType {
            expected: "bytes",
            found: TYPE_TEXT.to_owned(),
        }
    );
    assert_eq!(
        bytes_one.as_integer().unwrap_err(),
        ValueError::WrongType {
            expected: "integer",
            found: TYPE_BYTES.to_owned(),
        }
    );
    assert_eq!(
        text_one.as_tuple().unwrap_err(),
        ValueError::WrongType {
            expected: "tuple",
            found: TYPE_TEXT.to_owned(),
        }
    );
    assert!(!int_one.is_null());
}
