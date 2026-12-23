#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Glyph, MAX_CELL_KIND_BYTES, PolicyError, PresentationPolicy,
};

#[test]
fn validate_checks_world_glyph_cell_kind_bounds() {
    let max_kind = "k".repeat(MAX_CELL_KIND_BYTES);
    let mut ok_policy = PresentationPolicy::default();
    ok_policy
        .fallback
        .world_glyphs
        .insert(max_kind, Glyph::new("T").unwrap());
    assert_eq!(ok_policy.validate(), Ok(()));

    let too_long = "k".repeat(MAX_CELL_KIND_BYTES + 1);
    for bad in ["", "\u{0007}tree", "line\nbreak", too_long.as_str()] {
        let mut policy = PresentationPolicy::default();
        policy
            .fallback
            .world_glyphs
            .insert(bad.to_owned(), Glyph::new("T").unwrap());
        assert_eq!(
            policy.validate(),
            Err(PolicyError::InvalidCellKind(bad.to_owned()))
        );
    }
}
