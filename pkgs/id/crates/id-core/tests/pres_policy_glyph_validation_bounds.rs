#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{Glyph, MAX_GLYPH_BYTES, PolicyError};

#[test]
fn glyph_accepts_printable_ascii_and_unicode_up_to_cap() {
    let club = Glyph::new("♣").unwrap();
    assert_eq!(club.as_str(), "♣");

    let at_cap = "A".repeat(MAX_GLYPH_BYTES);
    let g = Glyph::new(&at_cap).unwrap();
    assert_eq!(g.as_str(), at_cap);
    assert_eq!(String::from(g), at_cap);
}

#[test]
fn glyph_rejects_empty_oversized_and_control_characters() {
    let over = "A".repeat(MAX_GLYPH_BYTES + 1);
    for bad in ["", "\n", "a\x00b", "\x1b[31m", over.as_str()] {
        assert_eq!(
            Glyph::new(bad).unwrap_err(),
            PolicyError::InvalidGlyph(bad.to_owned())
        );
    }
}
