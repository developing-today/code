#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{PolicyError, ShaderFormat};

#[test]
fn registered_shader_format_parses_displays_and_roundtrips_json() {
    for fmt in ShaderFormat::ALL {
        let s = fmt.as_str();
        assert_eq!(fmt.to_string(), s);
        assert_eq!(s.parse::<ShaderFormat>().unwrap(), fmt);
        let json = serde_json::to_string(&fmt).unwrap();
        assert_eq!(serde_json::from_str::<ShaderFormat>(&json).unwrap(), fmt);
    }
}

#[test]
fn unregistered_shader_format_is_rejected() {
    let err = "wgsl/custom-v9".parse::<ShaderFormat>().unwrap_err();
    assert_eq!(
        err,
        PolicyError::UnregisteredShaderFormat("wgsl/custom-v9".to_owned())
    );
    assert!(serde_json::from_str::<ShaderFormat>("\"unknown/v1\"").is_err());
}
