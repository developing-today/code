#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::skeleton;

#[test]
fn skeleton_unifies_ascii_lookalikes_and_cross_script_homoglyphs() {
    assert_eq!(skeleton("PayPal"), skeleton("PayPa1"));
    assert_eq!(skeleton("PayPal"), skeleton("PayPa|"));
    assert_eq!(skeleton("Bob"), skeleton("B0b"));
    assert_eq!(skeleton("Bob"), skeleton("808"));
    assert_eq!(skeleton("Sam"), skeleton("$@rn"));
    assert_eq!(skeleton("Eve"), skeleton("3v3"));
    assert_eq!(skeleton("win"), skeleton("vvln"));
    // Cyrillic А (U+0410) vs Latin A.
    assert_eq!(skeleton("Alice"), skeleton("\u{0410}lice"));
    // Greek omicron (U+03BF) vs Latin o.
    assert_eq!(skeleton("bob"), skeleton("b\u{03BF}b"));
}
