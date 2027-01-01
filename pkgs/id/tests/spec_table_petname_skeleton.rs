//! Spec-derived test table: UTS #39 petname confusable skeletons (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/petname_skeleton.rs` (slice 1 of #21508).
//!
//! - `skeleton(name)` removes Unicode format characters (general category Cf,
//!   e.g. ZWSP U+200B, ZWNJ U+200C, ZWJ U+200D, BOM U+FEFF), replaces curated
//!   Cyrillic, Greek, fullwidth, and UTS #39 multi-character confusables with
//!   their prototypes, and lowercases the result.
//! - `skeleton` is idempotent: `skeleton(&skeleton(x)) == skeleton(x)`.
//! - `skeletons_equal(a, b)` holds iff `skeleton(a) == skeleton(b)`.
//! - `confusable(a, b)` holds iff `a != b && skeletons_equal(a, b)` (identical
//!   codepoint sequences are equal, not confusable).
//!
//! Coverage statement: covers ASCII case-folding, Cyrillic/Greek/fullwidth
//! prototype folding, multi-character UTS #39 prototypes (`dz`, `lj`, `nj`),
//! format-character stripping, idempotence, and `skeletons_equal` vs
//! `confusable` separation. Explicitly excludes U+03B5 because the inline
//! comment in `petname_skeleton.rs:42-45` contradicts the match arm (reported
//! separately in `SUGGESTED_ISSUES-20793-b3.md`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::petname_skeleton::{confusable, skeleton, skeletons_equal};

const SKELETON_ROWS: &[(&str, &str, &str)] = &[
    ("", "", "empty string"),
    ("Alice", "alice", "ASCII case folding"),
    ("p\u{0430}yp\u{0430}l", "paypal", "Cyrillic small a -> a"),
    (
        "\u{0412}\u{041D}\u{041C}\u{041A}\u{0422}",
        "bhmkt",
        "Cyrillic capitals Ve/En/Em/Ka/Te -> b/h/m/k/t",
    ),
    (
        "\u{03B1}\u{03BF}\u{03C1}\u{03C7}\u{03B9}\u{03BD}\u{03C4}\u{03BA}",
        "aopxivtk",
        "Greek look-alikes -> Latin prototypes",
    ),
    ("\u{03F5}", "e", "Greek lunate epsilon U+03F5 -> e"),
    (
        "\u{FF21}\u{FF42}\u{FF10}\u{FF19}",
        "ab09",
        "Fullwidth Latin letters and digits -> ASCII",
    ),
    ("\u{01C5}", "dz", "multi-char prototype U+01C5 -> dz"),
    ("\u{01F2}", "dz", "multi-char prototype U+01F2 -> dz"),
    ("\u{01C8}", "lj", "multi-char prototype U+01C8 -> lj"),
    ("\u{01CB}", "nj", "multi-char prototype U+01CB -> nj"),
    (
        "a\u{200B}l\u{200C}i\u{200D}c\u{FEFF}e",
        "alice",
        "format characters (ZWSP, ZWNJ, ZWJ, BOM) stripped",
    ),
];

#[test]
fn petname_skeleton_folding_and_idempotence_table() {
    for &(input, expected, note) in SKELETON_ROWS {
        let sk = skeleton(input);
        assert_eq!(sk, expected, "{note}");
        assert_eq!(skeleton(&sk), sk, "idempotence failed for {note}");
    }
}

#[test]
fn petname_confusable_vs_equal_table() {
    let rows: &[(&str, &str, bool, bool, &str)] = &[
        (
            "alice",
            "alice",
            true,
            false,
            "identical strings are equal, not confusable",
        ),
        (
            "Alice",
            "alice",
            true,
            true,
            "case-differing names are confusable",
        ),
        (
            "paypal",
            "p\u{0430}yp\u{0430}l",
            true,
            true,
            "Cyrillic homograph is confusable",
        ),
        (
            "alice",
            "a\u{200B}lice",
            true,
            true,
            "ZWSP-padded spoof is confusable",
        ),
        (
            "dz",
            "\u{01C5}",
            true,
            true,
            "multi-char prototype match is confusable",
        ),
        (
            "alice",
            "bob",
            false,
            false,
            "distinct non-confusable names",
        ),
    ];

    for &(a, b, exp_eq, exp_conf, note) in rows {
        assert_eq!(skeletons_equal(a, b), exp_eq, "skeletons_equal: {note}");
        assert_eq!(confusable(a, b), exp_conf, "confusable: {note}");
    }
}
