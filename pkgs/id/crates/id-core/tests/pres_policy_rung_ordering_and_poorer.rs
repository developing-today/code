#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::Rung;

#[test]
fn rung_ordering_and_poorer_follow_fallback_chain() {
    assert!(Rung::Rich < Rung::Static);
    assert!(Rung::Static < Rung::Tileset);
    assert!(Rung::Tileset < Rung::Glyph);

    assert_eq!(Rung::Rich.poorer(Rung::Static), Rung::Static);
    assert_eq!(Rung::Tileset.poorer(Rung::Static), Rung::Tileset);
    assert_eq!(Rung::Glyph.poorer(Rung::Rich), Rung::Glyph);
}

#[test]
fn rung_serde_uses_snake_case() {
    for (rung, wire) in [
        (Rung::Rich, "\"rich\""),
        (Rung::Static, "\"static\""),
        (Rung::Tileset, "\"tileset\""),
        (Rung::Glyph, "\"glyph\""),
    ] {
        assert_eq!(serde_json::to_string(&rung).unwrap(), wire);
        assert_eq!(serde_json::from_str::<Rung>(wire).unwrap(), rung);
    }
}
