#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetId, AssetRef};
use id_core::presentation_policy::{
    FilterPattern, Glyph, MAX_POLICY_ENTRIES, PolicyError, PresentationPolicy, ShaderFormat,
};

#[test]
fn filter_and_shader_lists_enforce_max_policy_entries() {
    let pats = |n: usize| -> Vec<FilterPattern> {
        (0..n).map(|i| format!("f{i}").parse().unwrap()).collect()
    };

    let mut p = PresentationPolicy::default();
    p.filters.allowed = Some(pats(MAX_POLICY_ENTRIES));
    assert!(p.validate().is_ok());
    p.filters.allowed = Some(pats(MAX_POLICY_ENTRIES + 1));
    assert_eq!(
        p.validate().unwrap_err(),
        PolicyError::TooManyEntries("filters.allowed")
    );

    let mut p = PresentationPolicy::default();
    p.filters.denied = pats(MAX_POLICY_ENTRIES);
    assert!(p.validate().is_ok());
    p.filters.denied = pats(MAX_POLICY_ENTRIES + 1);
    assert_eq!(
        p.validate().unwrap_err(),
        PolicyError::TooManyEntries("filters.denied")
    );

    let mut p = PresentationPolicy::default();
    p.shaders.formats = vec![ShaderFormat::ShadertoyGlslFragmentV1; MAX_POLICY_ENTRIES];
    assert!(p.validate().is_ok());
    p.shaders
        .formats
        .push(ShaderFormat::ShadertoyGlslFragmentV1);
    assert_eq!(
        p.validate().unwrap_err(),
        PolicyError::TooManyEntries("shaders.formats")
    );
}

#[test]
fn fallback_maps_enforce_max_policy_entries() {
    let mut p = PresentationPolicy::default();
    for i in 0..MAX_POLICY_ENTRIES {
        p.fallback
            .world_glyphs
            .insert(format!("cell-{i}"), Glyph::new("X").unwrap());
    }
    assert!(p.validate().is_ok());
    p.fallback
        .world_glyphs
        .insert("cell-overflow".to_owned(), Glyph::new("X").unwrap());
    assert_eq!(
        p.validate().unwrap_err(),
        PolicyError::TooManyEntries("fallback.world_glyphs")
    );

    let mut p = PresentationPolicy::default();
    let sub: AssetRef = "sub@1".parse().unwrap();
    for i in 0..MAX_POLICY_ENTRIES {
        let id = AssetId::new(&format!("asset-{i}")).unwrap();
        p.fallback.world_substitutes.insert(id, sub.clone());
    }
    assert!(p.validate().is_ok());
    p.fallback
        .world_substitutes
        .insert(AssetId::new("asset-overflow").unwrap(), sub);
    assert_eq!(
        p.validate().unwrap_err(),
        PolicyError::TooManyEntries("fallback.world_substitutes")
    );
}
