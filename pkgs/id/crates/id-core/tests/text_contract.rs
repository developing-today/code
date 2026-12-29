#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::text::sanitize_chat;

#[test]
fn sanitize_chat_strips_controls_and_bidi_while_preserving_safe_chars() {
    assert_eq!(
        sanitize_chat("  hello\tworld\nnext  "),
        "hello\tworld\nnext"
    );
    assert_eq!(sanitize_chat("hi\x00\x07\x1bthere"), "hithere");
    // Bidi override (U+202E) is stripped; ZWJ (U+200D) and ZWNJ (U+200C) are preserved.
    assert_eq!(
        sanitize_chat("a\u{202e}b\u{200d}c\u{200c}d"),
        "ab\u{200d}c\u{200c}d"
    );
    assert_eq!(sanitize_chat("   \x00\x01  "), "");
}
