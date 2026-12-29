#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::is_format_char;

#[test]
fn ascii_unassigned_gaps_and_printable_chars_are_not_format_chars() {
    for cp in 0u32..=0x7F {
        let ch = char::from_u32(cp).unwrap();
        assert!(!is_format_char(ch), "ASCII U+{cp:04X} must not be Cf");
    }

    for ch in [
        '\u{00A0}', // NBSP (Zs)
        '\u{2065}', // Unassigned gap between 2064 and 2066
        '\u{FFFC}', // OBJECT REPLACEMENT CHARACTER (So)
        '\u{FFFD}', // REPLACEMENT CHARACTER (So)
        '\u{E0000}',
        '\u{E0002}',
        '\u{E001F}',
        '\u{E0080}',
        '♣',
        '🚀',
    ] {
        assert!(!is_format_char(ch), "{ch:?} must not be Cf");
    }
}
