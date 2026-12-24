#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::PresentationPolicy;

#[test]
fn policy_json_round_trips_and_denies_unknown_fields() {
    let empty = PresentationPolicy::from_json("{}").unwrap();
    assert_eq!(empty, PresentationPolicy::default());

    let full = r#"{"assets":{"user_uploads":"allow","max_rung":"rich"},"filters":{"allowed":["tint@1","fx/*"],"denied":["fx/strobe@1"],"disguise":"deny"},"shaders":{"enabled":true,"formats":["shadertoy.glsl.fragment/v1"]},"fallback":{"world_glyphs":{"tree":"T"},"world_substitutes":{"hero":"hero-static@1"},"tileset":"forest-tiles@3"}}"#;
    let parsed = PresentationPolicy::from_json(full).unwrap();
    let encoded = serde_json::to_string(&parsed).unwrap();
    assert_eq!(encoded, full);
    assert_eq!(PresentationPolicy::from_json(&encoded).unwrap(), parsed);

    for bad in [
        r#"{"unknown":true}"#,
        r#"{"assets":{"extra":1}}"#,
        r#"{"filters":{"extra":1}}"#,
        r#"{"shaders":{"extra":1}}"#,
        r#"{"fallback":{"extra":1}}"#,
    ] {
        assert!(
            PresentationPolicy::from_json(bad).is_err(),
            "expected unknown field rejection for {bad}"
        );
    }
}
