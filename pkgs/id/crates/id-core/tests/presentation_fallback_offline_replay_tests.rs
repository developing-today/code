//! Defensive offline-replay verification tests for `id_core::presentation_fallback`.
//!
//! Covers deterministic rung resolution, lexicographic dropped-tag ordering,
//! multiset filter-occurrence replay accounting and amplification rejection,
//! fail-closed validation precedence under struct-literal bypasses, and
//! glyph boundary handling.

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{
    FallbackCandidate, FallbackError, FallbackPlan, RenderedArt,
};
use id_core::presentation_policy::{Glyph, MAX_GLYPH_BYTES, PolicyError, Rung};

fn parse_asset(raw: &str) -> Result<AssetRef, String> {
    raw.parse::<AssetRef>()
        .map_err(|err| format!("failed to parse asset {raw:?}: {err:?}"))
}

fn parse_filter(raw: &str) -> Result<FilterRef, String> {
    raw.parse::<FilterRef>()
        .map_err(|err| format!("failed to parse filter {raw:?}: {err:?}"))
}

fn tag_set(tags: &[&str]) -> BTreeSet<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}

fn filter_vec(filters: &[&str]) -> Result<Vec<FilterRef>, String> {
    filters.iter().map(|raw| parse_filter(raw)).collect()
}

fn asset_candidate(
    id: &str,
    tags: &[&str],
    filters: &[&str],
) -> Result<FallbackCandidate, String> {
    Ok(FallbackCandidate::asset(
        parse_asset(id)?,
        tag_set(tags),
        filter_vec(filters)?,
    ))
}

fn glyph_candidate(
    glyph: &str,
    tags: &[&str],
    filters: &[&str],
) -> Result<FallbackCandidate, String> {
    FallbackCandidate::glyph(glyph, tag_set(tags), filter_vec(filters)?)
        .map_err(|err| format!("failed to build glyph {glyph:?}: {err:?}"))
}

fn valid_full_plan() -> Result<FallbackPlan, String> {
    Ok(FallbackPlan {
        rich: Some(asset_candidate(
            "actor.cape@2",
            &["sys.color.blue", "sys.fx.sparkle", "world.role.hero"],
            &["fx/glow@1", "fx/sparkle@1", "fx/glow@1"],
        )?),
        static_substitute: Some(asset_candidate(
            "actor.cape-static@2",
            &["sys.color.blue", "world.role.hero"],
            &["fx/glow@1"],
        )?),
        tileset: Some(asset_candidate(
            "tiles.hero@1",
            &["world.role.hero"],
            &[],
        )?),
        glyph: glyph_candidate("@", &[], &[])?,
    })
}

#[test]
fn offline_replay_resolution_is_bit_deterministic_across_repeated_runs() -> Result<(), String> {
    let plan = valid_full_plan()?;
    let source_tags_a = tag_set(&["world.role.hero", "sys.fx.sparkle", "sys.color.blue"]);
    let source_tags_b = tag_set(&["sys.color.blue", "world.role.hero", "sys.fx.sparkle"]);
    let source_filters = filter_vec(&["fx/glow@1", "fx/sparkle@1", "fx/glow@1"])?;

    for start_at in [Rung::Rich, Rung::Static, Rung::Tileset, Rung::Glyph] {
        let first = plan
            .resolve(start_at, &source_tags_a, &source_filters)
            .map_err(|err| format!("first resolve failed for {start_at:?}: {err:?}"))?;
        let second = plan
            .resolve(start_at, &source_tags_b, &source_filters)
            .map_err(|err| format!("second resolve failed for {start_at:?}: {err:?}"))?;
        assert_eq!(first, second);
        assert_eq!(first.rung, start_at);
    }

    Ok(())
}

#[test]
fn dropped_tags_are_sorted_lexicographically_and_dropped_filters_preserve_source_order()
-> Result<(), String> {
    let plan = valid_full_plan()?;
    let source_tags = tag_set(&[
        "z.tail",
        "world.role.hero",
        "a.head",
        "sys.fx.sparkle",
        "sys.color.blue",
    ]);
    let source_filters = filter_vec(&["fx/glow@1", "fx/sparkle@1", "fx/glow@1"])?;

    let static_res = plan
        .resolve(Rung::Static, &source_tags, &source_filters)
        .map_err(|err| format!("static resolve failed: {err:?}"))?;
    assert_eq!(static_res.rung, Rung::Static);
    assert_eq!(
        static_res.dropped_tags,
        vec![
            "a.head".to_owned(),
            "sys.fx.sparkle".to_owned(),
            "z.tail".to_owned(),
        ]
    );
    // One `fx/glow@1` is retained, consuming the first occurrence and dropping
    // `fx/sparkle@1` followed by the trailing `fx/glow@1` in source order.
    assert_eq!(
        static_res.dropped_filters,
        filter_vec(&["fx/sparkle@1", "fx/glow@1"])?
    );

    let tileset_res = plan
        .resolve(Rung::Tileset, &source_tags, &source_filters)
        .map_err(|err| format!("tileset resolve failed: {err:?}"))?;
    assert_eq!(tileset_res.rung, Rung::Tileset);
    assert_eq!(
        tileset_res.dropped_tags,
        vec![
            "a.head".to_owned(),
            "sys.color.blue".to_owned(),
            "sys.fx.sparkle".to_owned(),
            "z.tail".to_owned(),
        ]
    );
    assert_eq!(tileset_res.dropped_filters, source_filters);

    Ok(())
}

#[test]
fn retained_filter_permutation_produces_identical_dropped_multiset_diagnostics() -> Result<(), String>
{
    let source_filters = filter_vec(&["fx/a@1", "fx/b@1", "fx/a@1", "fx/c@1"])?;
    let plan_ab = FallbackPlan {
        rich: Some(asset_candidate("item@1", &[], &["fx/a@1", "fx/b@1"])?),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("#", &[], &[])?,
    };
    let plan_ba = FallbackPlan {
        rich: Some(asset_candidate("item@1", &[], &["fx/b@1", "fx/a@1"])?),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("#", &[], &[])?,
    };

    let res_ab = plan_ab
        .resolve(Rung::Rich, &BTreeSet::new(), &source_filters)
        .map_err(|err| format!("plan_ab resolve failed: {err:?}"))?;
    let res_ba = plan_ba
        .resolve(Rung::Rich, &BTreeSet::new(), &source_filters)
        .map_err(|err| format!("plan_ba resolve failed: {err:?}"))?;

    assert_eq!(res_ab, res_ba);
    assert_eq!(res_ab.dropped_filters, filter_vec(&["fx/a@1", "fx/c@1"])?);

    Ok(())
}

#[test]
fn filter_multiset_amplification_and_unknown_filter_fail_closed() -> Result<(), String> {
    let source_filters = filter_vec(&["fx/sparkle@1"])?;
    let sparkle = parse_filter("fx/sparkle@1")?;
    let unknown = parse_filter("fx/unlisted@1")?;

    // Retaining two occurrences when the source only carries one must be rejected.
    let amplified = FallbackPlan {
        rich: Some(asset_candidate(
            "hero@1",
            &[],
            &["fx/sparkle@1", "fx/sparkle@1"],
        )?),
        static_substitute: Some(asset_candidate("hero-static@1", &[], &[])?),
        tileset: None,
        glyph: glyph_candidate("H", &[], &[])?,
    };
    assert_eq!(
        amplified.resolve(Rung::Rich, &BTreeSet::new(), &source_filters),
        Err(FallbackError::AddsUnknownFilter(sparkle))
    );

    // An unlisted filter on the selected glyph rung must also fail closed.
    let forged_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("H", &[], &["fx/unlisted@1"])?,
    };
    assert_eq!(
        forged_glyph.resolve(Rung::Rich, &BTreeSet::new(), &source_filters),
        Err(FallbackError::AddsUnknownFilter(unknown))
    );

    Ok(())
}

#[test]
fn unknown_tag_injection_reports_lexicographically_smallest_forged_tag() -> Result<(), String> {
    let source_tags = tag_set(&["sys.color.blue"]);
    let plan = FallbackPlan {
        rich: Some(asset_candidate(
            "hero@1",
            &["sys.color.blue", "z.forged", "a.forged"],
            &[],
        )?),
        static_substitute: Some(asset_candidate("hero-static@1", &["sys.color.blue"], &[])?),
        tileset: None,
        glyph: glyph_candidate("H", &[], &[])?,
    };

    assert_eq!(
        plan.resolve(Rung::Rich, &source_tags, &[]),
        Err(FallbackError::AddsUnknownTag("a.forged".to_owned()))
    );

    Ok(())
}

#[test]
fn rung_kind_confusion_fails_closed_for_every_mismatched_rung() -> Result<(), String> {
    let valid_glyph = Glyph::new("G").map_err(|err| format!("glyph error: {err:?}"))?;
    let valid_asset = parse_asset("actor@1")?;

    let glyph_on_rich = FallbackPlan {
        rich: Some(FallbackCandidate {
            art: RenderedArt::Glyph(valid_glyph.clone()),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        }),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        glyph_on_rich.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    let glyph_on_static = FallbackPlan {
        rich: None,
        static_substitute: Some(FallbackCandidate {
            art: RenderedArt::Glyph(valid_glyph.clone()),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        }),
        tileset: None,
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        glyph_on_static.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Static))
    );

    let glyph_on_tileset = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: Some(FallbackCandidate {
            art: RenderedArt::Glyph(valid_glyph),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        }),
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        glyph_on_tileset.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Tileset))
    );

    let asset_on_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Asset(valid_asset),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        },
    };
    assert_eq!(
        asset_on_glyph.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Glyph))
    );

    Ok(())
}

#[test]
fn validation_error_precedence_is_deterministic_when_multiple_defects_coexist() -> Result<(), String>
{
    let forged_filter = parse_filter("fx/forged@1")?;
    let blank_glyph = Glyph::new("   ").map_err(|err| format!("glyph error: {err:?}"))?;

    // 1. WrongOutputKind beats BlankOrUnknownGlyph, AddsUnknownTag, and AddsUnknownFilter.
    let plan_kind = FallbackPlan {
        rich: Some(FallbackCandidate {
            art: RenderedArt::Glyph(blank_glyph.clone()),
            retained_tags: tag_set(&["forged.tag"]),
            retained_filters: vec![forged_filter.clone()],
        }),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        plan_kind.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    // 2. BlankOrUnknownGlyph beats AddsUnknownTag and AddsUnknownFilter on Rung::Glyph.
    let plan_blank = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Glyph(blank_glyph),
            retained_tags: tag_set(&["forged.tag"]),
            retained_filters: vec![forged_filter.clone()],
        },
    };
    assert_eq!(
        plan_blank.resolve(Rung::Glyph, &BTreeSet::new(), &[]),
        Err(FallbackError::BlankOrUnknownGlyph("   ".to_owned()))
    );

    // 3. AddsUnknownTag beats AddsUnknownFilter when output kind and glyph are valid.
    let plan_tag_vs_filter = FallbackPlan {
        rich: Some(asset_candidate(
            "hero@1",
            &["forged.tag"],
            &["fx/forged@1"],
        )?),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        plan_tag_vs_filter.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::AddsUnknownTag("forged.tag".to_owned()))
    );

    // 4. With valid kind, glyph, and tags, AddsUnknownFilter triggers.
    let plan_filter_only = FallbackPlan {
        rich: Some(asset_candidate("hero@1", &[], &["fx/forged@1"])?),
        static_substitute: None,
        tileset: None,
        glyph: glyph_candidate("G", &[], &[])?,
    };
    assert_eq!(
        plan_filter_only.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::AddsUnknownFilter(forged_filter))
    );

    Ok(())
}

#[test]
fn glyph_constructor_and_bypassed_struct_enforce_visibility_and_byte_bounds() -> Result<(), String>
{
    // Empty, control characters, and over-length strings fail via PolicyError::InvalidGlyph.
    let oversized = "a".repeat(MAX_GLYPH_BYTES + 1);
    for invalid in ["", "\n", "\t", "\0", "A\x1b", oversized.as_str()] {
        assert_eq!(
            FallbackCandidate::glyph(invalid, BTreeSet::new(), Vec::new()),
            Err(FallbackError::InvalidGlyph(PolicyError::InvalidGlyph(
                invalid.to_owned()
            )))
        );
    }

    // Printable whitespace (ASCII and Unicode) and literal "?" fail as BlankOrUnknownGlyph.
    for blank_or_unknown in [" ", "   ", "\u{00A0}", "\u{3000}", "?"] {
        assert_eq!(
            FallbackCandidate::glyph(blank_or_unknown, BTreeSet::new(), Vec::new()),
            Err(FallbackError::BlankOrUnknownGlyph(
                blank_or_unknown.to_owned()
            ))
        );
    }

    // Exact MAX_GLYPH_BYTES boundary and multi-byte printable UTF-8 succeed.
    let max_ascii = "0123456789abcdef";
    assert_eq!(max_ascii.len(), MAX_GLYPH_BYTES);
    let ok_ascii = glyph_candidate(max_ascii, &[], &[])?;
    assert_eq!(
        ok_ascii.art,
        RenderedArt::Glyph(
            Glyph::new(max_ascii).map_err(|err| format!("glyph error: {err:?}"))?
        )
    );
    let ok_utf8 = glyph_candidate("★", &[], &[])?;
    assert_eq!(
        ok_utf8.art,
        RenderedArt::Glyph(Glyph::new("★").map_err(|err| format!("glyph error: {err:?}"))?)
    );

    // Bypassing the constructor with Unicode whitespace is still caught during resolve.
    let unicode_blank = Glyph::new("\u{3000}").map_err(|err| format!("glyph error: {err:?}"))?;
    let bypassed = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Glyph(unicode_blank),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        },
    };
    assert_eq!(
        bypassed.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::BlankOrUnknownGlyph("\u{3000}".to_owned()))
    );

    Ok(())
}

#[test]
fn poisoned_higher_rung_is_ignored_when_start_at_is_lower_and_selected_rung_does_not_fall_through()
-> Result<(), String> {
    let forged_glyph = Glyph::new("?").map_err(|err| format!("glyph error: {err:?}"))?;
    let plan = FallbackPlan {
        // Poisoned rich rung (wrong kind + unknown glyph + forged tag).
        rich: Some(FallbackCandidate {
            art: RenderedArt::Glyph(forged_glyph),
            retained_tags: tag_set(&["forged.tag"]),
            retained_filters: Vec::new(),
        }),
        static_substitute: Some(asset_candidate("safe-static@1", &[], &[])?),
        tileset: None,
        glyph: glyph_candidate("S", &[], &[])?,
    };

    // Starting at Rich fails closed instead of silently falling through to Static.
    assert_eq!(
        plan.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    // Starting at Static skips the unexamined Rich candidate and succeeds cleanly.
    let resolved = plan
        .resolve(Rung::Static, &BTreeSet::new(), &[])
        .map_err(|err| format!("static resolve failed: {err:?}"))?;
    assert_eq!(resolved.rung, Rung::Static);
    assert_eq!(resolved.art, RenderedArt::Asset(parse_asset("safe-static@1")?));
    let empty_tags: Vec<String> = Vec::new();
    let empty_filters: Vec<FilterRef> = Vec::new();
    assert_eq!(resolved.dropped_tags, empty_tags);
    assert_eq!(resolved.dropped_filters, empty_filters);

    Ok(())
}

#[test]
fn exhaustive_step_down_matrix_selects_first_available_rung_at_or_below_start()
-> Result<(), String> {
    let rungs = [Rung::Rich, Rung::Static, Rung::Tileset, Rung::Glyph];
    for mask in 0u8..8 {
        let has = |idx: usize| (mask & (1u8 << idx)) != 0;
        let plan = FallbackPlan {
            rich: if has(0) {
                Some(asset_candidate("rich@1", &[], &[])?)
            } else {
                None
            },
            static_substitute: if has(1) {
                Some(asset_candidate("static@1", &[], &[])?)
            } else {
                None
            },
            tileset: if has(2) {
                Some(asset_candidate("tileset@1", &[], &[])?)
            } else {
                None
            },
            glyph: glyph_candidate("G", &[], &[])?,
        };

        for (start_idx, start_at) in rungs.iter().copied().enumerate() {
            let expected_rung = (start_idx..rungs.len())
                .find(|idx| *idx == 3 || has(*idx))
                .map_or(Rung::Glyph, |idx| rungs[idx]);
            let resolved = plan
                .resolve(start_at, &BTreeSet::new(), &[])
                .map_err(|err| {
                    format!("resolve failed for mask={mask} start={start_at:?}: {err:?}")
                })?;
            assert_eq!(resolved.rung, expected_rung);
        }
    }

    Ok(())
}
