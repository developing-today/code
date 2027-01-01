//! Offline-replay verification tests for `id_core::petname_skeleton`.
//!
//! Exercises `skeleton`, `skeletons_equal`, and `confusable` across deterministic
//! idempotency for covered scripts, equivalence-relation properties, irreflexivity
//! and symmetry of `confusable`, format-character stripping (`Cf`), mixed-script
//! homograph collapse, fullwidth ASCII/digit folding, multi-character digraph
//! expansion, and disjointness of distinct petnames.

use id_core::petname_skeleton::{confusable, skeleton, skeletons_equal};

#[test]
fn test_skeleton_is_deterministic_and_idempotent_for_covered_scripts() {
    let cases = [
        ("alice", "alice"),
        ("ALICE", "alice"),
        (
            "\u{0430}\u{0435}\u{043E}\u{0440}\u{0441}\u{0445}\u{0443}",
            "aeopcxy",
        ),
        (
            "\u{0410}\u{0412}\u{0415}\u{041A}\u{041C}\u{041D}\u{041E}\u{0420}\u{0421}\u{0422}\u{0423}\u{0425}",
            "abekmhopctyx",
        ),
        ("\u{0456}\u{0458}\u{0455}\u{04BB}", "ijsh"),
        (
            "\u{03B1}\u{03F5}\u{03BF}\u{03C1}\u{03C7}\u{03B9}\u{03BD}\u{03C4}\u{03BA}",
            "aeopxivtk",
        ),
        ("\u{0391}\u{039F}\u{03A1}\u{03A7}\u{0399}\u{039A}", "aopxik"),
        ("\u{FF21}\u{FF42}\u{FF10}\u{FF19}", "ab09"),
        ("\u{01C5}\u{01F2}\u{01C8}\u{01CB}", "dzdzljnj"),
    ];

    for (input, expected) in cases {
        let first = skeleton(input);
        assert_eq!(first, expected, "unexpected skeleton for {input:?}");
        assert_eq!(
            skeleton(&first),
            first,
            "non-idempotent skeleton for {input:?}"
        );
    }
}

#[test]
fn test_skeletons_equal_is_reflexive_symmetric_and_transitive() {
    let equiv = [
        "admin",
        "ADMIN",
        "\u{0430}dmin",
        "\u{FF41}\u{FF44}\u{FF4D}\u{FF49}\u{FF4E}",
        "a\u{200B}d\u{200D}m\u{FEFF}in",
    ];

    for x in equiv {
        assert!(skeletons_equal(x, x));
        for y in equiv {
            assert!(skeletons_equal(x, y));
            assert_eq!(skeletons_equal(x, y), skeletons_equal(y, x));
            for z in equiv {
                assert!(skeletons_equal(x, z));
            }
        }
    }
}

#[test]
fn test_confusable_is_irreflexive_and_symmetric() {
    let samples = [
        "",
        "paypal",
        "\u{0440}\u{0430}y\u{0440}\u{0430}l",
        "Al\u{200B}ice",
        "bob",
    ];

    for s in samples {
        assert!(
            !confusable(s, s),
            "identical string marked confusable: {s:?}"
        );
    }

    assert!(confusable("paypal", "\u{0440}\u{0430}y\u{0440}\u{0430}l"));
    assert!(confusable("\u{0440}\u{0430}y\u{0440}\u{0430}l", "paypal"));
    assert!(!confusable("paypal", "bob"));
    assert!(!confusable("bob", "paypal"));
}

#[test]
fn test_format_characters_stripped_at_leading_middle_and_trailing_positions() {
    let padded_variants = [
        "\u{200B}alice",
        "al\u{00AD}ice",
        "ali\u{200D}ce",
        "alic\u{202E}e",
        "\u{FEFF}alice\u{FEFF}",
        "alice\u{E0041}",
    ];

    for variant in padded_variants {
        assert_eq!(skeleton(variant), "alice");
        assert!(confusable(variant, "alice"));
        assert!(skeletons_equal(variant, "ALICE"));
    }

    let only_format = "\u{00AD}\u{200B}\u{200D}\u{202E}\u{FEFF}";
    assert_eq!(skeleton(only_format), "");
    assert!(confusable(only_format, ""));
}

#[test]
fn test_mixed_script_cyrillic_greek_fullwidth_homographs_collapse_together() {
    let cyrillic = "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}l";
    let mixed = "\u{0440}\u{03B1}\u{FF59}\u{03C1}\u{FF41}\u{FF4C}";

    assert_eq!(skeleton(cyrillic), "paypal");
    assert_eq!(skeleton(mixed), "paypal");
    assert!(confusable(mixed, "paypal"));
    assert!(confusable(mixed, cyrillic));
}

#[test]
fn test_fullwidth_digits_and_letters_fold_to_ascii_lowercase() {
    let fullwidth = "\u{FF21}\u{FF22}\u{FF23}\u{FF10}\u{FF11}\u{FF12}\u{FF19}";
    assert_eq!(skeleton(fullwidth), "abc0129");
    assert!(confusable(fullwidth, "abc0129"));
    assert!(confusable(fullwidth, "ABC0129"));

    let lower_fw = "\u{FF41}\u{FF42}\u{FF43}\u{FF5A}";
    assert_eq!(skeleton(lower_fw), "abcz");
    assert!(confusable(lower_fw, "abcz"));
}

#[test]
fn test_multi_character_digraph_prototypes_expand_and_match_ascii() {
    assert_eq!(skeleton("\u{01C5}"), "dz");
    assert_eq!(skeleton("\u{01F2}"), "dz");
    assert_eq!(skeleton("\u{01C8}"), "lj");
    assert_eq!(skeleton("\u{01CB}"), "nj");
    assert!(confusable("\u{01C5}\u{01C8}\u{01CB}", "dzljnj"));
    assert!(skeletons_equal("\u{01C5}epo", "\u{01F2}EPO"));
}

#[test]
fn test_empty_and_distinct_ascii_names_remain_disjoint() {
    assert_eq!(skeleton(""), "");
    assert!(!confusable("", ""));
    assert!(!skeletons_equal("alice", "bob"));
    assert!(!confusable("alice", "bob"));
    assert!(!skeletons_equal("admin", "admins"));
    assert!(!confusable("admin", "admins"));
    assert!(!skeletons_equal("user1", "user2"));
    assert!(!confusable("user1", "user2"));
}
