#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan};
use id_core::presentation_policy::Rung;

fn tag_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn dropped_tags_are_sorted_and_exact_across_rungs() {
    let source_tags = tag_set(&["z.last", "a.first", "m.mid"]);
    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "r@1".parse().unwrap(),
            tag_set(&["a.first", "m.mid", "z.last"]),
            vec![],
        )),
        static_substitute: Some(FallbackCandidate::asset(
            "s@1".parse().unwrap(),
            tag_set(&["m.mid"]),
            vec![],
        )),
        tileset: None,
        glyph: FallbackCandidate::glyph("T", BTreeSet::new(), vec![]).unwrap(),
    };

    let r_rich = plan.resolve(Rung::Rich, &source_tags, &[]).unwrap();
    assert_eq!(r_rich.dropped_tags, [] as [std::string::String; 0]);

    let r_static = plan.resolve(Rung::Static, &source_tags, &[]).unwrap();
    assert_eq!(r_static.dropped_tags, vec!["a.first", "z.last"]);

    let r_glyph = plan.resolve(Rung::Tileset, &source_tags, &[]).unwrap();
    assert_eq!(r_glyph.rung, Rung::Glyph);
    assert_eq!(r_glyph.dropped_tags, vec!["a.first", "m.mid", "z.last"]);
}
