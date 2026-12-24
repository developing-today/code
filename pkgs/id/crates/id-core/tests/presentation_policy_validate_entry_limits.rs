#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetId, AssetRef};
use id_core::presentation_policy::{
    FilterPattern, Glyph, MAX_POLICY_ENTRIES, PolicyError, PresentationPolicy, ShaderFormat,
};

#[test]
fn validate_enforces_max_policy_entries_on_every_collection() {
    let over = MAX_POLICY_ENTRIES + 1;

    let mut p_allowed = PresentationPolicy::default();
    p_allowed.filters.allowed = Some(
        (0..over)
            .map(|i| format!("f{i}").parse::<FilterPattern>().unwrap())
            .collect(),
    );
    assert_eq!(
        p_allowed.validate(),
        Err(PolicyError::TooManyEntries("filters.allowed"))
    );

    let mut p_denied = PresentationPolicy::default();
    p_denied.filters.denied = (0..over)
        .map(|i| format!("d{i}").parse::<FilterPattern>().unwrap())
        .collect();
    assert_eq!(
        p_denied.validate(),
        Err(PolicyError::TooManyEntries("filters.denied"))
    );

    let mut p_formats = PresentationPolicy::default();
    p_formats.shaders.formats = vec![ShaderFormat::ShadertoyGlslFragmentV1; over];
    assert_eq!(
        p_formats.validate(),
        Err(PolicyError::TooManyEntries("shaders.formats"))
    );

    let mut p_glyphs = PresentationPolicy::default();
    for i in 0..over {
        p_glyphs
            .fallback
            .world_glyphs
            .insert(format!("k{i}"), Glyph::new("X").unwrap());
    }
    assert_eq!(
        p_glyphs.validate(),
        Err(PolicyError::TooManyEntries("fallback.world_glyphs"))
    );

    let mut p_subs = PresentationPolicy::default();
    let target: AssetRef = "sub@1".parse().unwrap();
    for i in 0..over {
        p_subs
            .fallback
            .world_substitutes
            .insert(AssetId::new(&format!("a{i}")).unwrap(), target.clone());
    }
    assert_eq!(
        p_subs.validate(),
        Err(PolicyError::TooManyEntries("fallback.world_substitutes"))
    );
}
