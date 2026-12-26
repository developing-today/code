#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{Permit, PresentationPolicy, Rung};

#[test]
fn empty_json_object_yields_conservative_defaults() {
    let policy = PresentationPolicy::from_json("{}").unwrap();
    assert_eq!(policy, PresentationPolicy::default());
    assert_eq!(policy.assets.user_uploads, Permit::Allow);
    assert_eq!(policy.assets.max_rung, Rung::Rich);
    assert_eq!(policy.filters.disguise, Permit::Deny);
    assert!(policy.filters.allowed.is_none());
    assert_eq!(
        policy.filters.denied,
        [] as [id_core::presentation_policy::FilterPattern; 0]
    );
    assert!(!policy.shaders.enabled);
    assert_eq!(
        policy.shaders.formats,
        [] as [id_core::presentation_policy::ShaderFormat; 0]
    );
}

#[test]
fn unknown_top_level_or_nested_fields_are_rejected() {
    assert!(PresentationPolicy::from_json(r#"{"extra": true}"#).is_err());
    assert!(PresentationPolicy::from_json(r#"{"assets": {"unknown": 1}}"#).is_err());
    assert!(PresentationPolicy::from_json(r#"{"shaders": {"formats": ["bad/v1"]}}"#).is_err());
}
