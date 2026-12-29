#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{Glyph, MAX_GLYPH_BYTES, PolicyError};

#[test]
fn glyph_new_enforces_length_and_printable_bounds() {
    let exact = "g".repeat(MAX_GLYPH_BYTES);
    let glyph = Glyph::new(&exact).unwrap();
    assert_eq!(glyph.as_str(), exact);
    assert_eq!(String::from(glyph), exact);

    let too_long = "g".repeat(MAX_GLYPH_BYTES + 1);
    for bad in ["", "\u{0007}", "a\nb", too_long.as_str()] {
        assert_eq!(
            Glyph::new(bad),
            Err(PolicyError::InvalidGlyph(bad.to_owned()))
        );
    }
}
