#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::layout::{
    Breakpoint, EmbedMode, LayoutError, LayoutNode, PRESET_NAMES, Rect, SidePos, SplitDir,
    TabBarPos, collect_slots, decode, encode, hit_test, partition_span, preset, solve,
    split_for_breakpoint,
};

#[test]
fn all_named_presets_solve_and_round_trip_through_codec() {
    let viewport = Rect::new(0, 0, 1200, 800);
    for &name in PRESET_NAMES {
        let tree = preset(name).unwrap();
        let encoded = encode(&tree);
        let decoded = decode(&encoded).unwrap();
        assert_eq!(decoded, tree);

        let slots = solve(&tree, viewport);
        assert_ne!(slots, [] as [id_core::layout::ResolvedSlot; 0]);
        assert_eq!(collect_slots(&tree).len(), slots.len());
        assert!(hit_test(&slots, 10, 10).is_some());
        assert_ne!(
            split_for_breakpoint(&tree, Breakpoint::SM),
            [] as [id_core::layout::PageView; 0]
        );
    }
    assert!(matches!(
        preset("no-such-preset"),
        Err(LayoutError::UnknownPreset(_))
    ));
}

#[test]
fn partition_span_and_enum_parsers_behave_deterministically() {
    let spans = partition_span(100, &[1, 2, 1], 3);
    assert_eq!(spans.iter().sum::<u32>(), 100);
    assert_eq!(spans.len(), 3);

    let leaf = LayoutNode::leaf("main", "editor", "s1", "Editor");
    let solved = solve(&leaf, Rect::new(0, 0, 640, 480));
    assert_eq!(solved.len(), 1);
    assert_eq!(solved[0].rect, Rect::new(0, 0, 640, 480));

    assert_eq!(Breakpoint::from_px(1400).as_str(), "xl");
    assert_eq!(Breakpoint::from_cols(60).as_str(), "md");
    assert_eq!(EmbedMode::parse_strict("embed").unwrap(), EmbedMode::Embed);
    assert_eq!(SplitDir::parse_strict("h").unwrap(), SplitDir::Horizontal);
    assert_eq!(SidePos::parse_strict("left").unwrap(), SidePos::Left);
    assert_eq!(
        TabBarPos::parse_strict("bottom").unwrap(),
        TabBarPos::Bottom
    );
}
