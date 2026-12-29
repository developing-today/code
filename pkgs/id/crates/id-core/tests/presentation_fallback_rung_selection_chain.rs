#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

fn asset_cand(name: &str) -> FallbackCandidate {
    FallbackCandidate::asset(name.parse().unwrap(), BTreeSet::new(), vec![])
}

#[test]
fn resolve_exhaustively_picks_first_available_rung_at_or_below_start() {
    let rungs = [Rung::Rich, Rung::Static, Rung::Tileset, Rung::Glyph];
    for mask in 0u8..8 {
        let has = |idx: usize| (mask & (1 << idx)) != 0;
        let plan = FallbackPlan {
            rich: has(0).then(|| asset_cand("rich@1")),
            static_substitute: has(1).then(|| asset_cand("static@1")),
            tileset: has(2).then(|| asset_cand("tiles@1")),
            glyph: FallbackCandidate::glyph("G", BTreeSet::new(), vec![]).unwrap(),
        };
        for (start_idx, &start_at) in rungs.iter().enumerate() {
            let expected_idx = (start_idx..4).find(|&i| i == 3 || has(i)).unwrap();
            let resolved = plan.resolve(start_at, &BTreeSet::new(), &[]).unwrap();
            assert_eq!(resolved.rung, rungs[expected_idx]);
            match expected_idx {
                0 => assert_eq!(resolved.art, RenderedArt::Asset("rich@1".parse().unwrap())),
                1 => assert_eq!(
                    resolved.art,
                    RenderedArt::Asset("static@1".parse().unwrap())
                ),
                2 => assert_eq!(resolved.art, RenderedArt::Asset("tiles@1".parse().unwrap())),
                _ => assert_eq!(resolved.art, RenderedArt::Glyph(Glyph::new("G").unwrap())),
            }
        }
    }
}
