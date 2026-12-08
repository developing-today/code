#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::array_shorthand::ShorthandPolicy;

#[test]
fn empty_string_expands_to_empty_bytes_slot_not_null() {
    let expanded = ShorthandPolicy::new(1).expand("").unwrap();
    assert_eq!(expanded, ArrayAddress::new(vec![None, Some(Vec::new())]));
    assert_ne!(expanded, ArrayAddress::new(vec![None, None]));
}

#[test]
fn multibyte_utf8_string_preserves_exact_utf8_bytes() {
    let text = "caf\u{00e9}-\u{2603}-\u{1f980}";
    let expanded = ShorthandPolicy::new(2).expand(text).unwrap();
    assert_eq!(
        expanded,
        ArrayAddress::new(vec![None, None, Some(text.as_bytes().to_vec())])
    );
}
