#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{PolicyError, ShaderFormat};

#[test]
fn shader_format_registry_roundtrips_via_str_string_and_json() {
    assert_eq!(ShaderFormat::ALL, [ShaderFormat::ShadertoyGlslFragmentV1]);
    let fmt = ShaderFormat::ShadertoyGlslFragmentV1;
    assert_eq!(fmt.as_str(), "shadertoy.glsl.fragment/v1");
    assert_eq!(fmt.to_string(), "shadertoy.glsl.fragment/v1");

    let parsed: ShaderFormat = "shadertoy.glsl.fragment/v1".parse().unwrap();
    assert_eq!(parsed, fmt);

    let as_string: String = fmt.into();
    assert_eq!(as_string, "shadertoy.glsl.fragment/v1");
    assert_eq!(ShaderFormat::try_from(as_string).unwrap(), fmt);

    let json = serde_json::to_string(&fmt).unwrap();
    assert_eq!(json, "\"shadertoy.glsl.fragment/v1\"");
    assert_eq!(serde_json::from_str::<ShaderFormat>(&json).unwrap(), fmt);
}

#[test]
fn unregistered_shader_formats_are_rejected() {
    for bad in [
        "",
        "shadertoy.glsl.fragment/v2",
        "SHADERTOY.GLSL.FRAGMENT/V1",
        "wgsl.fragment/v1",
        "glsl",
    ] {
        let err = bad.parse::<ShaderFormat>().unwrap_err();
        assert_eq!(err, PolicyError::UnregisteredShaderFormat(bad.to_owned()));
        assert!(err.to_string().contains("not registered"));
        assert!(ShaderFormat::try_from(bad.to_owned()).is_err());
    }
}
