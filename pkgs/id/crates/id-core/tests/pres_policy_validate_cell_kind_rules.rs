#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Glyph, MAX_CELL_KIND_BYTES, PolicyError, PresentationPolicy,
};

#[test]
fn valid_cell_kind_at_exact_cap_passes_validation() {
    let mut p = PresentationPolicy::default();
    p.fallback
        .world_glyphs
        .insert("k".repeat(MAX_CELL_KIND_BYTES), Glyph::new("*").unwrap());
    assert!(p.validate().is_ok());
}

#[test]
fn empty_oversized_and_control_cell_kinds_fail_validation() {
    let over = "k".repeat(MAX_CELL_KIND_BYTES + 1);
    for bad in ["", "bad\tkind", "bad\nkind", over.as_str()] {
        let mut p = PresentationPolicy::default();
        p.fallback
            .world_glyphs
            .insert(bad.to_owned(), Glyph::new("*").unwrap());
        assert_eq!(
            p.validate(),
            Err(PolicyError::InvalidCellKind(bad.to_owned()))
        );
    }
}
