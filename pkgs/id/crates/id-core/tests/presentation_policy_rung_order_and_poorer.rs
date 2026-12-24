#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::Rung;

#[test]
fn rung_total_order_is_richest_to_poorest() {
    let chain = [Rung::Rich, Rung::Static, Rung::Tileset, Rung::Glyph];
    for i in 0..chain.len() {
        assert_eq!(chain[i].poorer(chain[i]), chain[i]);
        for j in (i + 1)..chain.len() {
            assert!(chain[i] < chain[j]);
            assert_eq!(chain[i].poorer(chain[j]), chain[j]);
            assert_eq!(chain[j].poorer(chain[i]), chain[j]);
        }
    }
}

#[test]
fn rung_serde_snake_case_roundtrip_and_invalid_rejected() {
    let cases = [
        (Rung::Rich, "\"rich\""),
        (Rung::Static, "\"static\""),
        (Rung::Tileset, "\"tileset\""),
        (Rung::Glyph, "\"glyph\""),
    ];
    for (rung, json) in cases {
        assert_eq!(serde_json::to_string(&rung).unwrap(), json);
        let decoded: Rung = serde_json::from_str(json).unwrap();
        assert_eq!(decoded, rung);
    }
    for bad in ["\"blank\"", "\"RICH\"", "\"\"", "\"none\""] {
        assert!(serde_json::from_str::<Rung>(bad).is_err());
    }
}
