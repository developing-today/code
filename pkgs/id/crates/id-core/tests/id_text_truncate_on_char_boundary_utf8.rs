#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::text::truncate_on_char_boundary;

#[test]
fn truncate_on_char_boundary_handles_exact_fit_zero_and_multibyte_utf8() {
    assert_eq!(truncate_on_char_boundary("hello", 5), "hello");
    assert_eq!(truncate_on_char_boundary("hello", 10), "hello");
    assert_eq!(truncate_on_char_boundary("hello", 3), "hel\u{2026}");
    assert_eq!(truncate_on_char_boundary("hello", 0), "\u{2026}");

    // "a\u{1f980}b": 'a' (1 byte), crab emoji (4 bytes), 'b' (1 byte) = 6 bytes
    let s = "a\u{1f980}b";
    assert_eq!(truncate_on_char_boundary(s, 6), s);
    assert_eq!(truncate_on_char_boundary(s, 5), "a\u{1f980}\u{2026}");
    assert_eq!(truncate_on_char_boundary(s, 4), "a\u{2026}");
    assert_eq!(truncate_on_char_boundary(s, 2), "a\u{2026}");
    assert_eq!(truncate_on_char_boundary(s, 1), "a\u{2026}");
}
