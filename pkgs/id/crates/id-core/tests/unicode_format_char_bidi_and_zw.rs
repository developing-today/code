#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::is_format_char;

#[test]
fn bidi_controls_zero_width_shy_and_bom_are_format_chars() {
    let expected = [
        '\u{00AD}', // SOFT HYPHEN
        '\u{061C}', // ARABIC LETTER MARK
        '\u{200B}', // ZERO WIDTH SPACE
        '\u{200C}', // ZERO WIDTH NON-JOINER
        '\u{200D}', // ZERO WIDTH JOINER
        '\u{200E}', // LEFT-TO-RIGHT MARK
        '\u{200F}', // RIGHT-TO-LEFT MARK
        '\u{202A}', // LRE
        '\u{202B}', // RLE
        '\u{202C}', // PDF
        '\u{202D}', // LRO
        '\u{202E}', // RLO
        '\u{2060}', // WORD JOINER
        '\u{2066}', // LRI
        '\u{2067}', // RLI
        '\u{2068}', // FSI
        '\u{2069}', // PDI
        '\u{FEFF}', // ZERO WIDTH NO-BREAK SPACE (BOM)
    ];
    for ch in expected {
        assert!(is_format_char(ch), "{ch:?} should be Cf");
    }
}
