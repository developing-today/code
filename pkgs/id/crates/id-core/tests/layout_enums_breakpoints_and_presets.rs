#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{
    Breakpoint, EmbedMode, LayoutError, PRESET_NAMES, SidePos, SplitDir, TabBarPos,
    breakpoint_cols, breakpoint_px, collect_slots, preset, preset_id_default_home,
};

#[test]
fn layout_enums_roundtrip_and_reject_invalid_tags() {
    assert_eq!(
        EmbedMode::parse_strict(EmbedMode::Embed.as_str()).unwrap(),
        EmbedMode::Embed
    );
    assert_eq!(
        EmbedMode::parse_strict(EmbedMode::Integrate.as_str()).unwrap(),
        EmbedMode::Integrate
    );
    assert!(matches!(
        EmbedMode::parse_strict("other"),
        Err(LayoutError::InvalidJson(_))
    ));

    assert_eq!(SplitDir::parse_strict("v").unwrap(), SplitDir::Vertical);
    assert_eq!(
        SplitDir::parse_strict("vertical").unwrap(),
        SplitDir::Vertical
    );
    assert_eq!(SplitDir::parse_strict("h").unwrap(), SplitDir::Horizontal);
    assert_eq!(
        SplitDir::parse_strict("horizontal").unwrap(),
        SplitDir::Horizontal
    );
    assert!(matches!(
        SplitDir::parse_strict("diag"),
        Err(LayoutError::InvalidJson(_))
    ));

    for pos in [SidePos::Left, SidePos::Right, SidePos::Top, SidePos::Bottom] {
        assert_eq!(SidePos::parse_strict(pos.as_str()).unwrap(), pos);
    }
    assert!(matches!(
        SidePos::parse_strict("center"),
        Err(LayoutError::InvalidJson(_))
    ));

    for bar in [TabBarPos::Top, TabBarPos::Bottom] {
        assert_eq!(TabBarPos::parse_strict(bar.as_str()).unwrap(), bar);
    }
    assert!(matches!(
        TabBarPos::parse_strict("left"),
        Err(LayoutError::InvalidJson(_))
    ));
}

#[test]
fn breakpoints_and_all_twelve_presets_resolve() {
    assert_eq!(breakpoint_px(1280), Breakpoint::XL);
    assert_eq!(breakpoint_px(1279), Breakpoint::LG);
    assert_eq!(breakpoint_px(1024), Breakpoint::LG);
    assert_eq!(breakpoint_px(1023), Breakpoint::MD);
    assert_eq!(breakpoint_px(640), Breakpoint::MD);
    assert_eq!(breakpoint_px(639), Breakpoint::SM);

    assert_eq!(breakpoint_cols(120), Breakpoint::XL);
    assert_eq!(breakpoint_cols(90), Breakpoint::LG);
    assert_eq!(breakpoint_cols(60), Breakpoint::MD);
    assert_eq!(breakpoint_cols(59), Breakpoint::SM);
    assert_eq!(Breakpoint::XL.as_str(), "xl");
    assert_eq!(Breakpoint::SM.as_str(), "sm");

    assert_eq!(PRESET_NAMES.len(), 12);
    for name in PRESET_NAMES {
        let node = preset(name).unwrap();
        assert!(
            !collect_slots(&node).is_empty(),
            "preset {name} should have slots"
        );
    }
    assert_eq!(preset("id-default-home").unwrap(), preset_id_default_home());
    assert_eq!(
        preset("does_not_exist"),
        Err(LayoutError::UnknownPreset("does_not_exist".to_owned()))
    );
}
