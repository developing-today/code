#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Glyph, MAX_CELL_KIND_BYTES, MAX_GLYPH_BYTES, PolicyError, PresentationPolicy,
};

#[test]
fn glyph_accepts_printable_within_limit_and_rejects_invalid() {
    let ok = Glyph::new("♣").unwrap();
    assert_eq!(ok.as_str(), "♣");
    assert_eq!(String::from(ok.clone()), "♣");
    assert_eq!(Glyph::try_from("♣".to_owned()).unwrap(), ok);

    let exact = "g".repeat(MAX_GLYPH_BYTES);
    assert_eq!(Glyph::new(&exact).unwrap().as_str(), exact);

    let over = "g".repeat(MAX_GLYPH_BYTES + 1);
    for bad in ["", over.as_str(), "\0", "\u{0007}", "a\nb", "\u{007f}"] {
        assert_eq!(
            Glyph::new(bad).unwrap_err(),
            PolicyError::InvalidGlyph(bad.to_owned())
        );
    }
}

#[test]
fn world_glyphs_cell_kind_enforces_length_and_control_checks() {
    let mut policy = PresentationPolicy::default();
    policy
        .fallback
        .world_glyphs
        .insert("k".repeat(MAX_CELL_KIND_BYTES), Glyph::new("T").unwrap());
    assert!(policy.validate().is_ok());

    for bad_kind in [
        String::new(),
        "k".repeat(MAX_CELL_KIND_BYTES + 1),
        "bad\x07kind".to_owned(),
        "bad\nkind".to_owned(),
    ] {
        let mut p = PresentationPolicy::default();
        p.fallback
            .world_glyphs
            .insert(bad_kind.clone(), Glyph::new("T").unwrap());
        assert_eq!(
            p.validate().unwrap_err(),
            PolicyError::InvalidCellKind(bad_kind)
        );
    }
}
