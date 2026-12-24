#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::is_qr_alphanumeric;

#[test]
fn accepts_entire_iso_18004_alphanumeric_alphabet() {
    let alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    assert_eq!(alphabet.len(), 45);
    assert!(is_qr_alphanumeric(alphabet));
    for ch in alphabet.chars() {
        let s = ch.to_string();
        assert!(is_qr_alphanumeric(&s), "char {ch:?} should be alphanumeric");
    }
}

#[test]
fn rejects_empty_lowercase_non_alnum_symbols_and_utf8() {
    for bad in [
        "", "a", "abc", "A=B", "A,B", "A?B", "A#B", "A_B", "A&B", "✓", "A\nB",
    ] {
        assert!(!is_qr_alphanumeric(bad), "{bad:?} should be rejected");
    }
}
