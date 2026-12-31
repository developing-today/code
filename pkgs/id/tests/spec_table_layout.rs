//! Spec-derived table tests for `id_core::layout`.
//!
//! Covers `Breakpoint::from_px` / `from_cols` / `as_str`, `partition_span`,
//! `PRESET_NAMES` / `preset`, `encode` / `decode` roundtrips, `solve` / `hit_test`,
//! and `IntrospectionTier` / `max_granted_tier` wildcard exclusion.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{
    Breakpoint, CAP_LAYOUT_INSPECT_BACKGROUND, CAP_LAYOUT_INSPECT_PAGE, CAP_LAYOUT_INSPECT_PAGES,
    CAP_LAYOUT_SELF, IntrospectionTier, PRESET_NAMES, Rect, decode, encode, hit_test,
    max_granted_tier, partition_span, preset, solve, tier_allowed,
};

#[test]
fn breakpoint_px_and_cols_threshold_table() {
    let px_cases = [
        (0u32, Breakpoint::SM, "sm"),
        (639, Breakpoint::SM, "sm"),
        (640, Breakpoint::MD, "md"),
        (1023, Breakpoint::MD, "md"),
        (1024, Breakpoint::LG, "lg"),
        (1279, Breakpoint::LG, "lg"),
        (1280, Breakpoint::XL, "xl"),
        (1920, Breakpoint::XL, "xl"),
    ];
    for (px, expected, wire) in px_cases {
        let bp = Breakpoint::from_px(px);
        assert_eq!(bp, expected, "px={px}");
        assert_eq!(bp.as_str(), wire);
    }

    let col_cases = [
        (40u32, Breakpoint::SM),
        (59, Breakpoint::SM),
        (60, Breakpoint::MD),
        (89, Breakpoint::MD),
        (90, Breakpoint::LG),
        (119, Breakpoint::LG),
        (120, Breakpoint::XL),
    ];
    for (cols, expected) in col_cases {
        assert_eq!(Breakpoint::from_cols(cols), expected, "cols={cols}");
    }
}

#[test]
fn partition_span_preserves_total_width_table() {
    let cases: &[(u32, &[u16], usize)] = &[
        (100, &[1, 1], 2),
        (101, &[1, 1], 2),
        (100, &[1, 2, 1], 3),
        (1000, &[2, 3, 5], 3),
        (0, &[1, 1], 2),
    ];

    for &(total, weights, count) in cases {
        let parts = partition_span(total, weights, count);
        assert_eq!(parts.len(), count);
        assert_eq!(parts.iter().sum::<u32>(), total);
    }
}

#[test]
fn presets_encode_decode_and_solve_deterministically() {
    assert!(!PRESET_NAMES.is_empty());
    let viewport = Rect::new(0, 0, 1280, 800);

    for &name in PRESET_NAMES {
        let node = preset(name).expect("known preset must build");
        let encoded = encode(&node);
        let decoded = decode(&encoded).expect("encoded preset must decode");
        assert_eq!(encode(&decoded), encoded, "canonical roundtrip for {name}");

        let slots = solve(&decoded, viewport);
        assert!(!slots.is_empty(), "preset {name} should produce slots");
        if let Some(first) = slots
            .iter()
            .find(|s| s.active && s.rect.width > 0 && s.rect.height > 0)
        {
            let hit = hit_test(&slots, first.rect.x, first.rect.y);
            assert!(hit.is_some(), "hit_test should match active slot in {name}");
        }
    }

    assert!(preset("does-not-exist").is_err());
}

#[test]
fn introspection_tier_ladder_and_wildcard_exclusion_table() {
    let tier_cases = [
        (0u8, Some(IntrospectionTier::SelfOnly), CAP_LAYOUT_SELF),
        (1, Some(IntrospectionTier::Page), CAP_LAYOUT_INSPECT_PAGE),
        (2, Some(IntrospectionTier::Pages), CAP_LAYOUT_INSPECT_PAGES),
        (
            3,
            Some(IntrospectionTier::Background),
            CAP_LAYOUT_INSPECT_BACKGROUND,
        ),
    ];
    for (num, expected, cap) in tier_cases {
        let tier = IntrospectionTier::from_u8(num);
        assert_eq!(tier, expected);
        let t = tier.expect("valid tier");
        assert_eq!(t.as_u8(), num);
        assert_eq!(t.required_cap(), cap);
    }
    assert_eq!(IntrospectionTier::from_u8(4), None);

    // Fail-closed when no layout cap is granted.
    assert_eq!(max_granted_tier(std::iter::empty::<&str>()), None);
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_SELF]),
        Some(IntrospectionTier::SelfOnly)
    );
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_INSPECT_PAGE]),
        Some(IntrospectionTier::Page)
    );
    // Wildcard grants up to Tier 2 (Pages) and NEVER satisfies Tier 3 (Background).
    assert_eq!(max_granted_tier(["*"]), Some(IntrospectionTier::Pages));
    assert!(tier_allowed(IntrospectionTier::Pages, ["*"]));
    assert!(!tier_allowed(IntrospectionTier::Background, ["*"]));
    assert!(tier_allowed(
        IntrospectionTier::Background,
        [CAP_LAYOUT_INSPECT_BACKGROUND]
    ));
}
