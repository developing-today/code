#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `unicode::is_format_char` Unicode 16 Cf range
//! boundaries and non-format neighbors (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/unicode.rs`:
//! - `is_format_char(c)` returns `true` iff `c` belongs to the exact Unicode 16
//!   General Category Cf codepoint set (soft hyphen, Arabic/Syriac format controls,
//!   zero-width and bidi controls/isolates, BOM, interlinear annotation controls,
//!   Kaithi/Egyptian/Shorthand/Musical format controls, and Tag characters).
//! - Ordinary ASCII, whitespace, C0/C1 controls, and immediate neighbor codepoints
//!   outside each Cf range return `false`.

use id_core::unicode::is_format_char;

#[test]
fn spec_table_unicode_format_char_inclusive_endpoints() {
    let format_chars: &[char] = &[
        '\u{00AD}', // SOFT HYPHEN
        '\u{0600}',
        '\u{0605}',
        '\u{061C}', // ARABIC LETTER MARK
        '\u{06DD}',
        '\u{070F}',
        '\u{0890}',
        '\u{0891}',
        '\u{08E2}',
        '\u{180E}', // MONGOLIAN VOWEL SEPARATOR
        '\u{200B}', // ZERO WIDTH SPACE
        '\u{200F}', // RIGHT-TO-LEFT MARK
        '\u{202A}', // LRE
        '\u{202E}', // RLO
        '\u{2060}', // WORD JOINER
        '\u{2064}',
        '\u{2066}', // LRI
        '\u{206F}',
        '\u{FEFF}', // BOM / ZWNBSP
        '\u{FFF9}',
        '\u{FFFB}',
        '\u{110BD}',
        '\u{110CD}',
        '\u{13430}',
        '\u{1343F}',
        '\u{1BCA0}',
        '\u{1BCA3}',
        '\u{1D173}',
        '\u{1D17A}',
        '\u{E0001}',
        '\u{E0020}',
        '\u{E007F}',
    ];

    for &ch in format_chars {
        assert!(
            is_format_char(ch),
            "expected U+{:04X} to be a format char",
            u32::from(ch)
        );
    }
}

#[test]
fn spec_table_unicode_non_format_neighbors_and_ascii() {
    let non_format_chars: &[char] = &[
        '\0',
        '\n',
        '\t',
        ' ',
        'A',
        'z',
        '0',
        '\u{007F}', // DEL (control, not Cf)
        '\u{00AC}', // neighbor before U+00AD
        '\u{00AE}', // neighbor after U+00AD
        '\u{05FF}',
        '\u{0606}',
        '\u{200A}', // HAIR SPACE before U+200B
        '\u{2010}', // HYPHEN after U+200F
        '\u{2029}', // PARAGRAPH SEPARATOR before U+202A
        '\u{202F}', // NNBSP after U+202E
        '\u{2065}', // unassigned gap between U+2064 and U+2066
        '\u{2070}', // after U+206F
        '\u{FEFE}',
        '\u{FF00}',
        '\u{FFF8}',
        '\u{FFFC}',
        '\u{1342F}',
        '\u{13440}',
        '\u{E0000}',
        '\u{E0002}',
        '\u{E001F}',
        '\u{E0080}',
    ];

    for &ch in non_format_chars {
        assert!(
            !is_format_char(ch),
            "expected U+{:04X} NOT to be a format char",
            u32::from(ch)
        );
    }
}
