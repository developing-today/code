//! Spec-derived test table: Text Sanitation & UTF-8 Truncation (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/text.rs`.
//!
//! - `sanitize_chat` strips C0/C1 control characters except `\n` and `\t`,
//!   strips Unicode format characters except ZWNJ (`\u{200c}`) and ZWJ
//!   (`\u{200d}`), and trims leading and trailing whitespace.
//! - `truncate_on_char_boundary(s, max)` returns `s` unchanged when
//!   `s.len() <= max`; otherwise it backs up from `max` to the nearest UTF-8
//!   character boundary and appends the ellipsis character (`\u{2026}`).
//!
//! Coverage statement: covers `sanitize_chat` and `truncate_on_char_boundary`
//! across ASCII, control chars, bidi/format chars, ZWNJ/ZWJ joiners, and
//! multi-byte UTF-8 boundary snapping.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::text::{sanitize_chat, truncate_on_char_boundary};

#[test]
fn sanitize_chat_table_preserves_allowed_controls_and_joiners() {
    let cases = [
        ("", ""),
        ("   \t\n  ", ""),
        ("  hello world  ", "hello world"),
        ("line1\n\tline2", "line1\n\tline2"),
        ("\u{0000}\u{0007}\u{001b}clean\u{007f}", "clean"),
        // Bidi override U+202E and zero-width space U+200B are format chars -> stripped.
        ("safe\u{202e}text\u{200b}here", "safetext here".replace(' ', "")),
        // ZWNJ (U+200C) and ZWJ (U+200D) are retained.
        ("a\u{200c}b\u{200d}c", "a\u{200c}b\u{200d}c"),
        // Leading/trailing whitespace trimmed after control stripping.
        ("\u{0007}  hi\n\tthere  \u{202e}", "hi\n\tthere"),
    ];
    for (input, expected) in cases {
        assert_eq!(sanitize_chat(input), expected, "input={input:?}");
    }
}

#[test]
fn truncate_on_char_boundary_table_respects_utf8_boundaries() {
    // Multi-byte UTF-8: e-acute (U+00E9) is 2 bytes; rocket emoji (U+1F680) is 4 bytes.
    let cases = [
        ("", 0, ""),
        ("abc", 3, "abc"),
        ("abc", 10, "abc"),
        ("abcdef", 3, "abc\u{2026}"),
        ("abcdef", 0, "\u{2026}"),
        // "a" (1 byte) + "\u{00e9}" (2 bytes) = 3 bytes. max=2 cannot split U+00E9 -> snaps to 1.
        ("a\u{00e9}z", 2, "a\u{2026}"),
        ("a\u{00e9}z", 3, "a\u{00e9}\u{2026}"),
        ("a\u{00e9}z", 4, "a\u{00e9}z"),
        // 4-byte emoji: max=1..3 snaps to 0; max=4 keeps the emoji.
        ("\u{1f680}ok", 1, "\u{2026}"),
        ("\u{1f680}ok", 3, "\u{2026}"),
        ("\u{1f680}ok", 4, "\u{1f680}\u{2026}"),
        ("\u{1f680}ok", 6, "\u{1f680}ok"),
    ];
    for (input, max, expected) in cases {
        let actual = truncate_on_char_boundary(input, max);
        assert_eq!(actual, expected, "input={input:?}, max={max}");
    }
}
