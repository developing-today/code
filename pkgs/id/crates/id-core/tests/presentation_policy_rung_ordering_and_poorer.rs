#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::Rung;

#[test]
fn rung_ordering_is_richest_first_and_poorer_is_monotone() {
    let ordered = [Rung::Rich, Rung::Static, Rung::Tileset, Rung::Glyph];
    for i in 0..ordered.len() {
        assert_eq!(ordered[i].poorer(ordered[i]), ordered[i]);
        for j in (i + 1)..ordered.len() {
            assert!(ordered[i] < ordered[j]);
            assert_eq!(ordered[i].poorer(ordered[j]), ordered[j]);
            assert_eq!(ordered[j].poorer(ordered[i]), ordered[j]);
        }
    }
}
