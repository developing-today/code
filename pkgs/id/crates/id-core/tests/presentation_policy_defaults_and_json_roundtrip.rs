#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{Permit, PresentationPolicy, Rung, ShaderFormat};

#[test]
fn empty_json_matches_conservative_defaults() {
    let policy = PresentationPolicy::from_json("{}").unwrap();
    assert_eq!(policy, PresentationPolicy::default());
    assert_eq!(policy.assets.user_uploads, Permit::Allow);
    assert_eq!(policy.assets.max_rung, Rung::Rich);
    assert!(policy.filters.allowed.is_none());
    assert_eq!(
        policy.filters.denied,
        [] as [id_core::presentation_policy::FilterPattern; 0]
    );
    assert_eq!(policy.filters.disguise, Permit::Deny);
    assert!(!policy.shaders.enabled);
    assert_eq!(
        policy.shaders.formats,
        [] as [id_core::presentation_policy::ShaderFormat; 0]
    );
    assert!(policy.fallback.world_glyphs.is_empty());
    assert!(policy.fallback.world_substitutes.is_empty());
    assert!(policy.fallback.tileset.is_none());
}

#[test]
fn full_policy_roundtrips_json_and_rejects_unknown_fields() {
    let raw = r#"{"assets":{"user_uploads":"deny","max_rung":"tileset"},"filters":{"allowed":["tint@1","fx/*"],"denied":["fx/strobe@1"],"disguise":"allow"},"shaders":{"enabled":true,"formats":["shadertoy.glsl.fragment/v1"]},"fallback":{"world_glyphs":{"tree":"♣"},"world_substitutes":{"hero":"hero-static@1"},"tileset":"forest-tiles@3"}}"#;
    let parsed = PresentationPolicy::from_json(raw).unwrap();
    assert_eq!(parsed.assets.user_uploads, Permit::Deny);
    assert_eq!(parsed.assets.max_rung, Rung::Tileset);
    assert_eq!(parsed.filters.disguise, Permit::Allow);
    assert_eq!(
        parsed.shaders.formats,
        vec![ShaderFormat::ShadertoyGlslFragmentV1]
    );

    let encoded = serde_json::to_string(&parsed).unwrap();
    assert_eq!(PresentationPolicy::from_json(&encoded).unwrap(), parsed);

    for bad in [
        r#"{"extra":true}"#,
        r#"{"assets":{"extra":true}}"#,
        r#"{"filters":{"extra":true}}"#,
        r#"{"shaders":{"extra":true}}"#,
        r#"{"fallback":{"extra":true}}"#,
    ] {
        assert!(PresentationPolicy::from_json(bad).is_err(), "{bad}");
    }
}
