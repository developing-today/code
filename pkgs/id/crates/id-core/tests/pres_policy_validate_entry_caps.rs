#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    FilterPattern, Glyph, MAX_POLICY_ENTRIES, PolicyError, PresentationPolicy, ShaderFormat,
};

#[test]
fn validate_rejects_lists_and_maps_exceeding_max_policy_entries() {
    let pat: FilterPattern = "tint@1".parse().unwrap();

    let mut p = PresentationPolicy::default();
    p.filters.allowed = Some(vec![pat.clone(); MAX_POLICY_ENTRIES + 1]);
    assert_eq!(
        p.validate(),
        Err(PolicyError::TooManyEntries("filters.allowed"))
    );

    let mut p = PresentationPolicy::default();
    p.filters.denied = vec![pat; MAX_POLICY_ENTRIES + 1];
    assert_eq!(
        p.validate(),
        Err(PolicyError::TooManyEntries("filters.denied"))
    );

    let mut p = PresentationPolicy::default();
    p.shaders.formats = vec![ShaderFormat::ShadertoyGlslFragmentV1; MAX_POLICY_ENTRIES + 1];
    assert_eq!(
        p.validate(),
        Err(PolicyError::TooManyEntries("shaders.formats"))
    );

    let mut p = PresentationPolicy::default();
    for i in 0..=MAX_POLICY_ENTRIES {
        p.fallback
            .world_glyphs
            .insert(format!("kind-{i}"), Glyph::new("X").unwrap());
    }
    assert_eq!(
        p.validate(),
        Err(PolicyError::TooManyEntries("fallback.world_glyphs"))
    );
}
