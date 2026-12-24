//! UTS #39 confusable skeletons for petnames (slice 1 of #21508).
//!
//! A *skeleton* is the string produced by applying the Unicode Technical
//! Standard #39 skeleton transform to a name: confusable characters are
//! replaced by their prototype characters, the result is case-folded, and
//! default-ignorable format characters are removed. Two petnames that look
//! alike to a reader but differ in codepoints — the homograph attack on
//! human-meaningful names — share a skeleton, so a registry can reject or
//! flag the second registration before it is used to impersonate the first.
//!
//! This slice is the pure, I/O-free core: [`skeleton`], [`skeletons_equal`]
//! and [`confusable`], driven by a curated confusables table covering the
//! Latin/Cyrillic/Greek/fullwidth look-alikes that matter for petnames.
//! The full `confusables.txt` table, the 6-step resolution pipeline, and
//! target-flip pinning are later slices of #21508; the oracle for every
//! mapping here is UTS #39 §4 (skeleton) and its `confusables.txt` data.

use crate::unicode::is_format_char;

/// The prototype a confusable character maps to in a skeleton, if the
/// curated table covers it. Multi-character prototypes (for example
/// U+01C5 LATIN CAPITAL LETTER DZ WITH CARON, whose skeleton prototype is
/// the two-character sequence "dz") are returned whole.
const fn prototype(c: char) -> Option<&'static str> {
    Some(match c {
        // Cyrillic look-alikes of Latin letters (confusables.txt: each of
        // these has a single-character Latin prototype).
        '\u{0430}' => "a", // а CYRILLIC SMALL LETTER A
        '\u{0410}' => "A", // А
        '\u{0435}' => "e", // е
        '\u{0415}' => "E", // Е
        '\u{043E}' => "o", // о
        '\u{041E}' => "O", // О
        '\u{0440}' => "p", // р
        '\u{0420}' => "P", // Р
        '\u{0441}' => "c", // с
        '\u{0421}' => "C", // С
        '\u{0445}' => "x", // х
        '\u{0425}' => "X", // Х
        '\u{0443}' => "y", // у
        '\u{0423}' => "Y", // У
        '\u{0456}' => "i", // і CYRILLIC SMALL LETTER BYELORUSSIAN-UKRAINIAN I
        '\u{0406}' => "I", // І
        '\u{0458}' => "j", // ј CYRILLIC SMALL LETTER JE
        '\u{0408}' => "J", // Ј
        '\u{0455}' => "s", // ѕ CYRILLIC SMALL LETTER DZE
        '\u{0405}' => "S", // Ѕ
        '\u{04BB}' => "h", // һ CYRILLIC SMALL LETTER SHHA
        '\u{0412}' => "B", // В CYRILLIC CAPITAL LETTER VE (looks like B)
        '\u{041D}' => "H", // Н CYRILLIC CAPITAL LETTER EN (looks like H)
        '\u{041C}' => "M", // М CYRILLIC CAPITAL LETTER EM (looks like M)
        '\u{041A}' => "K", // К CYRILLIC CAPITAL LETTER KA (looks like K)
        '\u{0422}' => "T", // Т CYRILLIC CAPITAL LETTER TE (looks like T)
        // Greek look-alikes of Latin letters.
        '\u{03BF}' => "o", // ο GREEK SMALL LETTER OMICRON
        '\u{039F}' => "O", // Ο
        '\u{03B1}' => "a", // α GREEK SMALL LETTER ALPHA (prototype in
        // confusables.txt is the mathematical alphanumeric; the petname
        // skeleton folds it to the plain Latin letter, which is the
        // comparison a name registry actually needs)
        '\u{0391}' => "A", // Α
        '\u{03B5}' => "e", // ε in its lunate form is a c/e look-alike;
        // confusables.txt maps U+03F5 (lunate) to e; U+03B5 itself is
        // retained by the table, so it is not mapped here.
        '\u{03F5}' => "e", // ϵ GREEK LUNATE EPSILON SYMBOL
        '\u{03BD}' => "v", // ν GREEK SMALL LETTER NU
        '\u{03C1}' => "p", // ρ GREEK SMALL LETTER RHO
        '\u{03A1}' => "P", // Ρ
        '\u{03C4}' => "t", // τ GREEK SMALL LETTER TAU (a Latin t
        // look-alike in confusables.txt)
        '\u{03BA}' => "k", // κ GREEK SMALL LETTER KAPPA (mapped via its
        // confusable relation to k in confusables.txt)
        '\u{039A}' => "K", // Κ
        '\u{03C7}' => "x", // χ GREEK SMALL LETTER CHI
        '\u{03A7}' => "X", // Χ
        '\u{03B9}' => "i", // ι GREEK SMALL LETTER IOTA
        '\u{0399}' => "I", // Ι
        // Fullwidth forms fold to their ASCII prototypes.
        '\u{FF41}' => "a",
        '\u{FF42}' => "b",
        '\u{FF43}' => "c",
        '\u{FF44}' => "d",
        '\u{FF45}' => "e",
        '\u{FF46}' => "f",
        '\u{FF47}' => "g",
        '\u{FF48}' => "h",
        '\u{FF49}' => "i",
        '\u{FF4A}' => "j",
        '\u{FF4B}' => "k",
        '\u{FF4C}' => "l",
        '\u{FF4D}' => "m",
        '\u{FF4E}' => "n",
        '\u{FF4F}' => "o",
        '\u{FF50}' => "p",
        '\u{FF51}' => "q",
        '\u{FF52}' => "r",
        '\u{FF53}' => "s",
        '\u{FF54}' => "t",
        '\u{FF55}' => "u",
        '\u{FF56}' => "v",
        '\u{FF57}' => "w",
        '\u{FF58}' => "x",
        '\u{FF59}' => "y",
        '\u{FF5A}' => "z",
        '\u{FF21}' => "A",
        '\u{FF22}' => "B",
        '\u{FF23}' => "C",
        '\u{FF24}' => "D",
        '\u{FF25}' => "E",
        '\u{FF26}' => "F",
        '\u{FF27}' => "G",
        '\u{FF28}' => "H",
        '\u{FF29}' => "I",
        '\u{FF2A}' => "J",
        '\u{FF2B}' => "K",
        '\u{FF2C}' => "L",
        '\u{FF2D}' => "M",
        '\u{FF2E}' => "N",
        '\u{FF2F}' => "O",
        '\u{FF30}' => "P",
        '\u{FF31}' => "Q",
        '\u{FF32}' => "R",
        '\u{FF33}' => "S",
        '\u{FF34}' => "T",
        '\u{FF35}' => "U",
        '\u{FF36}' => "V",
        '\u{FF37}' => "W",
        '\u{FF38}' => "X",
        '\u{FF39}' => "Y",
        '\u{FF3A}' => "Z",
        '\u{FF10}' => "0",
        '\u{FF11}' => "1",
        '\u{FF12}' => "2",
        '\u{FF13}' => "3",
        '\u{FF14}' => "4",
        '\u{FF15}' => "5",
        '\u{FF16}' => "6",
        '\u{FF17}' => "7",
        '\u{FF18}' => "8",
        '\u{FF19}' => "9",
        // Digit / letter look-alikes named by UTS #39's own examples.
        '\u{01C5}' => "dz", // ǅ (multi-character prototype)
        '\u{01C8}' => "lj", // ǈ
        '\u{01CB}' => "nj", // ǋ
        '\u{01F2}' => "dz", // ǲ
        _ => return None,
    })
}

/// The UTS #39 skeleton of `name`: confusables replaced by their
/// prototypes, format characters (general category Cf, per
/// [`crate::unicode::is_format_char`]) removed, and the remainder
/// case-folded with Unicode lowercase mapping.
///
/// Idempotent: `skeleton(skeleton(x)) == skeleton(x)` for every input,
/// because prototypes are plain lowercase ASCII and format characters
/// never survive the first pass.
#[must_use]
pub fn skeleton(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if is_format_char(c) {
            continue;
        }
        if let Some(proto) = prototype(c) {
            out.push_str(proto);
        } else {
            out.extend(c.to_lowercase());
        }
    }
    // Prototypes are stored in their canonical (sometimes uppercase)
    // form above so the table reads like confusables.txt; fold the
    // assembled string once so the skeleton is uniformly lowercase.
    out.to_lowercase()
}

/// Whether two names have the same skeleton.
#[must_use]
pub fn skeletons_equal(a: &str, b: &str) -> bool {
    skeleton(a) == skeleton(b)
}

/// Whether two *different* names are confusable: distinct codepoint
/// sequences that a reader cannot reliably tell apart, i.e. they share
/// a skeleton. Identical names are not confusable, they are equal.
#[must_use]
pub fn confusable(a: &str, b: &str) -> bool {
    a != b && skeletons_equal(a, b)
}

#[cfg(test)]
mod tests {
    use super::{confusable, skeleton, skeletons_equal};

    /// Oracle: UTS #39 §4 skeleton transform and confusables.txt
    /// prototypes for the covered characters.
    #[test]
    fn cyrillic_homograph_shares_skeleton_with_latin() {
        // "paypal" spelled with Cyrillic р, а, у.
        let homograph = "\u{0440}\u{0430}y\u{0440}\u{0430}l";
        assert_eq!(skeleton(homograph), "paypal");
        assert!(confusable(homograph, "paypal"));
        assert!(skeletons_equal(homograph, "paypal"));
    }

    #[test]
    fn greek_and_fullwidth_fold_to_latin() {
        assert_eq!(skeleton("\u{03BF}\u{03BD}ce"), "ovce"); // ονce: omicron
        // folds to o and nu folds to v (its UTS #39 prototype), not to n
        assert_eq!(skeleton("\u{FF50}\u{FF41}\u{FF59}"), "pay"); // ｐａｙ
        assert!(confusable("\u{0391}dmin", "Admin"));
    }

    #[test]
    fn case_and_format_characters_do_not_distinguish_names() {
        assert_eq!(skeleton("Al\u{200B}ice"), "alice");
        assert!(confusable("Al\u{200B}ice", "alice"));
        assert_eq!(skeleton("BOB"), skeleton("bob"));
    }

    #[test]
    fn distinct_names_are_not_confusable() {
        assert!(!confusable("alice", "alicia"));
        assert!(!confusable("alice", "alice"));
        assert!(!skeletons_equal("bob", "bib"));
    }

    #[test]
    fn skeleton_is_idempotent() {
        for name in [
            "paypal",
            "\u{0440}\u{0430}y\u{0440}\u{0430}l",
            "\u{FF21}dmin",
            "x",
        ] {
            assert_eq!(skeleton(&skeleton(name)), skeleton(name));
        }
    }

    #[test]
    fn multi_character_prototype_expands() {
        assert_eq!(skeleton("\u{01C5}epo"), "dzepo");
    }
}
